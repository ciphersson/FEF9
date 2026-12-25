use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::borrowck::BorrowChecker;
use crate::codegen::CompileMode;
use crate::effects::{EffectChecker, load_fef9_toml_ceiling};
use crate::ffi_audit::audit_program;
use crate::fmt_lint::{Formatter, Linter};
use crate::frontend::parse_source;
use crate::monomorph::monomorphize_program;
use crate::typeck::TypeChecker;
use crate::{Expr, FnDecl, Program, Stmt, TypeExpr};

const STD_MODULES: &[(&str, &str)] = &[
    ("core", "Option, Result, Poll, YieldOnce, Box, Drop"),
    ("collections", "Vec<T>, HashMap<K, V>"),
    ("arena", "Safe generational Arena<T>, ArenaRef<T>, and ByteArena"),
    ("string", "String, str_slice_from_raw"),
    ("utf8", "UTF-8 validation and codepoint iteration"),
    ("sort", "In-place sorting helpers"),
    ("regex", "Pure-FEF9 regular expression matching"),
    ("sync", "AtomicI64, AtomicBool, MutexI64, Channel<T>"),
    ("thread", "JoinHandle, spawn, sleep_ms, yield_now"),
    ("time", "Duration, Instant, unix_timestamp, sleep_ms"),
    ("fs", "File, exists, is_dir, create_dir, read_dir, remove_file"),
    ("io", "write_stdout, write_stderr, read_stdin"),
    ("env", "var, set_var, current_dir, temp_dir, args"),
    ("process", "Output, run_command, exit_process"),
    ("rand", "fill_bytes, next_u64, range_i64"),
    ("crypto", "SHA-256, HMAC-SHA256, ChaCha20-Poly1305, ct_eq"),
    ("net", "TcpStream, TcpListener, UdpSocket, dns_resolve"),
    ("http", "HttpResponse, http_get, http_post, http_serve_once, https_get"),
];

const KEYWORDS: &[&str] = &[
    "module", "use", "pub", "fn", "pure", "async", "await", "struct", "enum", "trait", "impl",
    "let", "mut", "const", "static", "type", "if", "else", "match", "loop", "while", "for", "in",
    "return", "break", "continue", "unsafe", "extern", "as", "ref", "true", "false", "effects",
    "pre", "post", "invariant", "arena", "self", "Self",
];

const PRIMITIVE_TYPES: &[&str] = &[
    "bool", "i8", "i16", "i32", "i64", "i128", "u8", "u16", "u32", "u64", "u128", "usize", "isize",
    "f32", "f64", "ptr", "str", "Option", "Result", "String", "Vec", "HashMap", "Box",
];

const COMMON_BUILTINS: &[(&str, &str)] = &[
    ("print_str", "fn(s: ptr) effects [io]"),
    ("println_str", "fn(s: ptr) effects [io]"),
    ("println_str_slice", "fn(s: &str) effects [io]"),
    ("print_i64", "fn(v: i64) effects [io]"),
    ("print_u64", "fn(v: u64) effects [io]"),
    ("print_f64", "fn(v: f64) effects [io]"),
    ("alloc_bytes", "fn(n: i64) -> ptr effects [alloc]"),
    ("free_bytes", "fn(p: ptr) effects [alloc]"),
    ("ptr_read_u8", "fn(p: ptr, off: i64) -> u8 unsafe"),
    ("ptr_write_u8", "fn(p: ptr, off: i64, v: u8) unsafe"),
    ("ptr_to_u64", "fn(p: ptr) -> u64 effects [no_alloc]"),
    ("u64_to_ptr", "fn(v: u64) -> ptr effects [no_alloc]"),
    ("block_on", "fn(fut: Future<T>) -> T"),
];

#[derive(Debug, Clone)]
struct LspRange {
    start_line: u32,
    start_char: u32,
    end_line: u32,
    end_char: u32,
}

impl LspRange {
    fn to_json(&self) -> Value {
        json!({
            "start": { "line": self.start_line, "character": self.start_char },
            "end": { "line": self.end_line, "character": self.end_char }
        })
    }

    fn point(line: u32, ch: u32, len: u32) -> Self {
        Self {
            start_line: line,
            start_char: ch,
            end_line: line,
            end_char: ch.saturating_add(len.max(1)),
        }
    }
}

#[derive(Debug, Clone)]
struct SymbolEntry {
    name: String,
    kind: u32,
    detail: String,
    doc_comment: String,
    declared_effects: Vec<String>,
    inferred_effects: Vec<String>,
    uri: String,
    range: LspRange,
    selection_range: LspRange,
    children: Vec<SymbolEntry>,
}

impl SymbolEntry {
    fn to_document_symbol(&self) -> Value {
        let kids: Vec<Value> = self.children.iter().map(|c| c.to_document_symbol()).collect();
        json!({
            "name": self.name,
            "detail": self.detail,
            "kind": self.kind,
            "range": self.range.to_json(),
            "selectionRange": self.selection_range.to_json(),
            "children": kids
        })
    }
}

#[derive(Debug, Clone)]
struct FnScope {
    name: String,
    start_line: u32,
    end_line: u32,
    locals: HashMap<String, String>,
}

struct DocumentState {
    text: String,
    program: Option<Program>,
    has_syntax_errors: bool,
    diagnostics: Vec<Value>,
    symbols: Vec<SymbolEntry>,
    fn_scopes: Vec<FnScope>,
    struct_fields: HashMap<String, Vec<(String, String)>>,
    type_methods: HashMap<String, Vec<(String, String)>>,
}

pub struct LspServer {
    docs: HashMap<String, DocumentState>,
    effect_inlay_hints: bool,
    shutdown_requested: bool,
    should_exit: bool,
    root_uri: Option<String>,
}

impl LspServer {
    pub fn new(effect_inlay_hints: bool) -> Self {
        Self {
            docs: HashMap::new(),
            effect_inlay_hints,
            shutdown_requested: false,
            should_exit: false,
            root_uri: None,
        }
    }

    pub fn run_stdio(&mut self) -> io::Result<()> {
        let stdin = io::stdin();
        let stdout = io::stdout();
        self.run_io(stdin.lock(), stdout.lock())
    }

