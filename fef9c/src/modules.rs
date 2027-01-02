use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use crate::codegen::{CompileMode, LlvmEmitter};
use crate::driver::{compile_ir_to_obj, link_objects};
use crate::ffi_audit::sha256_hex;
use crate::frontend::{Diagnostic, Lexer, Parser, Span, resolve_std_module};
use crate::monomorph::monomorphize_program;
use crate::{Expr, MatchArm, Pattern, Program, Stmt, TypeExpr, VariantPayload};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleInterface {
    pub module_name: String,
    pub source_sha256: String,
    pub cache_key: String,
    pub exported_fns: Vec<String>,
    pub obj_path: String,
}

#[derive(Debug, Clone)]
pub struct IncrementalBuildReport {
    pub compiled_modules: Vec<String>,
    pub cached_modules: Vec<String>,
    pub output_bin: PathBuf,
}

struct GraphLoader {
    visiting: Vec<PathBuf>,
    loaded: HashSet<PathBuf>,
    dep_entries: HashMap<String, PathBuf>,
    merged: Program,
    diags: Vec<Diagnostic>,
    lex_ns: u128,
    parse_ns: u128,
}

pub fn load_program_graph(entry_path: &Path) -> Result<(Program, Vec<Diagnostic>), String> {
    load_program_graph_with_deps(entry_path, &HashMap::new())
}

pub fn load_program_graph_timed(entry_path: &Path) -> Result<(Program, Vec<Diagnostic>, f64, f64), String> {
    let mut loader = GraphLoader {
        visiting: Vec::new(),
        loaded: HashSet::new(),
        dep_entries: HashMap::new(),
        merged: Program::default(),
        diags: Vec::new(),
        lex_ns: 0,
        parse_ns: 0,
    };
    loader.load_file(entry_path, None, false)?;
    Ok((
        loader.merged,
        loader.diags,
        loader.lex_ns as f64 / 1_000_000.0,
        loader.parse_ns as f64 / 1_000_000.0,
    ))
}

pub fn load_program_graph_with_deps(
    entry_path: &Path,
    dep_entries: &HashMap<String, PathBuf>,
) -> Result<(Program, Vec<Diagnostic>), String> {
    let mut loader = GraphLoader {
        visiting: Vec::new(),
        loaded: HashSet::new(),
        dep_entries: dep_entries.clone(),
        merged: Program::default(),
        diags: Vec::new(),
        lex_ns: 0,
        parse_ns: 0,
    };
    loader.load_file(entry_path, None, false)?;
    Ok((loader.merged, loader.diags))
}

