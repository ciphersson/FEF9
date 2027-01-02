use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize)]
pub struct SourceSpan {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub col: usize,
    pub end_line: usize,
    pub end_col: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TextPatch {
    pub file: String,
    pub start_byte: usize,
    pub end_byte: usize,
    pub line: usize,
    pub col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub old_text: String,
    pub replacement: String,
    pub applicability: &'static str,
    pub summary: String,
}

pub fn apply_patch(source: &str, patch: &TextPatch) -> Option<String> {
    if patch.start_byte > patch.end_byte || patch.end_byte > source.len() {
        return None;
    }
    if !source.is_char_boundary(patch.start_byte) || !source.is_char_boundary(patch.end_byte) {
        return None;
    }
    if &source[patch.start_byte..patch.end_byte] != patch.old_text {
        return None;
    }
    let mut out = String::with_capacity(
        source.len() - (patch.end_byte - patch.start_byte) + patch.replacement.len(),
    );
    out.push_str(&source[..patch.start_byte]);
    out.push_str(&patch.replacement);
    out.push_str(&source[patch.end_byte..]);
    Some(out)
}

pub fn apply_json_patch(source: &str, fix: &serde_json::Value) -> Option<String> {
    let start_byte = fix.get("start_byte")?.as_u64()? as usize;
    let end_byte = fix.get("end_byte")?.as_u64()? as usize;
    let old_text = fix.get("old_text")?.as_str()?;
    let replacement = fix.get("replacement")?.as_str()?;
    if start_byte > end_byte || end_byte > source.len() {
        return None;
    }
    if !source.is_char_boundary(start_byte) || !source.is_char_boundary(end_byte) {
        return None;
    }
    if &source[start_byte..end_byte] != old_text {
        return None;
    }
    let mut out = String::with_capacity(source.len() - (end_byte - start_byte) + replacement.len());
    out.push_str(&source[..start_byte]);
    out.push_str(replacement);
    out.push_str(&source[end_byte..]);
    Some(out)
}

fn byte_to_line_col(source: &str, byte_idx: usize) -> (usize, usize) {
    let clamped = byte_idx.min(source.len());
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, ch) in source.char_indices() {
        if i >= clamped {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

pub fn byte_range_to_span(file: &str, source: &str, start: usize, end: usize) -> SourceSpan {
    let s = start.min(source.len());
    let e = end.max(s).min(source.len());
    let (line, col) = byte_to_line_col(source, s);
    let (end_line, end_col) = byte_to_line_col(source, e);
    SourceSpan {
        file: file.to_string(),
        start: s,
        end: e,
        line,
        col,
        end_line,
        end_col,
    }
}

fn line_col_to_byte(source: &str, line: usize, col: usize) -> usize {
    if line == 0 {
        return 0;
    }
    let mut cur_line = 1usize;
    let mut line_start = 0usize;
    for (i, b) in source.bytes().enumerate() {
        if cur_line == line {
            break;
        }
        if b == b'\n' {
            cur_line += 1;
            line_start = i + 1;
        }
    }
    if cur_line < line {
        return source.len();
    }
    let line_end = source[line_start..]
        .find('\n')
        .map(|off| line_start + off)
        .unwrap_or(source.len());
    let target_chars = col.saturating_sub(1);
    let mut idx = line_start;
    for (seen, (off, _)) in source[line_start..line_end].char_indices().enumerate() {
        if seen == target_chars {
            return line_start + off;
        }
        idx = line_start + off;
    }
    let _ = idx;
    line_end
}

fn make_patch(
    file: &str,
    source: &str,
    start: usize,
    end: usize,
    replacement: String,
    applicability: &'static str,
    summary: String,
) -> TextPatch {
    let s = start.min(source.len());
    let e = end.max(s).min(source.len());
    let span = byte_range_to_span(file, source, s, e);
    TextPatch {
        file: file.to_string(),
        start_byte: s,
        end_byte: e,
        line: span.line,
        col: span.col,
        end_line: span.end_line,
        end_col: span.end_col,
        old_text: source[s..e].to_string(),
        replacement,
        applicability,
        summary,
    }
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_word_boundary(source: &str, start: usize, end: usize) -> bool {
    let before_ok = start == 0 || !is_ident_byte(source.as_bytes()[start - 1]);
    let after_ok = end >= source.len() || !is_ident_byte(source.as_bytes()[end]);
    before_ok && after_ok
}

fn skip_comment_or_string(bytes: &[u8], i: usize) -> Option<usize> {
    let n = bytes.len();
    if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'/' {
        let mut j = i + 2;
        while j < n && bytes[j] != b'\n' {
            j += 1;
        }
        return Some(j);
    }
    if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'*' {
        let mut j = i + 2;
        while j + 1 < n && !(bytes[j] == b'*' && bytes[j + 1] == b'/') {
            j += 1;
        }
        return Some((j + 2).min(n));
    }
    if bytes[i] == b'"' {
        let mut j = i + 1;
        while j < n {
            if bytes[j] == b'\\' && j + 1 < n {
                j += 2;
                continue;
            }
            if bytes[j] == b'"' {
                return Some(j + 1);
            }
            j += 1;
        }
        return Some(n);
    }
    None
}

fn find_ident_in_range(source: &str, range_start: usize, range_end: usize, ident: &str) -> Option<(usize, usize)> {
    if ident.is_empty() {
        return None;
    }
    let bytes = source.as_bytes();
    let end = range_end.min(bytes.len());
    let mut i = range_start.min(end);
    let ib = ident.as_bytes();
    while i < end {
        if let Some(next) = skip_comment_or_string(bytes, i) {
            i = next.min(end);
            continue;
        }
        if i + ib.len() <= end && &bytes[i..i + ib.len()] == ib && is_word_boundary(source, i, i + ib.len()) {
            return Some((i, i + ib.len()));
        }
        i += 1;
    }
    None
}

fn find_keyword_in_range(source: &str, range_start: usize, range_end: usize, kw: &str) -> Option<(usize, usize)> {
    find_ident_in_range(source, range_start, range_end, kw)
}

fn find_matching_brace(source: &str, open_brace: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    if open_brace >= bytes.len() || bytes[open_brace] != b'{' {
        return None;
    }
    let mut depth = 0i32;
    let mut i = open_brace;
    while i < bytes.len() {
        if let Some(next) = skip_comment_or_string(bytes, i) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Find `(decl_start, body_open_brace, body_close_brace_inclusive)` for `fn <fn_name>`.
fn find_fn_range(source: &str, fn_name: &str) -> Option<(usize, usize, usize)> {
    if fn_name.is_empty() || fn_name == "<source>" {
        return None;
    }
    let bytes = source.as_bytes();
    let needle = fn_name.split("__").last().unwrap_or(fn_name);
    let mut candidates = vec![fn_name];
    if needle != fn_name {
        candidates.push(needle);
    }

    for cand in candidates {
        let mut i = 0usize;
        while i < bytes.len() {
            if let Some(next) = skip_comment_or_string(bytes, i) {
                i = next;
                continue;
            }
            if i + 2 <= bytes.len() && &bytes[i..i + 2] == b"fn" && is_word_boundary(source, i, i + 2) {
                // Skip whitespace
                let mut j = i + 2;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let name_start = j;
                while j < bytes.len() && is_ident_byte(bytes[j]) {
                    j += 1;
                }
                let found_name = &source[name_start..j];
                if found_name == cand {
                    // Check line start to make sure it's not `extern "C" fn`
                    let line_start = source[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
                    let prefix = source[line_start..i].trim();
                    if prefix.starts_with("extern") {
                        i = j;
                        continue;
                    }
                    // Skip past header to body `{`, skipping `pre { ... }` / `post(...) { ... }`
                    let mut k = j;
                    let mut body_open = None;
                    while k < bytes.len() {
                        if let Some(next) = skip_comment_or_string(bytes, k) {
                            k = next;
                            continue;
                        }
                        if k + 3 <= bytes.len() && &bytes[k..k + 3] == b"pre" && is_word_boundary(source, k, k + 3) {
                            let mut p = k + 3;
                            while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                                p += 1;
                            }
                            if p < bytes.len() && bytes[p] == b'{' {
                                if let Some(close) = find_matching_brace(source, p) {
                                    k = close + 1;
                                    continue;
                                }
                            }
                        }
                        if k + 4 <= bytes.len() && &bytes[k..k + 4] == b"post" && is_word_boundary(source, k, k + 4) {
                            let mut p = k + 4;
                            while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                                p += 1;
                            }
                            if p < bytes.len() && bytes[p] == b'(' {
                                if let Some(rp) = source[p..].find(')') {
                                    p += rp + 1;
                                    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                                        p += 1;
                                    }
                                    if p < bytes.len() && bytes[p] == b'{' {
                                        if let Some(close) = find_matching_brace(source, p) {
                                            k = close + 1;
                                            continue;
                                        }
                                    }
                                }
                            }
                        }
                        if bytes[k] == b'{' {
                            body_open = Some(k);
                            break;
                        }
                        k += 1;
                    }
                    if let Some(open) = body_open {
                        let close = find_matching_brace(source, open).unwrap_or(source.len().saturating_sub(1));
                        return Some((line_start, open, close));
                    }
                }
            }
            i += 1;
        }
    }
    None
}

fn extract_backtick_tokens(msg: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = msg;
    while let Some(s) = rest.find('`') {
        let after = &rest[s + 1..];
        if let Some(e) = after.find('`') {
            out.push(after[..e].to_string());
            rest = &after[e + 1..];
        } else {
            break;
        }
    }
    out
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let m = a_chars.len();
    let n = b_chars.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut cur = vec![0usize; n + 1];
    for i in 1..=m {
        cur[0] = i;
        for j in 1..=n {
            let cost = if a_chars[i - 1] == b_chars[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[n]
}

fn find_effects_clause(source: &str, decl_start: usize, body_open: usize) -> Option<(usize, usize)> {
    let (kw_start, kw_end) = find_keyword_in_range(source, decl_start, body_open, "effects")?;
    let rest = &source[kw_end..body_open];
    let lb_rel = rest.find('[')?;
    let lb = kw_end + lb_rel;
    let rb_rel = source[lb..body_open].find(']')?;
    let rb = lb + rb_rel;
    let _ = kw_start;
    Some((lb, rb))
}

fn make_add_effect_patch(
    file: &str,
    source: &str,
    fn_name: &str,
    req_effect: &str,
    applicability: &'static str,
) -> Option<TextPatch> {
    let (decl_start, body_open, _) = find_fn_range(source, fn_name)?;
    if let Some((lb, rb)) = find_effects_clause(source, decl_start, body_open) {
        let inner = &source[lb + 1..rb];
        let existing: Vec<&str> = inner
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if existing.contains(&req_effect) {
            return None;
        }
        let new_inner = if existing.is_empty() || (existing == ["no_alloc"] && req_effect != "no_alloc") {
            req_effect.to_string()
        } else {
            let mut next = existing.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            next.push(req_effect.to_string());
            next.join(", ")
        };
        return Some(make_patch(
            file,
            source,
            lb + 1,
            rb,
            new_inner,
            applicability,
            format!("Add `{}` to `effects [...]` on `{}`", req_effect, fn_name),
        ));
    }

    // No effects [...] clause: insert right before `pre`, `post`, or `{`
    let mut insert_at = body_open;
    if let Some((ps, _)) = find_keyword_in_range(source, decl_start, body_open, "pre") {
        insert_at = insert_at.min(ps);
    }
    if let Some((ps, _)) = find_keyword_in_range(source, decl_start, body_open, "post") {
        insert_at = insert_at.min(ps);
    }
    let mut ws_start = insert_at;
    while ws_start > decl_start && source.as_bytes()[ws_start - 1].is_ascii_whitespace() {
        ws_start -= 1;
    }
    let between = &source[ws_start..insert_at];
    let replacement = if between.contains('\n') {
        format!(" effects [{}]{}", req_effect, between)
    } else {
        format!(" effects [{}] ", req_effect)
    };
    Some(make_patch(
        file,
        source,
        ws_start,
        insert_at,
        replacement,
        applicability,
        format!("Add `effects [{}]` to `{}`", req_effect, fn_name),
    ))
}

fn make_remove_effect_patch(
    file: &str,
    source: &str,
    fn_name: &str,
    rm_effect: &str,
) -> Option<TextPatch> {
    let (decl_start, body_open, _) = find_fn_range(source, fn_name)?;
    let (lb, rb) = find_effects_clause(source, decl_start, body_open)?;
    let inner = &source[lb + 1..rb];
    let remaining: Vec<&str> = inner
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != rm_effect)
        .collect();
    let new_inner = if remaining.is_empty() {
        "no_alloc".to_string()
    } else {
        remaining.join(", ")
    };
    Some(make_patch(
        file,
        source,
        lb + 1,
        rb,
        new_inner,
        "maybe-incorrect",
        format!("Remove bare-mode forbidden effect `{}` from `{}`", rm_effect, fn_name),
    ))
}

fn stdlib_module_for_symbol(sym: &str) -> Option<&'static str> {
    match sym {
        "sha256_hex"
        | "sha256_bytes"
        | "hmac_sha256"
        | "hmac_sha256_hex"
        | "chacha20_poly1305_seal"
        | "chacha20_poly1305_open"
        | "chacha20_block"
        | "chacha20_xor"
        | "poly1305_mac"
        | "ct_eq"
        | "bytes_to_hex" => Some("std::crypto"),
        "exists" | "is_dir" | "create_dir" | "read_dir" | "remove_file" => Some("std::fs"),
        "unix_timestamp" | "sleep_ms" => Some("std::time"),
        "next_u64" | "range_i64" | "fill_bytes" => Some("std::rand"),
        "spawn" | "yield_now" => Some("std::thread"),
        "http_get" | "http_post" | "http_serve_once" => Some("std::http"),
        "net_tcp_listen"
        | "net_tcp_accept"
        | "net_tcp_connect"
        | "net_tcp_read"
        | "net_tcp_write"
        | "net_tcp_close" => Some("std::net"),
        _ => None,
    }
}

fn extract_declared_fns(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = source.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(next) = skip_comment_or_string(bytes, i) {
            i = next;
            continue;
        }
        if i + 2 <= bytes.len() && &bytes[i..i + 2] == b"fn" && is_word_boundary(source, i, i + 2) {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let s = j;
            while j < bytes.len() && is_ident_byte(bytes[j]) {
                j += 1;
            }
            if j > s {
                out.push(source[s..j].to_string());
            }
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

fn extract_local_names_in_fn(source: &str, decl_start: usize, body_open: usize, body_close: usize) -> Vec<String> {
    let mut out = Vec::new();
    // Params from header
    if let Some(lp_rel) = source[decl_start..body_open].find('(') {
        let lp = decl_start + lp_rel;
        if let Some(rp_rel) = source[lp..body_open].find(')') {
            let params_str = &source[lp + 1..lp + rp_rel];
            for p in params_str.split(',') {
                let p = p.trim();
                if let Some(colon) = p.find(':') {
                    let name = p[..colon].trim();
                    if !name.is_empty() && name != "self" && !name.starts_with('&') {
                        out.push(name.to_string());
                    }
                }
            }
        }
    }
    // `let [mut] <name>` inside body
    let bytes = source.as_bytes();
    let mut i = body_open;
    let end = body_close.min(bytes.len());
    while i < end {
        if let Some(next) = skip_comment_or_string(bytes, i) {
            i = next.min(end);
            continue;
        }
        if i + 3 <= end && &bytes[i..i + 3] == b"let" && is_word_boundary(source, i, i + 3) {
            let mut j = i + 3;
            while j < end && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j + 3 <= end && &bytes[j..j + 3] == b"mut" && is_word_boundary(source, j, j + 3) {
                j += 3;
                while j < end && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
            }
            let s = j;
            while j < end && is_ident_byte(bytes[j]) {
                j += 1;
            }
            if j > s {
                out.push(source[s..j].to_string());
            }
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

fn find_line_range(source: &str, byte_pos: usize) -> (usize, usize) {
    let p = byte_pos.min(source.len());
    let line_start = source[..p].rfind('\n').map(|x| x + 1).unwrap_or(0);
    let line_end = source[p..]
        .find('\n')
        .map(|x| p + x + 1)
        .unwrap_or(source.len());
    (line_start, line_end)
}

fn to_snake_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit()) {
                out.push('_');
            } else if i > 0 && chars[i - 1].is_ascii_uppercase() && i + 1 < chars.len() && chars[i + 1].is_ascii_lowercase() {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn find_lifetime_patch(file: &str, source: &str) -> Option<TextPatch> {
    let bytes = source.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(next) = skip_comment_or_string(bytes, i) {
            i = next;
            continue;
        }
        if bytes[i] == b'\'' {
            let mut j = i + 1;
            if j < bytes.len() && (bytes[j].is_ascii_alphabetic() || bytes[j] == b'_') {
                j += 1;
                while j < bytes.len() && is_ident_byte(bytes[j]) {
                    j += 1;
                }
                // Ignore char literals like `'a'`
                if j < bytes.len() && bytes[j] == b'\'' {
                    i = j + 1;
                    continue;
                }
                let lt = &source[i..j];
                // Case 1: `<'a>` -> remove entire `<'a>`
                if i > 0 && bytes[i - 1] == b'<' && j < bytes.len() && bytes[j] == b'>' {
                    return Some(make_patch(
                        file,
                        source,
                        i - 1,
                        j + 1,
                        String::new(),
                        "machine-applicable",
                        format!("Remove manual lifetime parameter `<{}>` (forbidden in FEF9)", lt),
                    ));
                }
                // Case 2: `'a, ` inside `<'a, T>` -> remove `'a, `
                let mut k = j;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b',' {
                    k += 1;
                    while k < bytes.len() && bytes[k] == b' ' {
                        k += 1;
                    }
                    return Some(make_patch(
                        file,
                        source,
                        i,
                        k,
                        String::new(),
                        "machine-applicable",
                        format!("Remove manual lifetime `{}`", lt),
                    ));
                }
                // Case 3: `&'a mut ` or `&'a ` -> remove `'a `
                let mut m = j;
                while m < bytes.len() && bytes[m] == b' ' {
                    m += 1;
                }
                return Some(make_patch(
                    file,
                    source,
                    i,
                    m,
                    String::new(),
                    "machine-applicable",
                    format!("Remove manual lifetime `{}`", lt),
                ));
            }
        }
        i += 1;
    }
    None
}

fn default_summary_for_code(code: &str) -> &'static str {
    match code {
        "E0101" | "E0102" | "E0103" => "Fix invalid token or unterminated literal/comment.",
        "E0201" => "Fix syntax error at the highlighted token.",
        "E0301" => "Rename or remove the duplicate function declaration.",
        "E0302" => "Declare the missing variable or fix its spelling.",
        "E0303" => "Declare the function, fix its spelling, or add `use std::<module>`.",
        "E0304" => "Match the callee's expected argument count.",
        "E0305" => "Convert or change the expression to match the expected type.",
        "E0306" => "Check the struct, field, enum, or variant name.",
        "E0307" => "Index only arrays, slices, or maps with a valid index type.",
        "E0308" => "Change `let` to `let mut` for this binding.",
        "E0309" => "Return a value matching the function's declared return type.",
        "E0310" => "Align inner matrix dimensions for `a @ b` ([M, K] @ [K, N]).",
        "E0311" => "Implement the required trait bound for the type argument.",
        "E0312" => "Pass the expected generic type arguments `::<T>`.",
        "E0313" => "Break the recursive generic instantiation.",
        "E0314" => "Add the missing enum variant arms or `_ => ...` to the `match`.",
        "E0315" => "Use `?` only on `Option`/`Result` inside a fn returning `Option`/`Result`.",
        "E0316" => "Mark the referenced item `pub` or keep access within its module.",
        "E0401" => "Remove manual lifetime annotations (`<'a>` is forbidden in FEF9).",
        "E0402" | "E0406" => "End the earlier borrow or borrow disjoint struct fields.",
        "E0403" | "E0407" => "Borrow (`&x`) instead of moving, or avoid moving inside a loop.",
        "E0404" | "E0405" => "Return an owned value (`String`/`Vec<T>`) instead of a local reference.",
        "E0408" => "Hoist the shorter-lived value above the mutable reference slot or store an owned value.",
        "E0409" => "Store owned data, an `i64` index, or an `ArenaRef<T>` instead of a reference field.",
        "E0410" => "Pass owned values or `ArenaRef<T>` into `async fn` instead of borrows across `.await`.",
        "E0411" => "Pass `&mut` as a parameter or return the updated value instead of mutating a captured outer variable.",
        "E0501" => "Remove `std::*` imports and OS effects in `--mode=bare`.",
        "E0502" => "Remove the effect exceeding the `fef9.toml` ceiling.",
        "E0503" => "Add the callee's required effect to `effects [...]`.",
        "E0504" => "Remove `pure` or remove the impure effect/call.",
        "E0505" => "Add `concurrent` to `effects [...]` and use `Send` types.",
        "E0601" | "E0602" => "Fix caller arguments (`pre`) or return value (`post`).",
        "E0701" => "Ensure pointer is non-null and live before access.",
        "E0702" => "Ensure array/slice index is within bounds.",
        "E0703" => "Initialize memory before reading it.",
        "E0704" => "Eliminate overlapping mutable references.",
        "E0705" => "Align MMIO address to the access width.",
        "E0706" => "Guard against signed `i64` arithmetic overflow.",
        "E0901" => "Wrap the FFI or raw-pointer call in `unsafe { ... }`.",
        "E0902" => "Add `ffi` to the caller's `effects [...]`.",
        "E0903" | "E1003" => "Verify and refresh `fef9.lock.json` SHA-256 checksums.",
        "E0904" => "Add a `// SAFETY: <invariant>` comment immediately above `unsafe { ... }`.",
        "E0905" => "Add a `// FFI: <ABI contract>` comment immediately above `extern \"C\" fn`.",
        "E1001" => "Break the circular module/include dependency.",
        "E1002" => "Remove the dependency effect outside `max_effects`.",
        "E1004" => "Resolve the conflicting SemVer requirement in `fef9.toml`.",
        "E1005" => "Fix the missing module or manifest file path.",
        "L0101" => "Rename the function to `snake_case`.",
        "L0102" => "Add an explicit `effects [...]` clause on the `pub fn`.",
        "L0103" => "Remove the impure effect from `pure fn` or remove `pure`.",
        "L0104" => "Remove the unreachable `match` arm.",
        "L0105" => "Prefix unused variable with `_` or remove unnecessary `mut`.",
        "L0106" => "Sort and deduplicate `effects [...]` alphabetically.",
        "L0107" => "Sort and deduplicate `use` imports alphabetically.",
        "L0108" => "Remove trailing `;` or simplify redundant boolean comparison.",
        _ => "Inspect the highlighted diagnostic span and resolve the reported issue.",
    }
}

fn find_best_span(
    raw: &serde_json::Value,
    file: &str,
    source: &str,
    code: &str,
    symbol: &str,
    tokens: &[String],
) -> SourceSpan {
    // 1. Preserve valid existing span from parser/lexer
    let raw_line = raw["span"]["line"].as_u64().unwrap_or(0) as usize;
    if raw_line > 0 {
        let raw_col = raw["span"]["col"].as_u64().unwrap_or(1) as usize;
        let raw_start = raw["span"]["start"].as_u64().unwrap_or(0) as usize;
        let raw_end = raw["span"]["end"].as_u64().unwrap_or(raw_start as u64) as usize;
        let start = if raw_start < source.len() && (raw_start > 0 || raw_line == 1) {
            raw_start
        } else {
            line_col_to_byte(source, raw_line, raw_col)
        };
        let end = if raw_end > start && raw_end <= source.len() {
            raw_end
        } else {
            (start + 1).min(source.len())
        };
        return byte_range_to_span(file, source, start, end);
    }

    // 2. Manual lifetime anywhere
    if code == "E0401" {
        if let Some(p) = find_lifetime_patch(file, source) {
            return byte_range_to_span(file, source, p.start_byte, p.end_byte);
        }
    }

    // 3. Search inside enclosing function if available
    if let Some((decl_start, body_open, body_close)) = find_fn_range(source, symbol) {
        for tok in tokens {
            if tok != symbol && !tok.contains("::") && !tok.contains(' ') {
                if let Some((s, e)) = find_ident_in_range(source, body_open, body_close, tok) {
                    return byte_range_to_span(file, source, s, e);
                }
            }
        }
        let fn_tok = symbol.split("__").last().unwrap_or(symbol);
        if let Some((s, e)) = find_ident_in_range(source, decl_start, body_open, fn_tok) {
            return byte_range_to_span(file, source, s, e);
        }
        return byte_range_to_span(file, source, decl_start, body_open.min(source.len()));
    }

    // 4. Search any backtick token across file
    for tok in tokens {
        if !tok.is_empty() && !tok.contains(' ') && !tok.contains("::") {
            if let Some((s, e)) = find_ident_in_range(source, 0, source.len(), tok) {
                return byte_range_to_span(file, source, s, e);
            }
        }
    }

    let end = source.find('\n').unwrap_or(source.len()).min(source.len());
    byte_range_to_span(file, source, 0, end.max(1).min(source.len()))
}

fn compute_fix(
    file: &str,
    source: &str,
    code: &str,
    symbol: &str,
    message: &str,
    tokens: &[String],
    fallback_span: &SourceSpan,
) -> Option<TextPatch> {
    if source.is_empty() {
        return None;
    }

    match code {
        "E0308" => {
            let var = tokens.first()?.as_str();
            let (decl_start, body_open, body_close) = find_fn_range(source, symbol)
                .unwrap_or((0, 0, source.len()));
            // Find `let <var>` without `mut`
            let bytes = source.as_bytes();
            let end = body_close.min(bytes.len());
            let mut i = body_open.min(end);
            let _ = decl_start;
            while i < end {
                if let Some(next) = skip_comment_or_string(bytes, i) {
                    i = next.min(end);
                    continue;
                }
                if i + 3 <= end && &bytes[i..i + 3] == b"let" && is_word_boundary(source, i, i + 3) {
                    let mut j = i + 3;
                    while j < end && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j + 3 <= end && &bytes[j..j + 3] == b"mut" && is_word_boundary(source, j, j + 3) {
                        i = j + 3;
                        continue;
                    }
                    if j + var.len() <= end
                        && &bytes[j..j + var.len()] == var.as_bytes()
                        && is_word_boundary(source, j, j + var.len())
                    {
                        return Some(make_patch(
                            file,
                            source,
                            i,
                            j + var.len(),
                            format!("let mut {}", var),
                            "machine-applicable",
                            format!("Make binding `{}` mutable with `let mut`", var),
                        ));
                    }
                }
                i += 1;
            }
            None
        }
        "E0401" => find_lifetime_patch(file, source),
        "E0503" => {
            let req = if let Some(pos) = message.find("effects [") {
                let after = &message[pos + 9..];
                after.find(']').map(|e| after[..e].trim().to_string())
            } else {
                tokens.last().cloned()
            }?;
            make_add_effect_patch(file, source, symbol, &req, "machine-applicable")
        }
        "E0505" => make_add_effect_patch(file, source, symbol, "concurrent", "machine-applicable"),
        "E0504" | "L0103" => {
            let (decl_start, body_open, _) = find_fn_range(source, symbol)?;
            let (ps, pe) = find_keyword_in_range(source, decl_start, body_open, "pure")?;
            let mut del_end = pe;
            while del_end < body_open && source.as_bytes()[del_end] == b' ' {
                del_end += 1;
            }
            Some(make_patch(
                file,
                source,
                ps,
                del_end,
                String::new(),
                "maybe-incorrect",
                format!("Remove `pure` qualifier from `{}`", symbol),
            ))
        }
        "E0501" => {
            if message.contains("Import `") || message.contains("imports `") {
                let imp = tokens.iter().find(|t| t.contains("std::")).or_else(|| tokens.first())?;
                // Find the line `use <imp>`
                let mut offset = 0usize;
                for line_raw in source.split_inclusive('\n') {
                    let trimmed = line_raw.trim();
                    if let Some(after_use) = trimmed.strip_prefix("use ") {
                        let target = after_use.trim();
                        if target == imp.as_str() || target.starts_with(&format!("{}::", imp)) {
                            return Some(make_patch(
                                file,
                                source,
                                offset,
                                offset + line_raw.len(),
                                String::new(),
                                "machine-applicable",
                                format!("Remove bare-mode forbidden import `use {}`", target),
                            ));
                        }
                    }
                    offset += line_raw.len();
                }
            }
            if message.contains("Effect `") {
                let eff = tokens.first()?;
                let fn_name = tokens.get(1).map(String::as_str).unwrap_or(symbol);
                return make_remove_effect_patch(file, source, fn_name, eff);
            }
            None
        }
        "E0901" => {
            let callee = tokens.get(1).or_else(|| tokens.first())?;
            let (_, body_open, body_close) = find_fn_range(source, symbol)
                .unwrap_or((0, 0, source.len()));
            let call_needle = format!("{}(", callee);
            let mut search_from = body_open;
            while search_from < body_close {
                let rel = source[search_from..body_close].find(&call_needle)?;
                let call_pos = search_from + rel;
                if call_pos > 0 && is_ident_byte(source.as_bytes()[call_pos - 1]) {
                    search_from = call_pos + call_needle.len();
                    continue;
                }
                let (ls, le) = find_line_range(source, call_pos);
                let line_slice = &source[ls..le];
                let line_no_nl = line_slice.trim_end_matches(&['\r', '\n'][..]);
                let leading_ws_len = line_no_nl.len() - line_no_nl.trim_start().len();
                let stmt_start = ls + leading_ws_len;
                let stmt_end = ls + line_no_nl.trim_end().len();
                let stmt = &source[stmt_start..stmt_end];
                return Some(make_patch(
                    file,
                    source,
                    stmt_start,
                    stmt_end,
                    format!("unsafe {{ {} }}", stmt),
                    "machine-applicable",
                    format!("Wrap `{}` call inside `unsafe {{ ... }}`", callee),
                ));
            }
            None
        }
        "E0902" => make_add_effect_patch(file, source, symbol, "ffi", "machine-applicable"),
        "E0904" => {
            let start = fallback_span.start.min(source.len());
            let (ls, _) = find_line_range(source, start);
            let line_slice = &source[ls..source.len().min(start.max(ls))];
            let indent: String = line_slice.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            Some(make_patch(
                file,
                source,
                ls,
                ls,
                format!("{}// SAFETY: <document pointer/alignment/lifetime invariant>\n", indent),
                "has-placeholders",
                "Insert `// SAFETY:` contract comment above `unsafe { ... }`".into(),
            ))
        }
        "E0905" => {
            let start = fallback_span.start.min(source.len());
            let (ls, _) = find_line_range(source, start);
            Some(make_patch(
                file,
                source,
                ls,
                ls,
                "// FFI: <document ABI, nullability, and ownership contract>\n".into(),
                "has-placeholders",
                "Insert `// FFI:` contract comment above `extern \"C\" fn`".into(),
            ))
        }
        "E0303" => {
            let callee = tokens.first()?;
            if let Some(std_mod) = stdlib_module_for_symbol(callee) {
                let use_stmt = format!("use {}", std_mod);
                if !source.lines().any(|l| l.trim() == use_stmt) {
                    let insert_at = if let Some(line0) = source.lines().next() {
                        if line0.trim_start().starts_with("module ") {
                            source.find('\n').map(|p| p + 1).unwrap_or(source.len())
                        } else {
                            0
                        }
                    } else {
                        0
                    };
                    let nl = if source.contains("\r\n") { "\r\n" } else { "\n" };
                    let rep = if insert_at == source.len() && !source.ends_with('\n') {
                        format!("{}{}{}", nl, use_stmt, nl)
                    } else {
                        format!("{}{}", use_stmt, nl)
                    };
                    return Some(make_patch(
                        file,
                        source,
                        insert_at,
                        insert_at,
                        rep,
                        "machine-applicable",
                        format!("Import `{}` for `{}`", std_mod, callee),
                    ));
                }
            }
            let declared = extract_declared_fns(source);
            let mut best: Option<(usize, String)> = None;
            for f in declared {
                if f == *callee {
                    continue;
                }
                let d = levenshtein(callee, &f);
                if d <= 2 && best.as_ref().map(|(bd, _)| d < *bd).unwrap_or(true) {
                    best = Some((d, f));
                }
            }
            if let Some((_, sug)) = best {
                let (_, body_open, body_close) = find_fn_range(source, symbol).unwrap_or((0, 0, source.len()));
                if let Some((s, e)) = find_ident_in_range(source, body_open, body_close, callee) {
                    return Some(make_patch(
                        file,
                        source,
                        s,
                        e,
                        sug.clone(),
                        "maybe-incorrect",
                        format!("Replace undefined function `{}` with `{}`", callee, sug),
                    ));
                }
            }
            None
        }
        "E0302" => {
            let var = tokens.first()?;
            let (decl_start, body_open, body_close) = find_fn_range(source, symbol)?;
            let (vs, ve) = find_ident_in_range(source, body_open, body_close, var)?;
            let locals = extract_local_names_in_fn(source, decl_start, body_open, body_close);
            let mut best: Option<(usize, String)> = None;
            for loc in locals {
                if loc == *var {
                    continue;
                }
                let d = levenshtein(var, &loc);
                if d <= 2 && best.as_ref().map(|(bd, _)| d < *bd).unwrap_or(true) {
                    best = Some((d, loc));
                }
            }
            if let Some((_, sug)) = best {
                return Some(make_patch(
                    file,
                    source,
                    vs,
                    ve,
                    sug.clone(),
                    "maybe-incorrect",
                    format!("Replace undefined variable `{}` with `{}`", var, sug),
                ));
            }
            let (ls, _) = find_line_range(source, vs);
            let indent_len = source[ls..vs].bytes().take_while(|b| *b == b' ' || *b == b'\t').count();
            let indent = &source[ls..ls + indent_len];
            let nl = if source.contains("\r\n") { "\r\n" } else { "\n" };
            Some(make_patch(
                file,
                source,
                ls,
                ls,
                format!("{}let {}: i64 = 0{}", indent, var, nl),
                "has-placeholders",
                format!("Declare missing variable `{}` before use", var),
            ))
        }
        "E0314" => {
            let en = tokens.first()?;
            let (_, body_open, body_close) = find_fn_range(source, symbol)?;
            let (ms, _) = find_keyword_in_range(source, body_open, body_close, "match")?;
            let brace_rel = source[ms..body_close].find('{')?;
            let open = ms + brace_rel;
            let close = find_matching_brace(source, open)?;
            let (close_ls, _) = find_line_range(source, close);
            let indent_len = source[close_ls..close]
                .bytes()
                .take_while(|b| *b == b' ' || *b == b'\t')
                .count();
            let arm_indent = format!("{}    ", &source[close_ls..close_ls + indent_len]);
            let nl = if source.contains("\r\n") { "\r\n" } else { "\n" };
            let missing_str = message
                .split("missing variant(s):")
                .nth(1)
                .map(str::trim)
                .unwrap_or("");
            let mut arms = String::new();
            for v in missing_str.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                arms.push_str(&format!("{}{}::{} => {{ /* TODO */ }}{}", arm_indent, en, v, nl));
            }
            if arms.is_empty() {
                arms.push_str(&format!("{}_ => {{ /* TODO */ }}{}", arm_indent, nl));
            }
            Some(make_patch(
                file,
                source,
                close_ls,
                close_ls,
                arms,
                "has-placeholders",
                format!("Add missing arm(s) for enum `{}` match", en),
            ))
        }
        "L0101" => {
            let fn_tok = symbol.split("__").last().unwrap_or(symbol);
            let snake = to_snake_case(fn_tok);
            let (decl_start, body_open, _) = find_fn_range(source, symbol)?;
            let (ns, ne) = find_ident_in_range(source, decl_start, body_open, fn_tok)?;
            Some(make_patch(
                file,
                source,
                ns,
                ne,
                snake.clone(),
                "maybe-incorrect",
                format!("Rename `{}` to snake_case `{}`", fn_tok, snake),
            ))
        }
        "L0102" => make_add_effect_patch(file, source, symbol, "no_alloc", "machine-applicable"),
        "L0105" => {
            let var = tokens.first()?;
            let (_, body_open, body_close) = find_fn_range(source, symbol)
                .unwrap_or((0, 0, source.len()));
            let bytes = source.as_bytes();
            let end = body_close.min(bytes.len());
            let mut i = body_open.min(end);
            while i < end {
                if let Some(next) = skip_comment_or_string(bytes, i) {
                    i = next.min(end);
                    continue;
                }
                if i + 3 <= end && &bytes[i..i + 3] == b"let" && is_word_boundary(source, i, i + 3) {
                    let mut j = i + 3;
                    while j < end && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    let mut is_mut = false;
                    let mut_start = j;
                    if j + 3 <= end && &bytes[j..j + 3] == b"mut" && is_word_boundary(source, j, j + 3) {
                        is_mut = true;
                        j += 3;
                        while j < end && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                    }
                    if j + var.len() <= end
                        && &bytes[j..j + var.len()] == var.as_bytes()
                        && is_word_boundary(source, j, j + var.len())
                    {
                        if message.contains("does not need to be mutable") && is_mut {
                            return Some(make_patch(
                                file,
                                source,
                                i,
                                j + var.len(),
                                format!("let {}", var),
                                "machine-applicable",
                                format!("Remove unnecessary `mut` on `{}`", var),
                            ));
                        }
                        if message.contains("Unused variable") {
                            let _ = mut_start;
                            return Some(make_patch(
                                file,
                                source,
                                j,
                                j + var.len(),
                                format!("_{}", var),
                                "machine-applicable",
                                format!("Prefix unused variable `{}` with `_`", var),
                            ));
                        }
                    }
                }
                i += 1;
            }
            None
        }
        "L0106" => {
            let (decl_start, body_open, _) = find_fn_range(source, symbol)?;
            let (lb, rb) = find_effects_clause(source, decl_start, body_open)?;
            let inner = &source[lb + 1..rb];
            let mut effs: Vec<String> = inner
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
            effs.sort();
            effs.dedup();
            Some(make_patch(
                file,
                source,
                lb + 1,
                rb,
                effs.join(", "),
                "machine-applicable",
                format!("Sort and deduplicate `effects [...]` on `{}`", symbol),
            ))
        }
        "L0107" => {
            let mut first_start: Option<usize> = None;
            let mut last_end: usize = 0;
            let mut imports: Vec<String> = Vec::new();
            let mut offset = 0usize;
            for line_raw in source.split_inclusive('\n') {
                let trimmed = line_raw.trim();
                if let Some(after) = trimmed.strip_prefix("use ") {
                    if first_start.is_none() {
                        first_start = Some(offset);
                    }
                    last_end = offset + line_raw.len();
                    imports.push(after.trim().to_string());
                } else if first_start.is_some() && !trimmed.is_empty() {
                    break;
                }
                offset += line_raw.len();
            }
            let bs = first_start?;
            imports.sort();
            imports.dedup();
            let nl = if source.contains("\r\n") { "\r\n" } else { "\n" };
            let replacement = imports
                .iter()
                .map(|i| format!("use {}{}", i, nl))
                .collect::<String>();
            Some(make_patch(
                file,
                source,
                bs,
                last_end,
                replacement,
                "machine-applicable",
                "Sort and deduplicate `use` imports alphabetically".to_string(),
            ))
        }
        "L0108" => {
            if let Some(after) = message.strip_prefix("Unnecessary trailing semicolon on line ") {
                let line_num: usize = after.split_whitespace().next()?.parse().ok()?;
                let line_start = line_col_to_byte(source, line_num, 1);
                let (_, line_end) = find_line_range(source, line_start);
                let line_bytes = &source.as_bytes()[line_start..line_end];
                let mut i = 0usize;
                let mut in_str = false;
                let mut last_semi: Option<usize> = None;
                while i < line_bytes.len() {
                    if in_str {
                        if line_bytes[i] == b'\\' && i + 1 < line_bytes.len() {
                            i += 2;
                            continue;
                        }
                        if line_bytes[i] == b'"' {
                            in_str = false;
                        }
                        i += 1;
                        continue;
                    }
                    if i + 1 < line_bytes.len() && line_bytes[i] == b'/' && line_bytes[i + 1] == b'/' {
                        break;
                    }
                    if line_bytes[i] == b'"' {
                        in_str = true;
                        i += 1;
                        continue;
                    }
                    if line_bytes[i] == b';' {
                        last_semi = Some(line_start + i);
                    }
                    i += 1;
                }
                let semi_pos = last_semi?;
                return Some(make_patch(
                    file,
                    source,
                    semi_pos,
                    semi_pos + 1,
                    String::new(),
                    "machine-applicable",
                    format!("Remove trailing semicolon on line {}", line_num),
                ));
            }
            // Redundant boolean comparison: `<ident> == true|false` or `<ident> != true|false`
            let (_, body_open, body_close) = find_fn_range(source, symbol)
                .unwrap_or((0, 0, source.len()));
            let body = &source[body_open..body_close];
            for (pat, negate) in [
                (" == true", false),
                (" != false", false),
                (" == false", true),
                (" != true", true),
            ] {
                if let Some(rel) = body.find(pat) {
                    let op_start = body_open + rel;
                    let op_end = op_start + pat.len();
                    let mut id_end = op_start;
                    while id_end > body_open && source.as_bytes()[id_end - 1].is_ascii_whitespace() {
                        id_end -= 1;
                    }
                    let mut id_start = id_end;
                    while id_start > body_open && is_ident_byte(source.as_bytes()[id_start - 1]) {
                        id_start -= 1;
                    }
                    if id_start < id_end {
                        let ident = &source[id_start..id_end];
                        let rep = if negate { format!("!{}", ident) } else { ident.to_string() };
                        return Some(make_patch(
                            file,
                            source,
                            id_start,
                            op_end,
                            rep,
                            "machine-applicable",
                            format!("Simplify redundant boolean comparison on `{}`", ident),
                        ));
                    }
                }
            }
            None
        }
        _ => None,
    }
    .or_else(|| {
        // Guaranteed concrete anchored patch object for every diagnostic on non-empty source
        let mut s_idx = fallback_span.start.min(source.len());
        let mut e_idx = fallback_span.end.min(source.len()).max(s_idx);
        while s_idx > 0 && !source.is_char_boundary(s_idx) {
            s_idx -= 1;
        }
        while e_idx < source.len() && !source.is_char_boundary(e_idx) {
            e_idx += 1;
        }
        Some(make_patch(
            file,
            source,
            s_idx,
            e_idx,
            source[s_idx..e_idx].to_string(),
            "has-placeholders",
            default_summary_for_code(code).to_string(),
        ))
    })
}

pub fn enrich_diagnostic(raw: &serde_json::Value, file: &str, source: &str) -> serde_json::Value {
    let mut obj = raw.clone();
    if !obj.is_object() {
        obj = serde_json::json!({ "code": "ERR", "severity": "error", "stage": "", "message": raw.to_string() });
    }
    let code = obj["code"].as_str().unwrap_or("ERR").to_string();
    let message = obj["message"].as_str().unwrap_or("").to_string();
    let symbol = obj["symbol"]
        .as_str()
        .or_else(|| obj["function"].as_str())
        .unwrap_or("")
        .to_string();
    let tokens = extract_backtick_tokens(&message);
    let span = find_best_span(&obj, file, source, &code, &symbol, &tokens);
    let fix = compute_fix(file, source, &code, &symbol, &message, &tokens, &span);

    let map = obj.as_object_mut().unwrap();
    map.insert("span".to_string(), serde_json::to_value(&span).unwrap());
    map.insert(
        "fix".to_string(),
        fix.map(|p| serde_json::to_value(p).unwrap())
            .unwrap_or(serde_json::Value::Null),
    );
    obj
}

pub fn enrich_diagnostics(raw_errs: Vec<serde_json::Value>, file: &str, source: &str) -> Vec<serde_json::Value> {
    raw_errs
        .into_iter()
        .map(|e| enrich_diagnostic(&e, file, source))
        .collect()
}

pub fn render_human(
    code: &str,
    severity: &str,
    stage: &str,
    message: &str,
    file: Option<&str>,
    line: usize,
    col: usize,
    len: usize,
    source: Option<&str>,
) -> String {
    let mut out = format!("{}[{}] ({}): {}\n", severity, code, stage, message);
    if line > 0 {
        let col_disp = col.max(1);
        let loc = file.unwrap_or("<input>");
        out.push_str(&format!("  --> {}:{}:{}\n", loc, line, col_disp));
        if let Some(src) = source {
            if let Some(src_line) = src.lines().nth(line - 1) {
                let gutter = format!("{} | ", line);
                let pad = " ".repeat(gutter.len().saturating_sub(2));
                out.push_str(&format!("{}|\n", pad));
                out.push_str(&format!("{}{}\n", gutter, src_line));
                let caret_offset = col_disp.saturating_sub(1).min(src_line.len());
                let caret_len = len.max(1).min(src_line.len().saturating_sub(caret_offset).max(1));
                out.push_str(&format!(
                    "{}| {}{}\n",
                    pad,
                    " ".repeat(caret_offset),
                    "^".repeat(caret_len)
                ));
            }
        }
    }
    out
}

pub fn render_json_diag(v: &serde_json::Value, fallback_file: &str, source: Option<&str>) -> String {
    let code = v["code"].as_str().unwrap_or("ERR");
    let severity = v["severity"].as_str().unwrap_or("error");
    let stage = v["stage"].as_str().unwrap_or("");
    let message = v["message"].as_str().unwrap_or("");
    let span = &v["span"];
    let line = span["line"].as_u64().unwrap_or(0) as usize;
    let col = span["col"].as_u64().unwrap_or(0) as usize;
    let start = span["start"].as_u64().unwrap_or(0) as usize;
    let end = span["end"].as_u64().unwrap_or(start as u64) as usize;
    let len = end.saturating_sub(start).max(1);
    let file = span["file"].as_str().unwrap_or(fallback_file);
    let mut out = render_human(code, severity, stage, message, Some(file), line, col, len, source);
    if let Some(summary) = v.get("fix").and_then(|f| f.get("summary")).and_then(|s| s.as_str()) {
        out.push_str(&format!("  = help: {}\n", summary));
    }
    out
}