    pub fn run_io<R: BufRead, W: Write>(&mut self, mut reader: R, mut writer: W) -> io::Result<()> {
        while !self.should_exit {
            let Some(body) = read_lsp_frame(&mut reader)? else {
                break;
            };
            let msg: Value = match serde_json::from_slice(&body) {
                Ok(v) => v,
                Err(e) => {
                    let err_resp = json!({
                        "jsonrpc": "2.0",
                        "id": Value::Null,
                        "error": { "code": -32700, "message": format!("Parse error: {}", e) }
                    });
                    write_lsp_frame(&mut writer, &err_resp)?;
                    continue;
                }
            };
            for out in self.handle_message(&msg) {
                write_lsp_frame(&mut writer, &out)?;
            }
        }
        Ok(())
    }

    pub fn handle_message(&mut self, msg: &Value) -> Vec<Value> {
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let id = msg.get("id").cloned();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        match method {
            "initialize" => {
                self.root_uri = params.get("rootUri").and_then(Value::as_str).map(String::from);
                let result = json!({
                    "capabilities": {
                        "textDocumentSync": 1,
                        "hoverProvider": true,
                        "completionProvider": { "triggerCharacters": [".", ":"] },
                        "definitionProvider": true,
                        "referencesProvider": true,
                        "renameProvider": true,
                        "documentSymbolProvider": true,
                        "documentFormattingProvider": true,
                        "inlayHintProvider": true,
                        "semanticTokensProvider": {
                            "full": true,
                            "legend": {
                                "tokenTypes": [
                                    "keyword", "type", "function", "variable", "number",
                                    "string", "comment", "operator", "property", "enumMember"
                                ],
                                "tokenModifiers": []
                            }
                        }
                    },
                    "serverInfo": {
                        "name": "fef9-lsp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                });
                vec![json_response(id, result)]
            }
            "initialized" => vec![],
            "shutdown" => {
                self.shutdown_requested = true;
                vec![json_response(id, Value::Null)]
            }
            "exit" => {
                self.should_exit = true;
                vec![]
            }
            "textDocument/didOpen" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("").to_string();
                let text = params["textDocument"]["text"].as_str().unwrap_or("").to_string();
                if uri.is_empty() {
                    return vec![];
                }
                let state = analyze_document(&uri, &text);
                let diags = state.diagnostics.clone();
                self.docs.insert(uri.clone(), state);
                vec![publish_diagnostics(&uri, diags)]
            }
            "textDocument/didChange" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("").to_string();
                let text = params["contentChanges"]
                    .as_array()
                    .and_then(|arr| arr.last())
                    .and_then(|c| c.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if uri.is_empty() {
                    return vec![];
                }
                let state = analyze_document(&uri, &text);
                let diags = state.diagnostics.clone();
                self.docs.insert(uri.clone(), state);
                vec![publish_diagnostics(&uri, diags)]
            }
            "textDocument/didSave" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("").to_string();
                let text = if let Some(t) = params.get("text").and_then(Value::as_str) {
                    t.to_string()
                } else if let Some(st) = self.docs.get(&uri) {
                    st.text.clone()
                } else if let Some(p) = uri_to_path(&uri) {
                    fs::read_to_string(p).unwrap_or_default()
                } else {
                    return vec![];
                };
                let state = analyze_document(&uri, &text);
                let diags = state.diagnostics.clone();
                self.docs.insert(uri.clone(), state);
                vec![publish_diagnostics(&uri, diags)]
            }
            "textDocument/didClose" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("").to_string();
                self.docs.remove(&uri);
                vec![publish_diagnostics(&uri, vec![])]
            }
            "textDocument/hover" => {
                let (uri, line, ch) = extract_pos(&params);
                let res = self.handle_hover(&uri, line, ch);
                vec![json_response(id, res)]
            }
            "textDocument/completion" => {
                let (uri, line, ch) = extract_pos(&params);
                let res = self.handle_completion(&uri, line, ch);
                vec![json_response(id, res)]
            }
            "textDocument/definition" => {
                let (uri, line, ch) = extract_pos(&params);
                let res = self.handle_definition(&uri, line, ch);
                vec![json_response(id, res)]
            }
            "textDocument/references" => {
                let (uri, line, ch) = extract_pos(&params);
                let res = self.handle_references(&uri, line, ch);
                vec![json_response(id, res)]
            }
            "textDocument/rename" => {
                let (uri, line, ch) = extract_pos(&params);
                let new_name = params.get("newName").and_then(Value::as_str).unwrap_or("");
                let res = self.handle_rename(&uri, line, ch, new_name);
                vec![json_response(id, res)]
            }
            "textDocument/documentSymbol" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("");
                let syms: Vec<Value> = self
                    .docs
                    .get(uri)
                    .map(|d| d.symbols.iter().map(|s| s.to_document_symbol()).collect())
                    .unwrap_or_default();
                vec![json_response(id, Value::Array(syms))]
            }
            "textDocument/formatting" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("");
                let res = self.handle_formatting(uri);
                vec![json_response(id, res)]
            }
            "textDocument/inlayHint" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("");
                let res = self.handle_inlay_hints(uri);
                vec![json_response(id, res)]
            }
            "textDocument/semanticTokens/full" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("");
                let data = self
                    .docs
                    .get(uri)
                    .map(|d| compute_semantic_tokens(&d.text))
                    .unwrap_or_default();
                vec![json_response(id, json!({ "data": data }))]
            }
            _ => {
                if id.is_some() {
                    vec![json!({
                        "jsonrpc": "2.0",
                        "id": id.unwrap(),
                        "error": { "code": -32601, "message": format!("Method not found: {}", method) }
                    })]
                } else {
                    vec![]
                }
            }
        }
    }

    fn handle_hover(&self, uri: &str, line: u32, ch: u32) -> Value {
        let Some(doc) = self.docs.get(uri) else {
            return Value::Null;
        };
        let Some(word) = ident_at(&doc.text, line, ch) else {
            return Value::Null;
        };

        // Check local variable/parameter in enclosing function scope
        if let Some(scope) = doc.fn_scopes.iter().find(|s| line >= s.start_line && line <= s.end_line) {
            if let Some(ty) = scope.locals.get(&word) {
                let md = format!("```fef9\nlet {}: {}\n```\nLocal in `{}`", word, ty, scope.name);
                return json!({ "contents": { "kind": "markdown", "value": md } });
            }
        }

        // Check current document symbols, then other open docs
        if let Some(sym) = self.find_symbol_in_docs(uri, &word) {
            let mut md = format!("```fef9\n{}\n```", sym.detail);
            if !sym.declared_effects.is_empty() {
                md.push_str(&format!("\n\nDeclared effects: `[{}]`", sym.declared_effects.join(", ")));
            }
            if !sym.inferred_effects.is_empty() {
                md.push_str(&format!("\n\nInferred effects: `[{}]`", sym.inferred_effects.join(", ")));
            }
            if !sym.doc_comment.is_empty() {
                md.push_str(&format!("\n\n{}", sym.doc_comment));
            }
            return json!({ "contents": { "kind": "markdown", "value": md } });
        }

        // Check builtins
        if let Some((_, sig)) = COMMON_BUILTINS.iter().find(|(n, _)| *n == word) {
            let md = format!("```fef9\n{} {}\n```\nFEF9 built-in", word, sig);
            return json!({ "contents": { "kind": "markdown", "value": md } });
        }

        Value::Null
    }

    fn handle_completion(&self, uri: &str, line: u32, ch: u32) -> Value {
        let Some(doc) = self.docs.get(uri) else {
            return Value::Array(vec![]);
        };
        let line_text = doc.text.lines().nth(line as usize).unwrap_or("");
        let byte_col = char_to_byte_col(line_text, ch as usize);
        let prefix = &line_text[..byte_col];

        // Module path completion: std::...
        if let Some(idx) = prefix.rfind("std::") {
            let after = &prefix[idx + 5..];
            if after.chars().all(is_ident_char) {
                let items: Vec<Value> = STD_MODULES
                    .iter()
                    .filter(|(m, _)| m.starts_with(after))
                    .map(|(m, desc)| {
                        json!({
                            "label": m,
                            "kind": 9,
                            "detail": desc
                        })
                    })
                    .collect();
                return Value::Array(items);
            }
        }

        // Member completion: expr.<partial>
        if let Some(dot) = prefix.rfind('.') {
            let after = &prefix[dot + 1..];
            if after.chars().all(is_ident_char) {
                let before = prefix[..dot].trim_end();
                let recv = before
                    .rsplit(|c: char| !is_ident_char(c))
                    .next()
                    .unwrap_or("");
                if !recv.is_empty() {
                    let mut items = Vec::new();
                    let mut seen = HashSet::new();
                    if let Some(scope) = doc.fn_scopes.iter().find(|s| line >= s.start_line && line <= s.end_line) {
                        if let Some(ty) = scope.locals.get(recv) {
                            let base_ty = strip_type_wrappers(ty);
                            if let Some(fields) = self.lookup_struct_fields(uri, base_ty) {
                                for (fname, fty) in fields {
                                    if fname.starts_with(after) && seen.insert(fname.clone()) {
                                        items.push(json!({
                                            "label": fname,
                                            "kind": 5,
                                            "detail": fty
                                        }));
                                    }
                                }
                            }
                            if let Some(methods) = self.lookup_type_methods(uri, base_ty) {
                                for (mname, mdetail) in methods {
                                    if mname.starts_with(after) && seen.insert(mname.clone()) {
                                        items.push(json!({
                                            "label": mname,
                                            "kind": 2,
                                            "detail": mdetail
                                        }));
                                    }
                                }
                            }
                            for (mname, mdetail) in std_type_methods(base_ty) {
                                if mname.starts_with(after) && seen.insert(mname.to_string()) {
                                    items.push(json!({
                                        "label": mname,
                                        "kind": 2,
                                        "detail": mdetail
                                    }));
                                }
                            }
                        }
                    }
                    if !items.is_empty() {
                        return Value::Array(items);
                    }
                }
            }
        }

        // General identifier completion
        let partial = prefix
            .rsplit(|c: char| !is_ident_char(c))
            .next()
            .unwrap_or("");
        let mut items = Vec::new();
        let mut seen = HashSet::new();

        if let Some(scope) = doc.fn_scopes.iter().find(|s| line >= s.start_line && line <= s.end_line) {
            for (name, ty) in &scope.locals {
                if name.starts_with(partial) && seen.insert(name.clone()) {
                    items.push(json!({ "label": name, "kind": 6, "detail": ty }));
                }
            }
        }
        for sym in &doc.symbols {
            if sym.name.starts_with(partial) && seen.insert(sym.name.clone()) {
                items.push(json!({ "label": sym.name, "kind": sym.kind, "detail": sym.detail }));
            }
        }
        for (other_uri, other) in &self.docs {
            if other_uri == uri {
                continue;
            }
            for sym in &other.symbols {
                if sym.name.starts_with(partial) && seen.insert(sym.name.clone()) {
                    items.push(json!({ "label": sym.name, "kind": sym.kind, "detail": sym.detail }));
                }
            }
        }
        for kw in KEYWORDS {
            if kw.starts_with(partial) && seen.insert((*kw).to_string()) {
                items.push(json!({ "label": kw, "kind": 14, "detail": "keyword" }));
            }
        }
        for ty in PRIMITIVE_TYPES {
            if ty.starts_with(partial) && seen.insert((*ty).to_string()) {
                items.push(json!({ "label": ty, "kind": 25, "detail": "type" }));
            }
        }
        for (bname, bsig) in COMMON_BUILTINS {
            if bname.starts_with(partial) && seen.insert((*bname).to_string()) {
                items.push(json!({ "label": bname, "kind": 3, "detail": bsig }));
            }
        }

        Value::Array(items)
    }

    fn handle_definition(&self, uri: &str, line: u32, ch: u32) -> Value {
        let Some(doc) = self.docs.get(uri) else {
            return Value::Null;
        };
        let Some(word) = ident_at(&doc.text, line, ch) else {
            return Value::Null;
        };

        if let Some(sym) = self.find_symbol_in_docs(uri, &word) {
            return json!({
                "uri": sym.uri,
                "range": sym.selection_range.to_json()
            });
        }

        // Fallback: scan sibling .fef9 files in the same directory on disk
        if let Some(path) = uri_to_path(uri) {
            if let Some(dir) = path.parent() {
                if let Ok(entries) = fs::read_dir(dir) {
                    for ent in entries.flatten() {
                        let ep = ent.path();
                        if ep.extension().and_then(|e| e.to_str()) != Some("fef9") || ep == path {
                            continue;
                        }
                        if let Ok(src) = fs::read_to_string(&ep) {
                            let sibling_uri = path_to_uri(&ep);
                            let sib_state = analyze_document(&sibling_uri, &src);
                            if let Some(sym) = sib_state.symbols.iter().find(|s| s.name == word) {
                                return json!({
                                    "uri": sym.uri,
                                    "range": sym.selection_range.to_json()
                                });
                            }
                        }
                    }
                }
            }
        }

        Value::Null
    }

    fn handle_references(&self, uri: &str, line: u32, ch: u32) -> Value {
        let Some(doc) = self.docs.get(uri) else {
            return Value::Array(vec![]);
        };
        let Some(word) = ident_at(&doc.text, line, ch) else {
            return Value::Array(vec![]);
        };

        let mut locs = Vec::new();
        let mut uris: Vec<&String> = self.docs.keys().collect();
        uris.sort();
        for u in uris {
            let st = &self.docs[u];
            for r in find_whole_word_ranges(&st.text, &word) {
                locs.push(json!({ "uri": u, "range": r.to_json() }));
            }
        }
        Value::Array(locs)
    }

    fn handle_rename(&self, uri: &str, line: u32, ch: u32, new_name: &str) -> Value {
        if new_name.is_empty() {
            return Value::Null;
        }
        let Some(doc) = self.docs.get(uri) else {
            return Value::Null;
        };
        let Some(word) = ident_at(&doc.text, line, ch) else {
            return Value::Null;
        };

        let mut changes = serde_json::Map::new();
        let mut uris: Vec<&String> = self.docs.keys().collect();
        uris.sort();
        for u in uris {
            let st = &self.docs[u];
            let edits: Vec<Value> = find_whole_word_ranges(&st.text, &word)
                .into_iter()
                .map(|r| json!({ "range": r.to_json(), "newText": new_name }))
                .collect();
            if !edits.is_empty() {
                changes.insert(u.clone(), Value::Array(edits));
            }
        }
        json!({ "changes": changes })
    }

    fn handle_formatting(&self, uri: &str) -> Value {
        let Some(doc) = self.docs.get(uri) else {
            return Value::Array(vec![]);
        };
        if doc.has_syntax_errors {
            return Value::Array(vec![]);
        }
        let Some(ref prog) = doc.program else {
            return Value::Array(vec![]);
        };
        let formatted = Formatter::format_ast(prog);
        if formatted == doc.text {
            return Value::Array(vec![]);
        }
        let lines: Vec<&str> = doc.text.lines().collect();
        let end_line = lines.len().saturating_sub(1) as u32;
        let end_char = lines.last().map(|l| l.chars().count()).unwrap_or(0) as u32;
        let full_end_line = if doc.text.ends_with('\n') { end_line + 1 } else { end_line };
        let full_end_char = if doc.text.ends_with('\n') { 0 } else { end_char };
        json!([{
            "range": {
                "start": { "line": 0, "character": 0 },
                "end": { "line": full_end_line, "character": full_end_char }
            },
            "newText": formatted
        }])
    }

    fn handle_inlay_hints(&self, uri: &str) -> Value {
        let Some(doc) = self.docs.get(uri) else {
            return Value::Array(vec![]);
        };
        let mut hints = Vec::new();
        for sym in &doc.symbols {
            if sym.kind != 12 {
                continue;
            }
            let show = self.effect_inlay_hints || sym.declared_effects.is_empty();
            if !show || sym.inferred_effects.is_empty() || !sym.declared_effects.is_empty() {
                continue;
            }
            let sig_line = sym.selection_range.start_line;
            let line_len = doc
                .text
                .lines()
                .nth(sig_line as usize)
                .map(|l| l.chars().count() as u32)
                .unwrap_or(sym.selection_range.end_char);
            hints.push(json!({
                "position": { "line": sig_line, "character": line_len },
                "label": format!(" effects [{}]", sym.inferred_effects.join(", ")),
                "kind": 1,
                "paddingLeft": true
            }));
        }
        Value::Array(hints)
    }

    fn find_symbol_in_docs(&self, prefer_uri: &str, name: &str) -> Option<&SymbolEntry> {
        if let Some(doc) = self.docs.get(prefer_uri) {
            if let Some(s) = doc.symbols.iter().find(|s| s.name == name) {
                return Some(s);
            }
            for s in &doc.symbols {
                if let Some(c) = s.children.iter().find(|c| c.name == name) {
                    return Some(c);
                }
            }
        }
        for (u, doc) in &self.docs {
            if u == prefer_uri {
                continue;
            }
            if let Some(s) = doc.symbols.iter().find(|s| s.name == name) {
                return Some(s);
            }
        }
        None
    }

    fn lookup_struct_fields(&self, prefer_uri: &str, name: &str) -> Option<&Vec<(String, String)>> {
        if let Some(doc) = self.docs.get(prefer_uri) {
            if let Some(f) = doc.struct_fields.get(name) {
                return Some(f);
            }
        }
        for (u, doc) in &self.docs {
            if u != prefer_uri {
                if let Some(f) = doc.struct_fields.get(name) {
                    return Some(f);
                }
            }
        }
        None
    }

    fn lookup_type_methods(&self, prefer_uri: &str, name: &str) -> Option<&Vec<(String, String)>> {
        if let Some(doc) = self.docs.get(prefer_uri) {
            if let Some(m) = doc.type_methods.get(name) {
                return Some(m);
            }
        }
        for (u, doc) in &self.docs {
            if u != prefer_uri {
                if let Some(m) = doc.type_methods.get(name) {
                    return Some(m);
                }
            }
        }
        None
    }

    pub fn shutdown_requested(&self) -> bool {
        self.shutdown_requested
    }
}