impl GraphLoader {
    fn load_file(
        &mut self,
        path: &Path,
        namespace: Option<&str>,
        is_std: bool,
    ) -> Result<(), String> {
        let canonical = fs::canonicalize(path)
            .map_err(|e| format!("Failed to resolve `{}`: {}", path.display(), e))?;

        if let Some(cycle_idx) = self.visiting.iter().position(|p| p == &canonical) {
            let mut chain: Vec<String> = self.visiting[cycle_idx..]
                .iter()
                .map(|p| p.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string())
                .collect();
            chain.push(canonical.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string());
            self.diags.push(Diagnostic {
                code: "E1001",
                severity: "error",
                stage: "modules",
                message: format!("Circular module dependency detected: {}", chain.join(" -> ")),
                span: Span { start: 0, end: 0, line: 1, col: 1 },
            });
            return Ok(());
        }

        if self.loaded.contains(&canonical) {
            return Ok(());
        }

        let src = fs::read_to_string(&canonical)
            .map_err(|e| format!("Failed to read `{}`: {}", canonical.display(), e))?;

        self.visiting.push(canonical.clone());
        let t_lex = std::time::Instant::now();
        let (tokens, lex_diags) = Lexer::new(&src).tokenize();
        self.lex_ns += t_lex.elapsed().as_nanos();
        let t_parse = std::time::Instant::now();
        let mut parser = Parser::new(tokens, lex_diags);
        let (mut prog, pdiags) = parser.parse_program();
        self.parse_ns += t_parse.elapsed().as_nanos();
        let includes = parser.includes;
        self.diags.extend(pdiags);

        let parent = canonical.parent().unwrap_or_else(|| Path::new("."));
        let mod_label = if is_std {
            if prog.module_path.is_empty() {
                "std".to_string()
            } else {
                prog.module_path.join("::")
            }
        } else {
            namespace.unwrap_or("root").to_string()
        };

        // Load explicit `include "..."` files in the same namespace
        for inc in includes {
            let inc_path = parent.join(inc);
            self.load_file(&inc_path, namespace, is_std)?;
        }

        // Load `mod foo;` submodules in their own isolated namespace `<foo>`
        let submodules = prog.submodules.clone();
        for sub in submodules {
            let cand1 = parent.join(format!("{}.fef9", sub));
            let cand2 = parent.join(&sub).join("mod.fef9");
            let cand3 = parent.join(format!("{}.f9", sub));
            let cand4 = parent.join(&sub).join("mod.f9");
            let sub_path = if cand1.exists() {
                cand1
            } else if cand2.exists() {
                cand2
            } else if cand3.exists() {
                cand3
            } else if cand4.exists() {
                cand4
            } else {
                self.diags.push(Diagnostic {
                    code: "E1005",
                    severity: "error",
                    stage: "modules",
                    message: format!(
                        "Module `{}` not found (tried `{}`, `{}`, `{}`, and `{}`)",
                        sub,
                        cand1.display(),
                        cand2.display(),
                        cand3.display(),
                        cand4.display()
                    ),
                    span: Span { start: 0, end: 0, line: 1, col: 1 },
                });
                continue;
            };
            let sub_ns = match namespace {
                Some(ns) => format!("{}__{}", ns, sub),
                None => sub,
            };
            self.load_file(&sub_path, Some(&sub_ns), false)?;
        }

        // Auto-resolve real pure-FEF9 stdlib modules and workspace/package dependencies
        let imports = prog.imports.clone();
        for imp in &imports {
            if let Some(rest) = imp.strip_prefix("std::") {
                if let Some(std_path) = resolve_std_module(rest) {
                    self.load_file(&std_path, None, true)?;
                } else {
                    let top = rest.split("::").next().unwrap_or("");
                    if let Some(std_path) = resolve_std_module(top) {
                        self.load_file(&std_path, None, true)?;
                    }
                }
            } else {
                let pkg_root = imp.split("::").next().unwrap_or("");
                if let Some(dep_path) = self.dep_entries.get(pkg_root).cloned() {
                    self.load_file(&dep_path, Some(pkg_root), false)?;
                }
            }
        }

        // Qualify submodule items with `<ns>__` for namespace isolation
        if let Some(ns) = namespace {
            qualify_module_program(&mut prog, ns);
        }

        // Track origins & visibility metadata for strict E0316 enforcement
        for s in &prog.structs {
            self.merged.item_origins.insert(s.name.clone(), (mod_label.clone(), s.is_pub || is_std));
            for f in &s.fields {
                self.merged.field_origins.insert(
                    (s.name.clone(), f.name.clone()),
                    (mod_label.clone(), f.is_pub || is_std),
                );
            }
        }
        for e in &prog.enums {
            self.merged.item_origins.insert(e.name.clone(), (mod_label.clone(), e.is_pub || is_std));
        }
        for c in &prog.consts {
            self.merged.item_origins.insert(c.name.clone(), (mod_label.clone(), c.is_pub || is_std));
        }
        for st in &prog.statics {
            self.merged.item_origins.insert(st.name.clone(), (mod_label.clone(), st.is_pub || is_std));
        }
        for f in &prog.functions {
            self.merged.item_origins.insert(f.name.clone(), (mod_label.clone(), f.is_pub || is_std));
            self.merged.fn_module.insert(f.name.clone(), mod_label.clone());
        }
        for imp in &prog.impls {
            for m in &imp.methods {
                self.merged.item_origins.insert(m.name.clone(), (mod_label.clone(), m.is_pub || is_std));
                self.merged.fn_module.insert(m.name.clone(), mod_label.clone());
            }
        }

        self.merged.source_files.push(canonical.display().to_string());
        if self.merged.module_path.is_empty() && !prog.module_path.is_empty() && !is_std {
            self.merged.module_path = prog.module_path;
        }
        self.merged.imports.extend(prog.imports);
        self.merged.consts.extend(prog.consts);
        self.merged.statics.extend(prog.statics);
        self.merged.structs.extend(prog.structs);
        self.merged.enums.extend(prog.enums);
        self.merged.traits.extend(prog.traits);
        self.merged.extern_fns.extend(prog.extern_fns);
        self.merged.impls.extend(prog.impls);
        self.merged.functions.extend(prog.functions);

        self.visiting.pop();
        self.loaded.insert(canonical);
        Ok(())
    }
}

