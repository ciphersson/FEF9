use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use serde::Serialize;
use crate::codegen::CompileMode;
use crate::{Expr, Program, Stmt};

const IMPURE_EFFECTS: &[&str] = &[
    "io", "net", "fs", "hw_io", "mut_global", "ffi", "ui", "spawn", "concurrent",
    "env", "proc", "rand", "time",
];

const BARE_FORBIDDEN_EFFECTS: &[&str] = &[
    "concurrent", "io", "env", "proc", "rand", "net", "fs", "ui", "spawn",
];

const ALLOC_BUILTINS: &[&str] = &[
    "alloc_bytes", "alloc_uninit", "realloc_bytes", "free_bytes",
];

const IO_BUILTINS: &[&str] = &[
    "print_str", "println_str", "print_str_slice", "println_str_slice",
    "print_i64", "print_u64", "print_f64", "print_f64_fixed",
    "io_write_stdout", "io_write_stderr", "io_read_stdin",
];

const FS_BUILTINS: &[&str] = &[
    "fs_open", "fs_close", "fs_read", "fs_write", "fs_seek", "fs_flush",
    "fs_exists", "fs_is_dir", "fs_remove_file", "fs_mkdir", "fs_list_dir",
    "file_read_all", "file_write_all",
];

const TIME_BUILTINS: &[&str] = &[
    "time_monotonic_ns", "time_unix_secs", "time_sleep_ms",
];

const OS_BUILTIN_EFFECTS: &[(&str, &str)] = &[
    ("env_get", "env"),
    ("env_set", "env"),
    ("env_current_dir", "env"),
    ("env_temp_dir", "env"),
    ("env_args_raw", "env"),
    ("proc_run_capture", "proc"),
    ("proc_exit", "proc"),
    ("os_rand_bytes", "rand"),
    ("os_rand_u64", "rand"),
    ("net_tcp_listen", "net"),
    ("net_tcp_local_port", "net"),
    ("net_tcp_accept", "net"),
    ("net_tcp_connect", "net"),
    ("net_tcp_read", "net"),
    ("net_tcp_write", "net"),
    ("net_tcp_close", "net"),
    ("net_udp_bind", "net"),
    ("net_udp_send_to", "net"),
    ("net_udp_recv_from", "net"),
    ("net_udp_close", "net"),
    ("net_dns_resolve_v4", "net"),
    ("tls_https_get", "net"),
];

const CONCURRENT_PRIMITIVES: &[&str] = &[
    "thread_spawn", "thread_join", "thread_sleep_ms", "thread_yield",
    "thread__spawn", "thread__sleep_ms", "thread__yield_now",
    "mutex_new", "rwlock_new",
];