fn analyze_document(uri: &str, text: &str) -> DocumentState {
    let (prog, parse_diags) = parse_source(text);
    let mut diagnostics = Vec::new();
    let mut has_syntax_errors = false;

    for d in &parse_diags {
        if d.severity == "error" {
            has_syntax_errors = true;
        }
        let line0 = d.span.line.saturating_sub(1) as u32;
        let col0 = d.span.col.saturating_sub(1) as u32;
        let len = d.span.end.saturating_sub(d.span.start).max(1) as u32;
        diagnostics.push(make_lsp_diag(
            LspRange::point(line0, col0, len),
            if d.severity == "error" { 1 } else { 2 },
            d.code,
            d.stage,
            &d.message,
        ));
    }

    // Always check forbidden manual lifetimes even on partial files.
    let mut bc_lt = BorrowChecker::new();
    bc_lt.check_no_manual_lifetimes(text);
    for e in bc_lt.finish() {
        let range = find_lifetime_range(text).unwrap_or_else(|| LspRange::point(0, 0, 1));
        diagnostics.push(make_lsp_diag(range, 1, e.code, e.stage, &e.message));
    }

    if !has_syntax_errors {
        let check_prog = match monomorphize_program(&prog) {
            Ok(cp) => cp,
            Err(merrs) => {
                for me in merrs {
                    let r = find_symbol_diag_range(text, "", &me.message);
                    diagnostics.push(make_lsp_diag(r, 1, me.code, me.stage, &me.message));
                }
                prog.clone()
            }
        };

        for e in TypeChecker::new().check_program(&check_prog) {
            let r = find_symbol_diag_range(text, &e.function, &e.message);
            diagnostics.push(make_lsp_diag(r, 1, e.code, e.stage, &e.message));
        }

        let ceiling_owned: Vec<String> = uri_to_path(uri)
            .and_then(|p| load_fef9_toml_ceiling(&p).map(|(_, c)| c))
            .unwrap_or_default();
        let ceiling_refs: Vec<&str> = ceiling_owned.iter().map(String::as_str).collect();
        for e in EffectChecker::new(CompileMode::Managed, &ceiling_refs).check_program(&check_prog) {
            let r = find_symbol_diag_range(text, &e.symbol, &e.message);
            diagnostics.push(make_lsp_diag(r, 1, e.code, e.stage, &e.message));
        }

        let mut bc = BorrowChecker::new();
        bc.check_program(&check_prog);
        for e in bc.finish() {
            let r = find_symbol_diag_range(text, &e.symbol, &e.message);
            diagnostics.push(make_lsp_diag(r, 1, e.code, e.stage, &e.message));
        }

        for e in audit_program(&check_prog) {
            let r = find_symbol_diag_range(text, &e.symbol, &e.message);
            diagnostics.push(make_lsp_diag(r, 1, e.code, e.stage, &e.message));
        }

        let lint = Linter::lint_ast(&prog);
        for f in lint.findings {
            let r = find_symbol_diag_range(text, &f.symbol, &f.message);
            let sev = if f.severity == "error" { 1 } else { 2 };
            diagnostics.push(make_lsp_diag(r, sev, f.code, "lint", &f.message));
        }
    }

    let (symbols, fn_scopes, struct_fields, type_methods) = index_program(uri, text, &prog);

    DocumentState {
        text: text.to_string(),
        program: Some(prog),
        has_syntax_errors,
        diagnostics,
        symbols,
        fn_scopes,
        struct_fields,
        type_methods,
    }
}