fn qualify_module_program(prog: &mut Program, ns: &str) {
    let mut fn_map: HashMap<String, String> = HashMap::new();
    let mut type_map: HashMap<String, String> = HashMap::new();
    let mut const_map: HashMap<String, String> = HashMap::new();

    for s in &prog.structs {
        let q = format!("{}__{}", ns, s.name);
        type_map.insert(s.name.clone(), q);
    }
    for e in &prog.enums {
        let q = format!("{}__{}", ns, e.name);
        type_map.insert(e.name.clone(), q);
    }
    for c in &prog.consts {
        let q = format!("{}__{}", ns, c.name);
        const_map.insert(c.name.clone(), q);
    }
    for st in &prog.statics {
        let q = format!("{}__{}", ns, st.name);
        const_map.insert(st.name.clone(), q);
    }
    for f in &prog.functions {
        let q = format!("{}__{}", ns, f.name);
        fn_map.insert(f.name.clone(), q);
    }
    for imp in &prog.impls {
        for m in &imp.methods {
            if let Some(qt) = type_map.get(&imp.target) {
                if let Some(rest) = m.name.strip_prefix(&format!("{}__", imp.target)) {
                    fn_map.insert(m.name.clone(), format!("{}__{}", qt, rest));
                }
            }
        }
    }

    for s in &mut prog.structs {
        if let Some(q) = type_map.get(&s.name) { s.name = q.clone(); }
        for f in &mut s.fields {
            rewrite_type(&mut f.ty, &type_map);
        }
    }
    for e in &mut prog.enums {
        if let Some(q) = type_map.get(&e.name) { e.name = q.clone(); }
        for v in &mut e.variants {
            match &mut v.payload {
                VariantPayload::Tuple(ts) => {
                    for t in ts { rewrite_type(t, &type_map); }
                }
                VariantPayload::Struct(fs) => {
                    for f in fs { rewrite_type(&mut f.ty, &type_map); }
                }
                VariantPayload::Unit => {}
            }
        }
    }
    for c in &mut prog.consts {
        if let Some(q) = const_map.get(&c.name) { c.name = q.clone(); }
        rewrite_type(&mut c.ty, &type_map);
        rewrite_expr(&mut c.value, &fn_map, &type_map, &const_map);
    }
    for st in &mut prog.statics {
        if let Some(q) = const_map.get(&st.name) { st.name = q.clone(); }
        rewrite_type(&mut st.ty, &type_map);
        if let Some(ref mut v) = st.value {
            rewrite_expr(v, &fn_map, &type_map, &const_map);
        }
    }
    for f in &mut prog.functions {
        if let Some(q) = fn_map.get(&f.name) { f.name = q.clone(); }
        for (_, pt) in &mut f.params { rewrite_type(pt, &type_map); }
        rewrite_type(&mut f.ret_type, &type_map);
        rewrite_stmts(&mut f.stmts, &fn_map, &type_map, &const_map);
    }
    for imp in &mut prog.impls {
        if let Some(qt) = type_map.get(&imp.target) { imp.target = qt.clone(); }
        for m in &mut imp.methods {
            if let Some(q) = fn_map.get(&m.name) { m.name = q.clone(); }
            for (_, pt) in &mut m.params { rewrite_type(pt, &type_map); }
            rewrite_type(&mut m.ret_type, &type_map);
            rewrite_stmts(&mut m.stmts, &fn_map, &type_map, &const_map);
        }
    }
}