#[derive(Debug, Clone, Serialize)]
pub struct EffectError {
    pub code: &'static str,
    pub severity: &'static str,
    pub stage: &'static str,
    pub symbol: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct FnEffectInfo {
    pub name: String,
    pub is_pure: bool,
    pub declared: HashSet<String>,
    pub callees: Vec<String>,
    pub imports: Vec<String>,
}

pub fn load_fef9_toml_ceiling(start_path: &Path) -> Option<(Option<CompileMode>, Vec<String>)> {
    let mut dir = if start_path.is_file() {
        start_path.parent()?.to_path_buf()
    } else {
        start_path.to_path_buf()
    };
    for _ in 0..4 {
        let toml_path = dir.join("fef9.toml");
        if toml_path.exists() {
            let content = fs::read_to_string(&toml_path).ok()?;
            let mut mode = None;
            let mut ceiling = Vec::new();
            for line in content.lines() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("mode") {
                    if let Some(val) = rest.trim().strip_prefix('=') {
                        let clean = val.trim().trim_matches('"');
                        mode = match clean {
                            "bare" => Some(CompileMode::Bare),
                            "managed" => Some(CompileMode::Managed),
                            _ => None,
                        };
                    }
                } else if let Some(rest) = t.strip_prefix("effect_ceiling") {
                    if let Some(val) = rest.trim().strip_prefix('=') {
                        let arr = val.trim().trim_start_matches('[').trim_end_matches(']');
                        for item in arr.split(',') {
                            let s = item.trim().trim_matches('"');
                            if !s.is_empty() {
                                ceiling.push(s.to_string());
                            }
                        }
                    }
                }
            }
            return Some((mode, ceiling));
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

pub struct EffectChecker {
    mode: CompileMode,
    ceiling: HashSet<String>,
    dep_ceilings: HashMap<String, HashSet<String>>,
    errors: Vec<EffectError>,
}

impl EffectChecker {
    pub fn new(mode: CompileMode, ceiling: &[&str]) -> Self {
        Self {
            mode,
            ceiling: ceiling.iter().map(|s| s.to_string()).collect(),
            dep_ceilings: HashMap::new(),
            errors: Vec::new(),
        }
    }

    pub fn with_dep_ceilings(mut self, ceilings: HashMap<String, Vec<String>>) -> Self {
        for (dep, effs) in ceilings {
            let set: HashSet<String> = effs.into_iter().collect();
            self.dep_ceilings.insert(dep, set);
        }
        self
    }

    pub fn check_program(mut self, program: &Program) -> Vec<EffectError> {
        if self.mode == CompileMode::Bare {
            for imp in &program.imports {
                if imp.starts_with("std::") || imp == "std" {
                    self.err(
                        "<module>",
                        "E0501",
                        format!("Import `{}` is forbidden in --mode=bare", imp),
                    );
                }
            }
            for f in program.all_functions() {
                for eff in &f.effects {
                    if BARE_FORBIDDEN_EFFECTS.contains(&eff.as_str()) {
                        self.err(
                            &f.name,
                            "E0501",
                            format!("Effect `{}` in `{}` is forbidden in --mode=bare", eff, f.name),
                        );
                    }
                }
            }
        }
        let mut_statics: HashSet<&str> = program
            .statics
            .iter()
            .filter(|s| s.is_mut)
            .map(|s| s.name.as_str())
            .collect();

        let all_fns = program.all_functions();
        let all_fn_names: HashSet<&str> = all_fns
            .iter()
            .map(|f| f.name.as_str())
            .collect();
        let extern_fn_names: HashSet<&str> = program
            .extern_fns
            .iter()
            .map(|ef| ef.name.as_str())
            .collect();
        let pure_fns: HashSet<&str> = all_fns
            .iter()
            .filter(|f| f.is_pure)
            .map(|f| f.name.as_str())
            .collect();

        let mut funcs = Vec::new();
        for f in &all_fns {
            let mut callees = Vec::new();
            let mut writes_mut_static = false;
            let mut has_arena_stmt = false;
            collect_stmts(&f.stmts, &mut callees, &mut_statics, &mut writes_mut_static, &mut has_arena_stmt);

            let declares_no_alloc = f.effects.iter().any(|e| e == "no_alloc");
            let declares_no_io = f.effects.iter().any(|e| e == "no_io");
            if declares_no_alloc && has_arena_stmt {
                self.err(
                    &f.name,
                    "E0503",
                    format!("Function `{}` declares `no_alloc` but performs heap allocation via `arena`", f.name),
                );
            }

            if f.is_pure {
                for eff in &f.effects {
                    if IMPURE_EFFECTS.contains(&eff.as_str()) {
                        self.err(
                            &f.name,
                            "E0504",
                            format!("`pure fn {}` cannot declare impure effect `{}`", f.name, eff),
                        );
                    }
                }
                if writes_mut_static {
                    self.err(
                        &f.name,
                        "E0504",
                        format!("`pure fn {}` cannot mutate a `static mut` global", f.name),
                    );
                }
                for callee in &callees {
                    if IO_BUILTINS.contains(&callee.as_str())
                        || FS_BUILTINS.contains(&callee.as_str())
                        || TIME_BUILTINS.contains(&callee.as_str())
                        || CONCURRENT_PRIMITIVES.contains(&callee.as_str())
                        || OS_BUILTIN_EFFECTS.iter().any(|(b, _)| *b == callee.as_str())
                    {
                        self.err(
                            &f.name,
                            "E0504",
                            format!("`pure fn {}` cannot call impure builtin `{}`", f.name, callee),
                        );
                    } else if all_fn_names.contains(callee.as_str()) && !pure_fns.contains(callee.as_str()) {
                        self.err(
                            &f.name,
                            "E0504",
                            format!("`pure fn {}` cannot call non-pure function `{}`", f.name, callee),
                        );
                    }
                }
            }

            for callee in &callees {
                if declares_no_alloc && ALLOC_BUILTINS.contains(&callee.as_str()) {
                    self.err(
                        &f.name,
                        "E0503",
                        format!("Function `{}` declares `no_alloc` but performs heap allocation via `{}`", f.name, callee),
                    );
                }
                if declares_no_io && IO_BUILTINS.contains(&callee.as_str()) {
                    self.err(
                        &f.name,
                        "E0503",
                        format!("Function `{}` declares `no_io` but calls I/O builtin `{}`", f.name, callee),
                    );
                }
                if CONCURRENT_PRIMITIVES.contains(&callee.as_str())
                    && !f.effects.iter().any(|e| e == "concurrent")
                    && f.name != "spawn"
                    && f.name != "sleep_ms"
                    && f.name != "yield_now"
                    && !f.name.starts_with("thread__")
                    && !f.name.starts_with("Mutex__")
                    && !f.name.starts_with("Channel__")
                    && !f.name.starts_with("JoinHandle__")
                {
                    self.err(
                        &f.name,
                        "E0505",
                        format!(
                            "Function `{}` calls concurrency primitive `{}` without declaring `effects [concurrent]`",
                            f.name, callee
                        ),
                    );
                }
                for &(bname, req_eff) in OS_BUILTIN_EFFECTS {
                    if callee == bname && !f.effects.iter().any(|e| e == req_eff) {
                        self.err(
                            &f.name,
                            "E0503",
                            format!(
                                "Function `{}` calls `{}` without declaring `effects [{}]`",
                                f.name, callee, req_eff
                            ),
                        );
                    }
                }
            }

            // Per-dependency supply-chain effect sandboxing (E1002)
            let owner = program
                .fn_module
                .get(&f.name)
                .map(String::as_str)
                .or_else(|| f.name.split("__").next());
            if let Some(owner_name) = owner {
                if let Some(allowed_raw) = self.dep_ceilings.get(owner_name) {
                    let allowed_pos: HashSet<&str> = allowed_raw
                        .iter()
                        .map(String::as_str)
                        .filter(|e| *e == "no_alloc" || !e.starts_with("no_"))
                        .collect();
                    let denied: HashSet<&str> = allowed_raw
                        .iter()
                        .filter_map(|e| e.strip_prefix("no_"))
                        .filter(|e| *e != "alloc")
                        .collect();
                    let allowed_list = {
                        let mut v: Vec<&str> = allowed_raw.iter().map(String::as_str).collect();
                        v.sort();
                        v.join(", ")
                    };
                    let mut check_eff = |eff: &str, kind: &str| {
                        if eff == "no_alloc" {
                            return;
                        }
                        if denied.contains(eff) || !allowed_pos.contains(eff) {
                            self.errors.push(EffectError {
                                code: "E1002",
                                severity: "error",
                                stage: "sandbox",
                                symbol: f.name.clone(),
                                message: format!(
                                    "Dependency `{}` function `{}` {} forbidden effect `{}` outside sandbox max_effects [{}]",
                                    owner_name, f.name, kind, eff, allowed_list
                                ),
                            });
                        }
                    };
                    for eff in &f.effects {
                        check_eff(eff, "declares");
                    }
                    if writes_mut_static {
                        check_eff("mut_global", "uses");
                    }
                    for callee in &callees {
                        if callee == "print_i64"
                            || callee == "print_u64"
                            || callee == "print_f64"
                            || callee == "print_str"
                            || callee == "println_str"
                            || callee == "println_str_slice"
                            || callee.starts_with("fs_")
                            || callee.starts_with("file_")
                            || callee.starts_with("io_")
                        {
                            check_eff("io", "uses");
                        } else if callee.starts_with("alloc_") || callee == "free_bytes" {
                            check_eff("alloc", "uses");
                        } else if CONCURRENT_PRIMITIVES.contains(&callee.as_str()) {
                            check_eff("concurrent", "uses");
                        } else if extern_fn_names.contains(callee.as_str()) {
                            check_eff("ffi", "uses");
                        }
                        for &(bname, req_eff) in OS_BUILTIN_EFFECTS {
                            if callee == bname {
                                check_eff(req_eff, "uses");
                            }
                        }
                    }
                }
            }
            funcs.push(FnEffectInfo {
                name: f.name.clone(),
                is_pure: f.is_pure,
                declared: f.effects.iter().cloned().collect(),
                callees,
                imports: Vec::new(),
            });
        }

        let mut inner_errs = self.check_all_inner(&funcs);
        self.errors.append(&mut inner_errs);
        self.errors
    }

    pub fn check_all(mut self, funcs: &[FnEffectInfo]) -> Vec<EffectError> {
        let mut errs = self.check_all_inner(funcs);
        self.errors.append(&mut errs);
        self.errors
    }

    fn check_all_inner(&self, funcs: &[FnEffectInfo]) -> Vec<EffectError> {
        let mut out = Vec::new();
        let mut by_name: HashMap<&str, &FnEffectInfo> = HashMap::new();
        for f in funcs {
            by_name.insert(f.name.as_str(), f);
        }
        for f in funcs {
            if self.mode == CompileMode::Bare {
                for imp in &f.imports {
                    if imp.starts_with("std::") {
                        out.push(EffectError {
                            code: "E0501",
                            severity: "error",
                            stage: "effects",
                            symbol: f.name.clone(),
                            message: format!("`{}` imports `{}` forbidden in --mode=bare", f.name, imp),
                        });
                    }
                }
            }
            for eff in &f.declared {
                if !self.ceiling.is_empty() && !self.ceiling.contains(eff) {
                    out.push(EffectError {
                        code: "E0502",
                        severity: "error",
                        stage: "effects",
                        symbol: f.name.clone(),
                        message: format!("`{}` effect `{}` exceeds ceiling", f.name, eff),
                    });
                }
            }
            // Enforce callee effect propagation unconditionally (no empty-effects loophole!)
            for callee_name in &f.callees {
                if let Some(c) = by_name.get(callee_name.as_str()) {
                    for req in &c.declared {
                        if req != "no_alloc" && !f.declared.contains(req) {
                            out.push(EffectError {
                                code: "E0503",
                                severity: "error",
                                stage: "effects",
                                symbol: f.name.clone(),
                                message: format!("`{}` calls `{}` requiring `{}`", f.name, c.name, req),
                            });
                        }
                    }
                }
            }
        }
        out
    }

    fn err(&mut self, symbol: &str, code: &'static str, message: String) {
        self.errors.push(EffectError {
            code,
            severity: "error",
            stage: "effects",
            symbol: symbol.into(),
            message,
        });
    }
}

fn target_root(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Ident(n) => Some(n.as_str()),
        Expr::Field { base, .. } | Expr::Index { base, .. } | Expr::MultiIndex { base, .. } => target_root(base),
        _ => None,
    }
}

fn collect_stmts(stmts: &[Stmt], out: &mut Vec<String>, mut_statics: &HashSet<&str>, writes_mut: &mut bool, has_arena: &mut bool) {
    for s in stmts {
        match s {
            Stmt::Let { value, .. } => collect_expr(value, out),
            Stmt::Assign { target, value, .. } => {
                if let Some(root) = target_root(target) {
                    if mut_statics.contains(root) {
                        *writes_mut = true;
                    }
                }
                collect_expr(target, out);
                collect_expr(value, out);
            }
            Stmt::Expr(e) => collect_expr(e, out),
            Stmt::If { cond, then_body, else_body } => {
                collect_expr(cond, out);
                collect_stmts(then_body, out, mut_statics, writes_mut, has_arena);
                collect_stmts(else_body, out, mut_statics, writes_mut, has_arena);
            }
            Stmt::While { cond, body } => {
                collect_expr(cond, out);
                collect_stmts(body, out, mut_statics, writes_mut, has_arena);
            }
            Stmt::Loop { body } | Stmt::Unsafe(body) => {
                collect_stmts(body, out, mut_statics, writes_mut, has_arena);
            }
            Stmt::Arena { size_bytes, body, .. } => {
                *has_arena = true;
                collect_expr(size_bytes, out);
                collect_stmts(body, out, mut_statics, writes_mut, has_arena);
            }
            Stmt::For { start, end, body, .. } => {
                collect_expr(start, out);
                collect_expr(end, out);
                collect_stmts(body, out, mut_statics, writes_mut, has_arena);
            }
            Stmt::Match { expr, arms } => {
                collect_expr(expr, out);
                for a in arms {
                    if let crate::Pattern::Literal(ref p) = a.pat { collect_expr(p, out); }
                    if let Some(ref g) = a.guard { collect_expr(g, out); }
                    collect_stmts(&a.body, out, mut_statics, writes_mut, has_arena);
                }
            }
            Stmt::Return(Some(e)) => collect_expr(e, out),
            Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
        }
    }
}

fn collect_expr(expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::Call { callee, args, .. } => {
            out.push(callee.clone());
            for (_, a) in args { collect_expr(a, out); }
        }
        Expr::MethodCall { receiver, args, .. } => {
            collect_expr(receiver, out);
            for (_, a) in args { collect_expr(a, out); }
        }
        Expr::Binary { lhs, rhs, .. } => {
            collect_expr(lhs, out);
            collect_expr(rhs, out);
        }
        Expr::Unary { operand, .. } => collect_expr(operand, out),
        Expr::Cast { expr, .. } | Expr::Try(expr) | Expr::Await(expr) => collect_expr(expr, out),
        Expr::Field { base, .. } => collect_expr(base, out),
        Expr::Index { base, index } => {
            collect_expr(base, out);
            collect_expr(index, out);
        }
        Expr::Slice { base, start, end } => {
            collect_expr(base, out);
            if let Some(s) = start { collect_expr(s, out); }
            if let Some(e) = end { collect_expr(e, out); }
        }
        Expr::MultiIndex { base, row, col } => {
            collect_expr(base, out);
            collect_expr(row, out);
            collect_expr(col, out);
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields { collect_expr(v, out); }
        }
        Expr::EnumLit { tuple_args, struct_fields, .. } => {
            for a in tuple_args { collect_expr(a, out); }
            for (_, v) in struct_fields { collect_expr(v, out); }
        }
        Expr::Match { expr, arms } => {
            collect_expr(expr, out);
            for a in arms {
                if let crate::Pattern::Literal(ref p) = a.pat { collect_expr(p, out); }
                if let Some(ref g) = a.guard { collect_expr(g, out); }
                let dummy: HashSet<&str> = HashSet::new();
                let mut w = false;
                let mut ha = false;
                collect_stmts(&a.body, out, &dummy, &mut w, &mut ha);
            }
        }
        Expr::Closure { body, .. } => {
            let dummy: HashSet<&str> = HashSet::new();
            let mut w = false;
            let mut ha = false;
            collect_stmts(body, out, &dummy, &mut w, &mut ha);
        }
        Expr::ArrayLit(items) => {
            for it in items { collect_expr(it, out); }
        }
        Expr::ArrayRepeat { value, .. } => collect_expr(value, out),
        _ => {}
    }
}