fn index_program(
    uri: &str,
    text: &str,
    prog: &Program,
) -> (
    Vec<SymbolEntry>,
    Vec<FnScope>,
    HashMap<String, Vec<(String, String)>>,
    HashMap<String, Vec<(String, String)>>,
) {
    let mut symbols = Vec::new();
    let mut fn_scopes = Vec::new();
    let mut struct_fields: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let mut type_methods: HashMap<String, Vec<(String, String)>> = HashMap::new();

    for c in &prog.consts {
        let sel = find_decl_range(text, "const", &c.name);
        symbols.push(SymbolEntry {
            name: c.name.clone(),
            kind: 14,
            detail: format!("const {}: {}", c.name, c.ty.to_fef9()),
            doc_comment: leading_doc_comment(text, sel.start_line as usize),
            declared_effects: vec![],
            inferred_effects: vec![],
            uri: uri.to_string(),
            range: sel.clone(),
            selection_range: sel,
            children: vec![],
        });
    }

    for st in &prog.statics {
        let sel = find_decl_range(text, "static", &st.name);
        symbols.push(SymbolEntry {
            name: st.name.clone(),
            kind: 13,
            detail: format!("static {}{}: {}", if st.is_mut { "mut " } else { "" }, st.name, st.ty.to_fef9()),
            doc_comment: leading_doc_comment(text, sel.start_line as usize),
            declared_effects: vec![],
            inferred_effects: vec![],
            uri: uri.to_string(),
            range: sel.clone(),
            selection_range: sel,
            children: vec![],
        });
    }

    for s in &prog.structs {
        let sel = find_decl_range(text, "struct", &s.name);
        let end_line = find_block_end(text, sel.start_line as usize) as u32;
        let mut children = Vec::new();
        let mut fvec = Vec::new();
        for f in &s.fields {
            let ftype = f.ty.to_fef9();
            fvec.push((f.name.clone(), ftype.clone()));
            let fr = find_ident_in_lines(text, sel.start_line as usize, end_line as usize, &f.name)
                .unwrap_or_else(|| sel.clone());
            children.push(SymbolEntry {
                name: f.name.clone(),
                kind: 8,
                detail: format!("{}: {}", f.name, ftype),
                doc_comment: leading_doc_comment(text, fr.start_line as usize),
                declared_effects: vec![],
                inferred_effects: vec![],
                uri: uri.to_string(),
                range: fr.clone(),
                selection_range: fr,
                children: vec![],
            });
        }
        struct_fields.insert(s.name.clone(), fvec);
        symbols.push(SymbolEntry {
            name: s.name.clone(),
            kind: 23,
            detail: format!("struct {}", s.name),
            doc_comment: leading_doc_comment(text, sel.start_line as usize),
            declared_effects: vec![],
            inferred_effects: vec![],
            uri: uri.to_string(),
            range: LspRange {
                start_line: sel.start_line,
                start_char: 0,
                end_line,
                end_char: 1,
            },
            selection_range: sel,
            children,
        });
    }

    for e in &prog.enums {
        let sel = find_decl_range(text, "enum", &e.name);
        let end_line = find_block_end(text, sel.start_line as usize) as u32;
        let mut children = Vec::new();
        for v in &e.variants {
            let vr = find_ident_in_lines(text, sel.start_line as usize, end_line as usize, &v.name)
                .unwrap_or_else(|| sel.clone());
            children.push(SymbolEntry {
                name: v.name.clone(),
                kind: 22,
                detail: format!("{}::{}", e.name, v.name),
                doc_comment: leading_doc_comment(text, vr.start_line as usize),
                declared_effects: vec![],
                inferred_effects: vec![],
                uri: uri.to_string(),
                range: vr.clone(),
                selection_range: vr,
                children: vec![],
            });
        }
        symbols.push(SymbolEntry {
            name: e.name.clone(),
            kind: 10,
            detail: format!("enum {}", e.name),
            doc_comment: leading_doc_comment(text, sel.start_line as usize),
            declared_effects: vec![],
            inferred_effects: vec![],
            uri: uri.to_string(),
            range: LspRange {
                start_line: sel.start_line,
                start_char: 0,
                end_line,
                end_char: 1,
            },
            selection_range: sel,
            children,
        });
    }

    for f in &prog.functions {
        let (sym, scope) = index_function(uri, text, f, &f.name);
        symbols.push(sym);
        fn_scopes.push(scope);
    }

    for imp in &prog.impls {
        let mlist = type_methods.entry(imp.target.clone()).or_default();
        for m in &imp.methods {
            let short = m.name.split("__").last().unwrap_or(&m.name);
            let detail = format_fn_sig(m, short);
            mlist.push((short.to_string(), detail));
            let (sym, scope) = index_function(uri, text, m, short);
            symbols.push(sym);
            fn_scopes.push(scope);
        }
    }

    (symbols, fn_scopes, struct_fields, type_methods)
}