fn rewrite_type(ty: &mut TypeExpr, type_map: &HashMap<String, String>) {
    match ty {
        TypeExpr::Named(n) => {
            if let Some(q) = type_map.get(n) { *n = q.clone(); }
        }
        TypeExpr::Ptr(inner) => rewrite_type(inner, type_map),
        TypeExpr::Slice { elem, .. } => rewrite_type(elem, type_map),
        TypeExpr::Array { elem, .. } | TypeExpr::Matrix { elem, .. } => rewrite_type(elem, type_map),
        TypeExpr::Generic { args, .. } => {
            for a in args { rewrite_type(a, type_map); }
        }
        TypeExpr::FnPtr { params, ret } => {
            for p in params { rewrite_type(p, type_map); }
            rewrite_type(ret, type_map);
        }
        _ => {}
    }
}

fn rewrite_stmts(
    stmts: &mut [Stmt],
    fn_map: &HashMap<String, String>,
    type_map: &HashMap<String, String>,
    const_map: &HashMap<String, String>,
) {
    for s in stmts {
        match s {
            Stmt::Let { ty, value, .. } => {
                if let Some(t) = ty { rewrite_type(t, type_map); }
                rewrite_expr(value, fn_map, type_map, const_map);
            }
            Stmt::Assign { target, value, .. } => {
                rewrite_expr(target, fn_map, type_map, const_map);
                rewrite_expr(value, fn_map, type_map, const_map);
            }
            Stmt::Expr(e) | Stmt::Return(Some(e)) => rewrite_expr(e, fn_map, type_map, const_map),
            Stmt::If { cond, then_body, else_body } => {
                rewrite_expr(cond, fn_map, type_map, const_map);
                rewrite_stmts(then_body, fn_map, type_map, const_map);
                rewrite_stmts(else_body, fn_map, type_map, const_map);
            }
            Stmt::While { cond, body } => {
                rewrite_expr(cond, fn_map, type_map, const_map);
                rewrite_stmts(body, fn_map, type_map, const_map);
            }
            Stmt::For { start, end, body, .. } => {
                rewrite_expr(start, fn_map, type_map, const_map);
                rewrite_expr(end, fn_map, type_map, const_map);
                rewrite_stmts(body, fn_map, type_map, const_map);
            }
            Stmt::Loop { body } | Stmt::Unsafe(body) => rewrite_stmts(body, fn_map, type_map, const_map),
            Stmt::Arena { size_bytes, body, .. } => {
                rewrite_expr(size_bytes, fn_map, type_map, const_map);
                rewrite_stmts(body, fn_map, type_map, const_map);
            }
            Stmt::Match { expr, arms } => {
                rewrite_expr(expr, fn_map, type_map, const_map);
                rewrite_arms(arms, fn_map, type_map, const_map);
            }
            Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
        }
    }
}

fn rewrite_arms(
    arms: &mut [MatchArm],
    fn_map: &HashMap<String, String>,
    type_map: &HashMap<String, String>,
    const_map: &HashMap<String, String>,
) {
    for a in arms {
        match &mut a.pat {
            Pattern::Literal(e) => rewrite_expr(e, fn_map, type_map, const_map),
            Pattern::Variant { enum_name: Some(en), .. } => {
                if let Some(q) = type_map.get(en) { *en = q.clone(); }
            }
            _ => {}
        }
        if let Some(ref mut g) = a.guard {
            rewrite_expr(g, fn_map, type_map, const_map);
        }
        rewrite_stmts(&mut a.body, fn_map, type_map, const_map);
    }
}