fn index_function(
    uri: &str,
    text: &str,
    f: &FnDecl,
    display_name: &str,
) -> (SymbolEntry, FnScope) {
    let sel = find_decl_range(text, "fn", display_name);
    let end_line = find_block_end(text, sel.start_line as usize) as u32;
    let inferred = infer_effects(&f.stmts);
    let mut locals = HashMap::new();
    for (pname, pty) in &f.params {
        locals.insert(pname.clone(), pty.to_fef9());
    }
    collect_locals(&f.stmts, &mut locals);
    let sym = SymbolEntry {
        name: display_name.to_string(),
        kind: 12,
        detail: format_fn_sig(f, display_name),
        doc_comment: leading_doc_comment(text, sel.start_line as usize),
        declared_effects: f.effects.clone(),
        inferred_effects: inferred,
        uri: uri.to_string(),
        range: LspRange {
            start_line: sel.start_line,
            start_char: 0,
            end_line,
            end_char: 1,
        },
        selection_range: sel.clone(),
        children: vec![],
    };
    let scope = FnScope {
        name: display_name.to_string(),
        start_line: sel.start_line,
        end_line,
        locals,
    };
    (sym, scope)
}

fn format_fn_sig(f: &FnDecl, name: &str) -> String {
    let mut s = String::new();
    if f.is_pub { s.push_str("pub "); }
    if f.is_pure { s.push_str("pure "); }
    if f.is_async { s.push_str("async "); }
    let ps: Vec<String> = f.params.iter().map(|(n, t)| format!("{}: {}", n, t.to_fef9())).collect();
    s.push_str(&format!("fn {}({})", name, ps.join(", ")));
    if f.ret_type != TypeExpr::Void {
        s.push_str(&format!(" -> {}", f.ret_type.to_fef9()));
    }
    if !f.effects.is_empty() {
        s.push_str(&format!(" effects [{}]", f.effects.join(", ")));
    }
    s
}

fn infer_effects(stmts: &[Stmt]) -> Vec<String> {
    let mut effs = HashSet::new();
    scan_effects_stmts(stmts, &mut effs);
    if effs.is_empty() {
        effs.insert("no_alloc".to_string());
    }
    let mut v: Vec<String> = effs.into_iter().collect();
    v.sort();
    v
}

fn scan_effects_stmts(stmts: &[Stmt], out: &mut HashSet<String>) {
    for s in stmts {
        match s {
            Stmt::Let { value, .. } | Stmt::Assign { value, .. } | Stmt::Expr(value) => {
                scan_effects_expr(value, out);
            }
            Stmt::Return(Some(e)) => scan_effects_expr(e, out),
            Stmt::If { cond, then_body, else_body } => {
                scan_effects_expr(cond, out);
                scan_effects_stmts(then_body, out);
                scan_effects_stmts(else_body, out);
            }
            Stmt::While { cond, body } => {
                scan_effects_expr(cond, out);
                scan_effects_stmts(body, out);
            }
            Stmt::For { start, end, body, .. } => {
                scan_effects_expr(start, out);
                scan_effects_expr(end, out);
                scan_effects_stmts(body, out);
            }
            Stmt::Loop { body } | Stmt::Arena { body, .. } | Stmt::Unsafe(body) => {
                scan_effects_stmts(body, out);
            }
            Stmt::Match { expr, arms } => {
                scan_effects_expr(expr, out);
                for a in arms {
                    scan_effects_stmts(&a.body, out);
                }
            }
            _ => {}
        }
    }
}