fn rewrite_expr(
    expr: &mut Expr,
    fn_map: &HashMap<String, String>,
    type_map: &HashMap<String, String>,
    const_map: &HashMap<String, String>,
) {
    match expr {
        Expr::Ident(n) => {
            if let Some(q) = const_map.get(n) {
                *n = q.clone();
            }
        }
        Expr::Path { base, .. } => {
            if let Some(q) = type_map.get(base) {
                *base = q.clone();
            }
        }
        Expr::Call { callee, type_args, args } => {
            if let Some(q) = fn_map.get(callee) {
                *callee = q.clone();
            }
            for t in type_args { rewrite_type(t, type_map); }
            for (_, a) in args { rewrite_expr(a, fn_map, type_map, const_map); }
        }
        Expr::MethodCall { receiver, args, .. } => {
            rewrite_expr(receiver, fn_map, type_map, const_map);
            for (_, a) in args { rewrite_expr(a, fn_map, type_map, const_map); }
        }
        Expr::StructLit { name, type_args, fields } => {
            if let Some(q) = type_map.get(name) { *name = q.clone(); }
            for t in type_args { rewrite_type(t, type_map); }
            for (_, v) in fields { rewrite_expr(v, fn_map, type_map, const_map); }
        }
        Expr::EnumLit { enum_name, type_args, tuple_args, struct_fields, .. } => {
            if let Some(en) = enum_name {
                if let Some(q) = type_map.get(en) { *en = q.clone(); }
            }
            for t in type_args { rewrite_type(t, type_map); }
            for a in tuple_args { rewrite_expr(a, fn_map, type_map, const_map); }
            for (_, v) in struct_fields { rewrite_expr(v, fn_map, type_map, const_map); }
        }
        Expr::Binary { lhs, rhs, .. } => {
            rewrite_expr(lhs, fn_map, type_map, const_map);
            rewrite_expr(rhs, fn_map, type_map, const_map);
        }
        Expr::Unary { operand, .. } | Expr::Try(operand) | Expr::Await(operand) => {
            rewrite_expr(operand, fn_map, type_map, const_map);
        }
        Expr::Cast { expr: inner, ty } => {
            rewrite_expr(inner, fn_map, type_map, const_map);
            rewrite_type(ty, type_map);
        }
        Expr::SizeOf(ty) => rewrite_type(ty, type_map),
        Expr::Field { base, .. } => rewrite_expr(base, fn_map, type_map, const_map),
        Expr::Index { base, index } => {
            rewrite_expr(base, fn_map, type_map, const_map);
            rewrite_expr(index, fn_map, type_map, const_map);
        }
        Expr::Slice { base, start, end } => {
            rewrite_expr(base, fn_map, type_map, const_map);
            if let Some(s) = start { rewrite_expr(s, fn_map, type_map, const_map); }
            if let Some(e) = end { rewrite_expr(e, fn_map, type_map, const_map); }
        }
        Expr::MultiIndex { base, row, col } => {
            rewrite_expr(base, fn_map, type_map, const_map);
            rewrite_expr(row, fn_map, type_map, const_map);
            rewrite_expr(col, fn_map, type_map, const_map);
        }
        Expr::ArrayLit(items) => {
            for i in items { rewrite_expr(i, fn_map, type_map, const_map); }
        }
        Expr::ArrayRepeat { value, .. } => rewrite_expr(value, fn_map, type_map, const_map),
        Expr::Match { expr: inner, arms } => {
            rewrite_expr(inner, fn_map, type_map, const_map);
            rewrite_arms(arms, fn_map, type_map, const_map);
        }
        Expr::Closure { params, ret_type, body } => {
            for (_, t) in params {
                if let Some(ty) = t { rewrite_type(ty, type_map); }
            }
            if let Some(rt) = ret_type { rewrite_type(rt, type_map); }
            rewrite_stmts(body, fn_map, type_map, const_map);
        }
        _ => {}
    }
}