fn scan_effects_expr(e: &Expr, out: &mut HashSet<String>) {
    match e {
        Expr::Call { callee, args, .. } => {
            if callee.starts_with("print") || callee.starts_with("fs_") || callee.starts_with("file_") || callee.starts_with("io_") {
                out.insert("io".into());
            } else if callee.starts_with("alloc_") || callee == "free_bytes" {
                out.insert("alloc".into());
            } else if callee.starts_with("net_") || callee == "tls_https_get" {
                out.insert("net".into());
            } else if callee.starts_with("thread_") || callee.starts_with("mutex_") || callee.starts_with("rwlock_") || callee.starts_with("atomic_") {
                out.insert("concurrent".into());
            } else if callee.starts_with("time_") {
                out.insert("time".into());
            } else if callee.starts_with("env_") {
                out.insert("env".into());
            } else if callee.starts_with("proc_") {
                out.insert("proc".into());
            } else if callee.starts_with("os_rand_") {
                out.insert("rand".into());
            } else if callee.starts_with("mmio_") || callee == "nop" || callee == "wfe" {
                out.insert("hw_io".into());
            }
            for (_, a) in args {
                scan_effects_expr(a, out);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            scan_effects_expr(receiver, out);
            for (_, a) in args {
                scan_effects_expr(a, out);
            }
        }
        Expr::Binary { lhs, rhs, .. } => {
            scan_effects_expr(lhs, out);
            scan_effects_expr(rhs, out);
        }
        Expr::Unary { operand, .. } | Expr::Cast { expr: operand, .. } | Expr::Try(operand) | Expr::Await(operand) => {
            scan_effects_expr(operand, out);
        }
        _ => {}
    }
}

fn collect_locals(stmts: &[Stmt], out: &mut HashMap<String, String>) {
    for s in stmts {
        match s {
            Stmt::Let { name, ty, value, .. } => {
                let t = ty
                    .as_ref()
                    .map(|t| t.to_fef9())
                    .unwrap_or_else(|| guess_expr_type(value));
                out.insert(name.clone(), t);
            }
            Stmt::For { var, body, .. } => {
                out.insert(var.clone(), "i64".into());
                collect_locals(body, out);
            }
            Stmt::If { then_body, else_body, .. } => {
                collect_locals(then_body, out);
                collect_locals(else_body, out);
            }
            Stmt::While { body, .. }
            | Stmt::Loop { body }
            | Stmt::Arena { body, .. }
            | Stmt::Unsafe(body) => collect_locals(body, out),
            Stmt::Match { arms, .. } => {
                for a in arms {
                    collect_locals(&a.body, out);
                }
            }
            _ => {}
        }
    }
}

fn guess_expr_type(e: &Expr) -> String {
    match e {
        Expr::Int(_) => "i64".into(),
        Expr::Int128(_) => "i128".into(),
        Expr::Float(_) => "f64".into(),
        Expr::Float32(_) => "f32".into(),
        Expr::Bool(_) => "bool".into(),
        Expr::Char(_) => "u8".into(),
        Expr::Str(_) => "&str".into(),
        Expr::StructLit { name, .. } => name.clone(),
        _ => "auto".into(),
    }
}

fn std_type_methods(base_ty: &str) -> &'static [(&'static str, &'static str)] {
    match base_ty {
        "Vec" => &[
            ("push", "fn(&mut self, v: T) effects [alloc]"),
            ("pop", "fn(&mut self) -> Option<T>"),
            ("get", "fn(&self, i: i64) -> Option<T>"),
            ("len", "fn(&self) -> i64"),
            ("as_slice", "fn(&self) -> &[T]"),
        ],
        "String" => &[
            ("len", "fn(&self) -> i64"),
            ("is_empty", "fn(&self) -> bool"),
            ("push_str", "fn(&mut self, s: &str) effects [alloc]"),
            ("push_byte", "fn(&mut self, b: u8) effects [alloc]"),
            ("as_str", "fn(&self) -> &str"),
            ("as_cstr", "fn(&self) -> ptr"),
            ("eq", "fn(&self, other: &String) -> bool"),
        ],
        "HashMap" => &[
            ("insert", "fn(&mut self, k: K, v: V) effects [alloc]"),
            ("get", "fn(&self, k: K) -> Option<V>"),
            ("remove", "fn(&mut self, k: K) -> bool"),
            ("contains_key", "fn(&self, k: K) -> bool"),
            ("len", "fn(&self) -> i64"),
        ],
        "Option" => &[
            ("unwrap_or", "fn(self, default: T) -> T"),
            ("is_some", "fn(&self) -> bool"),
            ("is_none", "fn(&self) -> bool"),
        ],
        "Result" => &[
            ("unwrap_or", "fn(self, default: T) -> T"),
            ("is_ok", "fn(&self) -> bool"),
            ("is_err", "fn(&self) -> bool"),
        ],
        _ => &[],
    }
}

fn strip_type_wrappers(ty: &str) -> &str {
    let t = ty.trim().trim_start_matches("&mut ").trim_start_matches('&');
    t.split('<').next().unwrap_or(t).trim()
}

fn compute_semantic_tokens(text: &str) -> Vec<u32> {
    let kw_set: HashSet<&str> = KEYWORDS.iter().copied().collect();
    let ty_set: HashSet<&str> = PRIMITIVE_TYPES.iter().copied().collect();
    let mut data = Vec::new();
    let mut prev_line = 0u32;
    let mut prev_char = 0u32;

    for (line_idx, line) in text.lines().enumerate() {
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            let c = chars[i];
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
                push_sem_tok(&mut data, &mut prev_line, &mut prev_char, line_idx as u32, i as u32, (chars.len() - i) as u32, 6);
                break;
            }
            if c == '"' {
                let start = i;
                i += 1;
                while i < chars.len() {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 2;
                        continue;
                    }
                    if chars[i] == '"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                push_sem_tok(&mut data, &mut prev_line, &mut prev_char, line_idx as u32, start as u32, (i - start) as u32, 5);
                continue;
            }
            if c.is_ascii_digit() {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.') {
                    i += 1;
                }
                push_sem_tok(&mut data, &mut prev_line, &mut prev_char, line_idx as u32, start as u32, (i - start) as u32, 4);
                continue;
            }
            if is_ident_start(c) {
                let start = i;
                while i < chars.len() && is_ident_char(chars[i]) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let tok_ty = if kw_set.contains(word.as_str()) {
                    0
                } else if ty_set.contains(word.as_str()) || word.starts_with(|ch: char| ch.is_ascii_uppercase()) {
                    1
                } else if i < chars.len() && chars[i] == '(' {
                    2
                } else {
                    3
                };
                push_sem_tok(&mut data, &mut prev_line, &mut prev_char, line_idx as u32, start as u32, (i - start) as u32, tok_ty);
                continue;
            }
            i += 1;
        }
    }
    data
}

fn push_sem_tok(data: &mut Vec<u32>, prev_line: &mut u32, prev_char: &mut u32, line: u32, col: u32, len: u32, ty: u32) {
    let dl = line - *prev_line;
    let dc = if dl == 0 { col - *prev_char } else { col };
    data.push(dl);
    data.push(dc);
    data.push(len.max(1));
    data.push(ty);
    data.push(0);
    *prev_line = line;
    *prev_char = col;
}

fn find_lifetime_range(text: &str) -> Option<LspRange> {
    for (idx, line) in text.lines().enumerate() {
        if let Some(pos) = line.find("<'") {
            let col = line[..pos].chars().count() as u32;
            return Some(LspRange::point(idx as u32, col, 3));
        }
    }
    None
}

fn find_symbol_diag_range(text: &str, symbol: &str, message: &str) -> LspRange {
    let short = symbol.split("__").last().unwrap_or(symbol);
    let quoted = extract_backticked(message);
    if !short.is_empty() {
        let fn_range = find_decl_range(text, "fn", short);
        if fn_range.start_line > 0 || text.lines().next().map(|l| l.contains(short)).unwrap_or(false) {
            let end_line = find_block_end(text, fn_range.start_line as usize);
            if let Some(q) = quoted {
                if let Some(r) = find_ident_in_lines(text, fn_range.start_line as usize, end_line, &q) {
                    return r;
                }
            }
            return fn_range;
        }
    }
    if let Some(q) = quoted {
        if let Some(r) = find_ident_in_lines(text, 0, text.lines().count(), &q) {
            return r;
        }
    }
    LspRange::point(0, 0, 1)
}

fn extract_backticked(msg: &str) -> Option<String> {
    let s = msg.find('`')?;
    let rest = &msg[s + 1..];
    let e = rest.find('`')?;
    let tok = rest[..e].trim();
    let ident = tok.split("::").last().unwrap_or(tok);
    if !ident.is_empty() && ident.chars().all(|c| is_ident_char(c)) {
        Some(ident.to_string())
    } else {
        None
    }
}

fn find_decl_range(text: &str, kw: &str, name: &str) -> LspRange {
    let pat = format!("{} {}", kw, name);
    for (idx, line) in text.lines().enumerate() {
        if let Some(pos) = line.find(&pat) {
            let after = pos + pat.len();
            let valid_end = line[after..].chars().next().map(|c| !is_ident_char(c)).unwrap_or(true);
            let valid_start = pos == 0 || line[..pos].chars().last().map(|c| !is_ident_char(c)).unwrap_or(true);
            if valid_start && valid_end {
                let col = line[..pos + kw.len() + 1].chars().count() as u32;
                return LspRange::point(idx as u32, col, name.chars().count() as u32);
            }
        }
    }
    LspRange::point(0, 0, name.chars().count().max(1) as u32)
}

fn find_block_end(text: &str, start_line: usize) -> usize {
    let lines: Vec<&str> = text.lines().collect();
    let mut depth = 0i32;
    let mut opened = false;
    for (i, line) in lines.iter().enumerate().skip(start_line) {
        for ch in line.chars() {
            if ch == '{' {
                depth += 1;
                opened = true;
            } else if ch == '}' {
                depth -= 1;
                if opened && depth <= 0 {
                    return i;
                }
            }
        }
    }
    lines.len().saturating_sub(1)
}

fn find_ident_in_lines(text: &str, start: usize, end: usize, name: &str) -> Option<LspRange> {
    if name.is_empty() {
        return None;
    }
    for (idx, line) in text.lines().enumerate().skip(start) {
        if idx > end {
            break;
        }
        let mut search_from = 0usize;
        while let Some(rel) = line[search_from..].find(name) {
            let pos = search_from + rel;
            let after = pos + name.len();
            let ok_before = pos == 0 || !line[..pos].chars().last().map(is_ident_char).unwrap_or(false);
            let ok_after = !line[after..].chars().next().map(is_ident_char).unwrap_or(false);
            if ok_before && ok_after {
                let col = line[..pos].chars().count() as u32;
                return Some(LspRange::point(idx as u32, col, name.chars().count() as u32));
            }
            search_from = after;
        }
    }
    None
}

fn find_whole_word_ranges(text: &str, word: &str) -> Vec<LspRange> {
    let mut out = Vec::new();
    if word.is_empty() {
        return out;
    }
    for (idx, line) in text.lines().enumerate() {
        let mut from = 0usize;
        while let Some(rel) = line[from..].find(word) {
            let pos = from + rel;
            let after = pos + word.len();
            let ok_before = pos == 0 || !line[..pos].chars().last().map(is_ident_char).unwrap_or(false);
            let ok_after = !line[after..].chars().next().map(is_ident_char).unwrap_or(false);
            if ok_before && ok_after {
                let col = line[..pos].chars().count() as u32;
                out.push(LspRange::point(idx as u32, col, word.chars().count() as u32));
            }
            from = after;
        }
    }
    out
}

fn leading_doc_comment(text: &str, decl_line: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut docs = Vec::new();
    let mut i = decl_line;
    while i > 0 {
        i -= 1;
        let t = lines[i].trim();
        if let Some(rest) = t.strip_prefix("///") {
            docs.push(rest.trim().to_string());
        } else if let Some(rest) = t.strip_prefix("//") {
            docs.push(rest.trim().to_string());
        } else {
            break;
        }
    }
    docs.reverse();
    docs.join("\n")
}

fn ident_at(text: &str, line: u32, ch: u32) -> Option<String> {
    let l = text.lines().nth(line as usize)?;
    let chars: Vec<char> = l.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let mut idx = (ch as usize).min(chars.len().saturating_sub(1));
    if !is_ident_char(chars[idx]) {
        if idx > 0 && is_ident_char(chars[idx - 1]) {
            idx -= 1;
        } else {
            return None;
        }
    }
    let mut start = idx;
    while start > 0 && is_ident_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < chars.len() && is_ident_char(chars[end]) {
        end += 1;
    }
    Some(chars[start..end].iter().collect())
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn char_to_byte_col(s: &str, char_col: usize) -> usize {
    s.char_indices().nth(char_col).map(|(b, _)| b).unwrap_or(s.len())
}

fn extract_pos(params: &Value) -> (String, u32, u32) {
    let uri = params["textDocument"]["uri"].as_str().unwrap_or("").to_string();
    let line = params["position"]["line"].as_u64().unwrap_or(0) as u32;
    let ch = params["position"]["character"].as_u64().unwrap_or(0) as u32;
    (uri, line, ch)
}

fn make_lsp_diag(range: LspRange, severity: u32, code: &str, source: &str, message: &str) -> Value {
    json!({
        "range": range.to_json(),
        "severity": severity,
        "code": code,
        "source": format!("fef9c/{}", source),
        "message": message
    })
}

fn publish_diagnostics(uri: &str, diagnostics: Vec<Value>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": {
            "uri": uri,
            "diagnostics": diagnostics
        }
    })
}

fn json_response(id: Option<Value>, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id.unwrap_or(Value::Null),
        "result": result
    })
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file:///").or_else(|| uri.strip_prefix("file://"))?;
    let decoded = percent_decode(rest);
    if cfg!(windows) && decoded.len() >= 2 && decoded.as_bytes()[1] == b':' {
        Some(PathBuf::from(decoded.replace('/', "\\")))
    } else if uri.starts_with("file:///") && !decoded.starts_with('/') {
        Some(PathBuf::from(format!("/{}", decoded)))
    } else {
        Some(PathBuf::from(decoded))
    }
}

pub fn path_to_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if s.len() >= 2 && s.as_bytes()[1] == b':' {
        format!("file:///{}", s)
    } else if s.starts_with('/') {
        format!("file://{}", s)
    } else {
        format!("file:///{}", s)
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn read_lsp_frame<R: BufRead>(reader: &mut R) -> io::Result<Option<Vec<u8>>> {
    let mut content_length: Option<usize> = None;
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(val) = trimmed
            .strip_prefix("Content-Length:")
            .or_else(|| trimmed.strip_prefix("content-length:"))
        {
            content_length = val.trim().parse::<usize>().ok();
        }
    }
    let Some(len) = content_length else {
        return Ok(None);
    };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    Ok(Some(buf))
}

pub fn write_lsp_frame<W: Write>(writer: &mut W, msg: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(msg).unwrap_or_else(|_| b"{}".to_vec());
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}