/// Separate/incremental compilation: emits one `.ll` / `.o` per defining module,
/// caches unchanged `.o` artifacts by SHA-256 of source + interface + flags,
/// and links all cached + recompiled objects into `output_bin`.
#[allow(clippy::too_many_arguments)]
pub fn build_incremental(
    program: &Program,
    entry_path: &Path,
    output_bin: &Path,
    target: &str,
    mode: CompileMode,
    release: bool,
    debug_info: bool,
    check_ub: bool,
    extra_libs: &[String],
    gui: bool,
) -> Result<IncrementalBuildReport, String> {
    let concrete = monomorphize_program(program)
        .map_err(|es| es.iter().map(|e| format!("{}: {}", e.code, e.message)).collect::<Vec<_>>().join("\n"))?;

    let profile = if release { "release" } else { "debug" };
    let base_dir = entry_path.parent().unwrap_or_else(|| Path::new("."));
    let cache_dir = base_dir.join("target").join("fef9_cache").join(format!("{}-{}-ub{}", target, profile, check_ub as u8));
    fs::create_dir_all(&cache_dir)
        .map_err(|e| format!("Failed to create cache dir `{}`: {}", cache_dir.display(), e))?;

    // Group concrete functions by owning module
    let mut mod_names_set: HashSet<String> = HashSet::new();
    for f in &concrete.functions {
        let m = concrete.fn_module.get(&f.name).cloned().unwrap_or_else(|| "root".into());
        mod_names_set.insert(m);
    }
    let mut mod_names: Vec<String> = mod_names_set.into_iter().collect();
    mod_names.sort();

    let mut compiled_modules = Vec::new();
    let mut cached_modules = Vec::new();
    let mut objs = Vec::new();

    for mname in &mod_names {
        let ir = LlvmEmitter::new(target, mode)
            .with_debug(debug_info)
            .with_ub_checks(check_ub)
            .with_module_unit(mname)
            .emit_program_checked(&concrete)
            .map_err(|es| es.join("\n"))?;

        let key_input = format!("target={}|mode={:?}|rel={}|ub={}|ir={}", target, mode, release, check_ub, ir);
        let cache_key = sha256_hex(key_input.as_bytes());
        let short_key = &cache_key[..16];
        let safe_mod = mname.replace("::", "_");
        let obj_path = cache_dir.join(format!("{}_{}.o", safe_mod, short_key));
        let iface_path = cache_dir.join(format!("{}.fef9i", safe_mod));
        let ir_path = cache_dir.join(format!("{}_{}.ll", safe_mod, short_key));

        if obj_path.exists() {
            cached_modules.push(mname.clone());
        } else {
            fs::write(&ir_path, &ir).map_err(|e| format!("write ir: {}", e))?;
            compile_ir_to_obj(&ir_path, &obj_path, target, mode, release, debug_info)?;
            let exported: Vec<String> = concrete
                .functions
                .iter()
                .filter(|f| concrete.fn_module.get(&f.name).map(String::as_str).unwrap_or("root") == mname && f.is_pub)
                .map(|f| f.name.clone())
                .collect();
            let iface = ModuleInterface {
                module_name: mname.clone(),
                source_sha256: cache_key.clone(),
                cache_key: cache_key.clone(),
                exported_fns: exported,
                obj_path: obj_path.display().to_string(),
            };
            let _ = fs::write(&iface_path, serde_json::to_string_pretty(&iface).unwrap_or_default());
            compiled_modules.push(mname.clone());
        }
        objs.push(obj_path);
    }

    link_objects(&objs, output_bin, target, mode, extra_libs, gui)?;
    Ok(IncrementalBuildReport {
        compiled_modules,
        cached_modules,
        output_bin: output_bin.to_path_buf(),
    })
}
