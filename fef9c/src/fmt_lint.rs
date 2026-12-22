use std::fmt::Write;
use serde::Serialize;
use crate::{Expr, Program, Stmt};

const IMPURE_EFFECTS: &[&str] = &["io", "net", "fs", "hw_io", "mut_global", "ffi", "ui", "spawn"];

#[derive(Debug, Clone)]
pub struct FmtProgram { pub module_path: Vec<String>, pub functions: Vec<FmtFn> }

#[derive(Debug, Clone)]
pub struct FmtFn {
    pub is_pub: bool, pub is_pure: bool, pub is_async: bool,
    pub name: String, pub params: Vec<(String, String)>,
    pub ret_type: Option<String>, pub effects: Vec<String>, pub stmts: Vec<FmtStmt>,
}

#[derive(Debug, Clone)]
pub enum FmtStmt { Let { name: String, value: FmtExpr }, Return(Option<FmtExpr>) }

#[derive(Debug, Clone)]
pub enum FmtExpr { Ident(String), Binary { op: &'static str, lhs: Box<FmtExpr>, rhs: Box<FmtExpr> } }

pub struct Formatter;
impl Formatter {
    pub fn format_program(p: &FmtProgram) -> String {
        let mut out = String::new();
        if !p.module_path.is_empty() { writeln!(out, "module {}\n", p.module_path.join("::")).unwrap(); }
        for f in &p.functions {
            let mut h = String::new();
            if f.is_pub { h.push_str("pub "); }
            if f.is_pure { h.push_str("pure "); }
            if f.is_async { h.push_str("async "); }
            let params = f.params.iter().map(|(n, t)| format!("{}: {}", n, t)).collect::<Vec<_>>().join(", ");
            write!(h, "fn {}({})", f.name, params).unwrap();
            if let Some(r) = &f.ret_type { write!(h, " -> {}", r).unwrap(); }
            writeln!(out, "{}", h).unwrap();
            if !f.effects.is_empty() { writeln!(out, "    effects [{}]", f.effects.join(", ")).unwrap(); }
            writeln!(out, "{{").unwrap();
            for s in &f.stmts { writeln!(out, "    {}", Self::fmt_stmt(s)).unwrap(); }
            writeln!(out, "}}").unwrap();
        }
        out
    }

    pub fn format_ast(p: &Program) -> String {
        let mut out = String::new();
        if !p.module_path.is_empty() {
            writeln!(out, "module {}\n", p.module_path.join("::")).unwrap();
        }
        for imp in &p.imports {
            writeln!(out, "use {}", imp).unwrap();
        }
        if !p.imports.is_empty() { writeln!(out).unwrap(); }
        for c in &p.consts {
            writeln!(
                out,
                "{}const {}: {} = {}",
                if c.is_pub { "pub " } else { "" },
                c.name,
                c.ty.to_fef9(),
                Self::fmt_ast_expr(&c.value)
            ).unwrap();
        }
        for st in &p.statics {
            let init = st.value.as_ref().map(|v| format!(" = {}", Self::fmt_ast_expr(v))).unwrap_or_default();
            writeln!(
                out,
                "{}static {}{}: {}{}",
                if st.is_pub { "pub " } else { "" },
                if st.is_mut { "mut " } else { "" },
                st.name,
                st.ty.to_fef9(),
                init
            ).unwrap();
        }
        if !p.consts.is_empty() || !p.statics.is_empty() { writeln!(out).unwrap(); }
        for s in &p.structs {
            if s.is_packed { writeln!(out, "@packed").unwrap(); }
            if s.is_repr_c { writeln!(out, "@repr(C)").unwrap(); }
            if s.is_json { writeln!(out, "@json").unwrap(); }
            writeln!(out, "{}struct {} {{", if s.is_pub { "pub " } else { "" }, s.name).unwrap();
            for (i, f) in s.fields.iter().enumerate() {
                let comma = if i + 1 < s.fields.len() { "," } else { "" };
                writeln!(out, "    {}{}: {}{}", if f.is_pub { "pub " } else { "" }, f.name, f.ty.to_fef9(), comma).unwrap();
            }
            writeln!(out, "}}\n").unwrap();
        }
        for ef in &p.extern_fns {
            let mut ps: Vec<String> = ef.params.iter().map(|(n, t)| format!("{}: {}", n, t.to_fef9())).collect();
            if ef.is_variadic { ps.push("...".into()); }
            let ret = if ef.ret_type == crate::TypeExpr::Void { String::new() } else { format!(" -> {}", ef.ret_type.to_fef9()) };
            writeln!(out, "extern \"C\" fn {}({}){}", ef.name, ps.join(", "), ret).unwrap();
        }
        if !p.extern_fns.is_empty() { writeln!(out).unwrap(); }
        for f in &p.functions {
            Self::fmt_ast_fn(&mut out, f, 0, &f.name);
        }
        for imp in &p.impls {
            writeln!(out, "impl {} {{", imp.target).unwrap();
            for m in &imp.methods {
                let short = m.name.split("__").last().unwrap_or(&m.name);
                Self::fmt_ast_fn(&mut out, m, 1, short);
            }
            writeln!(out, "}}\n").unwrap();
        }
        out
    }

    fn fmt_ast_fn(out: &mut String, f: &crate::FnDecl, indent: usize, name: &str) {
        let pad = "    ".repeat(indent);
        if f.is_test { writeln!(out, "{}@test", pad).unwrap(); }
        if f.is_no_mangle { writeln!(out, "{}@no_mangle", pad).unwrap(); }
        let mut h = String::new();
        if f.is_pub { h.push_str("pub "); }
        if f.is_pure { h.push_str("pure "); }
        if f.is_async { h.push_str("async "); }
        let ps = f.params.iter().map(|(n, t)| {
            if n == "self" { "&mut self".into() } else { format!("{}: {}", n, t.to_fef9()) }
        }).collect::<Vec<_>>().join(", ");
        write!(h, "fn {}({})", name, ps).unwrap();
        if f.ret_type != crate::TypeExpr::Void {
            write!(h, " -> {}", f.ret_type.to_fef9()).unwrap();
        }
        writeln!(out, "{}{}", pad, h).unwrap();
        if !f.effects.is_empty() {
            writeln!(out, "{}    effects [{}]", pad, f.effects.join(", ")).unwrap();
        }
        for pre in &f.pre_conds {
            writeln!(out, "{}    pre {{ {} }}", pad, Self::fmt_ast_expr(pre)).unwrap();
        }
        for (rn, post) in &f.post_conds {
            let lbl = rn.as_deref().unwrap_or("_");
            writeln!(out, "{}    post({}) {{ {} }}", pad, lbl, Self::fmt_ast_expr(post)).unwrap();
        }
        writeln!(out, "{}{{", pad).unwrap();
        for st in &f.stmts {
            Self::fmt_ast_stmt(out, st, indent + 1);
        }
        writeln!(out, "{}}}\n", pad).unwrap();
    }

    fn fmt_ast_stmt(out: &mut String, s: &Stmt, indent: usize) {
        let pad = "    ".repeat(indent);
        match s {
            Stmt::Let { name, is_mut, ty, value } => {
                let ty_s = ty.as_ref().map(|t| format!(": {}", t.to_fef9())).unwrap_or_default();
                writeln!(out, "{}let {}{}{} = {}", pad, if *is_mut { "mut " } else { "" }, name, ty_s, Self::fmt_ast_expr(value)).unwrap();
            }
            Stmt::Assign { target, op, value } => {
                writeln!(out, "{}{} {} {}", pad, Self::fmt_ast_expr(target), op, Self::fmt_ast_expr(value)).unwrap();
            }
            Stmt::Expr(e) => writeln!(out, "{}{}", pad, Self::fmt_ast_expr(e)).unwrap(),
            Stmt::Return(Some(e)) => writeln!(out, "{}return {}", pad, Self::fmt_ast_expr(e)).unwrap(),
            Stmt::Return(None) => writeln!(out, "{}return", pad).unwrap(),
            Stmt::Break => writeln!(out, "{}break", pad).unwrap(),
            Stmt::Continue => writeln!(out, "{}continue", pad).unwrap(),
            Stmt::Unsafe(body) => {
                writeln!(out, "{}unsafe {{", pad).unwrap();
                for b in body { Self::fmt_ast_stmt(out, b, indent + 1); }
                writeln!(out, "{}}}", pad).unwrap();
            }
            Stmt::Arena { name, size_bytes, body } => {
                writeln!(out, "{}arena {}(size: {}) {{", pad, name, Self::fmt_ast_expr(size_bytes)).unwrap();
                for b in body { Self::fmt_ast_stmt(out, b, indent + 1); }
                writeln!(out, "{}}}", pad).unwrap();
            }
            Stmt::If { cond, then_body, else_body } => {
                writeln!(out, "{}if {} {{", pad, Self::fmt_ast_expr(cond)).unwrap();
                for b in then_body { Self::fmt_ast_stmt(out, b, indent + 1); }
                if else_body.is_empty() {
                    writeln!(out, "{}}}", pad).unwrap();
                } else {
                    writeln!(out, "{}}} else {{", pad).unwrap();
                    for b in else_body { Self::fmt_ast_stmt(out, b, indent + 1); }
                    writeln!(out, "{}}}", pad).unwrap();
                }
            }
            Stmt::While { cond, body } => {
                writeln!(out, "{}while {} {{", pad, Self::fmt_ast_expr(cond)).unwrap();
                for b in body { Self::fmt_ast_stmt(out, b, indent + 1); }
                writeln!(out, "{}}}", pad).unwrap();
            }
            Stmt::Loop { body } => {
                writeln!(out, "{}loop {{", pad).unwrap();
                for b in body { Self::fmt_ast_stmt(out, b, indent + 1); }
                writeln!(out, "{}}}", pad).unwrap();
            }
            Stmt::For { var, start, end, body } => {
                writeln!(out, "{}for {} in {}..{} {{", pad, var, Self::fmt_ast_expr(start), Self::fmt_ast_expr(end)).unwrap();
                for b in body { Self::fmt_ast_stmt(out, b, indent + 1); }
                writeln!(out, "{}}}", pad).unwrap();
            }
            Stmt::Match { expr, arms } => {
                writeln!(out, "{}match {} {{", pad, Self::fmt_ast_expr(expr)).unwrap();
                for a in arms {
                    let p = Self::fmt_pattern(&a.pat);
                    let g = a.guard.as_ref().map(|ge| format!(" if {}", Self::fmt_ast_expr(ge))).unwrap_or_default();
                    writeln!(out, "{}    {}{} => {{", pad, p, g).unwrap();
                    for b in &a.body { Self::fmt_ast_stmt(out, b, indent + 2); }
                    writeln!(out, "{}    }}", pad).unwrap();
                }
                writeln!(out, "{}}}", pad).unwrap();
            }
        }
    }

    fn bin_prec(op: &str) -> u8 {
        match op {
            "||" => 1, "&&" => 2, "|" => 3, "^" => 4, "&" => 5,
            "==" | "!=" => 6, "<" | "<=" | ">" | ">=" => 7,
            "<<" | ">>" => 8, "+" | "-" => 9, "*" | "/" | "%" | "@" => 10,
            _ => 0,
        }
    }

    fn fmt_pattern(p: &crate::Pattern) -> String {
        match p {
            crate::Pattern::Wildcard => "_".into(),
            crate::Pattern::Literal(e) => Self::fmt_ast_expr(e),
            crate::Pattern::Binding(n) => n.clone(),
            crate::Pattern::Variant { enum_name, variant, bindings, field_bindings } => {
                let prefix = enum_name.as_ref().map(|e| format!("{}::", e)).unwrap_or_default();
                if !bindings.is_empty() {
                    format!("{}{}({})", prefix, variant, bindings.join(", "))
                } else if !field_bindings.is_empty() {
                    let fs = field_bindings
                        .iter()
                        .map(|(f, b)| if f == b { f.clone() } else { format!("{}: {}", f, b) })
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{}{} {{ {} }}", prefix, variant, fs)
                } else {
                    format!("{}{}", prefix, variant)
                }
            }
        }
    }

    fn fmt_ast_expr(e: &Expr) -> String {
        match e {
            Expr::Int(v) => v.to_string(),
            Expr::Int128(v) => format!("{}i128", v),
            Expr::Float(v) => format!("{:?}", v),
            Expr::Float32(v) => format!("{:?}f32", v),
            Expr::Bool(b) => b.to_string(),
            Expr::Char(c) => match *c {
                b'\n' => "'\\n'".into(),
                b'\r' => "'\\r'".into(),
                b'\t' => "'\\t'".into(),
                b'\0' => "'\\0'".into(),
                b'\\' => "'\\\\'".into(),
                b'\'' => "'\\''".into(),
                other => format!("'{}'", other as char),
            },
            Expr::Str(s) => format!("{:?}", s),
            Expr::Ident(n) => n.clone(),
            Expr::Path { base, member } => format!("{}::{}", base, member),
            Expr::Unary { op, operand } => {
                let inner = Self::fmt_ast_expr(operand);
                if matches!(operand.as_ref(), Expr::Binary { .. }) {
                    format!("{} ({})", op, inner)
                } else if *op == "&mut" {
                    format!("&mut {}", inner)
                } else {
                    format!("{}{}", op, inner)
                }
            }
            Expr::Binary { op, lhs, rhs } => {
                let p = Self::bin_prec(op);
                let ls = match lhs.as_ref() {
                    Expr::Binary { op: lop, .. } if Self::bin_prec(lop) < p => format!("({})", Self::fmt_ast_expr(lhs)),
                    _ => Self::fmt_ast_expr(lhs),
                };
                let rs = match rhs.as_ref() {
                    Expr::Binary { op: rop, .. } if Self::bin_prec(rop) <= p => format!("({})", Self::fmt_ast_expr(rhs)),
                    _ => Self::fmt_ast_expr(rhs),
                };
                format!("{} {} {}", ls, op, rs)
            }
            Expr::Cast { expr, ty } => format!("({} as {})", Self::fmt_ast_expr(expr), ty.to_fef9()),
            Expr::Try(inner) => format!("{}?", Self::fmt_ast_expr(inner)),
            Expr::Await(inner) => format!("{}.await", Self::fmt_ast_expr(inner)),
            Expr::Call { callee, args, .. } => {
                let a = args.iter().map(|(lbl, e)| {
                    if let Some(l) = lbl { format!("{}: {}", l, Self::fmt_ast_expr(e)) } else { Self::fmt_ast_expr(e) }
                }).collect::<Vec<_>>().join(", ");
                format!("{}({})", callee, a)
            }
            Expr::MethodCall { receiver, method, args } => {
                let a = args.iter().map(|(lbl, e)| {
                    if let Some(l) = lbl { format!("{}: {}", l, Self::fmt_ast_expr(e)) } else { Self::fmt_ast_expr(e) }
                }).collect::<Vec<_>>().join(", ");
                format!("{}.{}({})", Self::fmt_ast_expr(receiver), method, a)
            }
            Expr::Field { base, field } => format!("{}.{}", Self::fmt_ast_expr(base), field),
            Expr::Index { base, index } => format!("{}[{}]", Self::fmt_ast_expr(base), Self::fmt_ast_expr(index)),
            Expr::Slice { base, start, end } => {
                let s = start.as_ref().map(|x| Self::fmt_ast_expr(x)).unwrap_or_default();
                let e = end.as_ref().map(|x| Self::fmt_ast_expr(x)).unwrap_or_default();
                format!("{}[{}..{}]", Self::fmt_ast_expr(base), s, e)
            }
            Expr::MultiIndex { base, row, col } => format!("{}[{}, {}]", Self::fmt_ast_expr(base), Self::fmt_ast_expr(row), Self::fmt_ast_expr(col)),
            Expr::StructLit { name, fields, .. } => {
                let fs = fields.iter().map(|(k, v)| format!("{}: {}", k, Self::fmt_ast_expr(v))).collect::<Vec<_>>().join(", ");
                format!("{} {{ {} }}", name, fs)
            }
            Expr::EnumLit { enum_name, variant, tuple_args, struct_fields, .. } => {
                let prefix = enum_name.as_ref().map(|e| format!("{}::", e)).unwrap_or_default();
                if !tuple_args.is_empty() {
                    let a = tuple_args.iter().map(Self::fmt_ast_expr).collect::<Vec<_>>().join(", ");
                    format!("{}{}({})", prefix, variant, a)
                } else if !struct_fields.is_empty() {
                    let fs = struct_fields.iter().map(|(k, v)| format!("{}: {}", k, Self::fmt_ast_expr(v))).collect::<Vec<_>>().join(", ");
                    format!("{}{} {{ {} }}", prefix, variant, fs)
                } else {
                    format!("{}{}", prefix, variant)
                }
            }
            Expr::Match { expr, arms } => {
                let arm_strs = arms
                    .iter()
                    .map(|a| format!("{} => {{ ... }}", Self::fmt_pattern(&a.pat)))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("match {} {{ {} }}", Self::fmt_ast_expr(expr), arm_strs)
            }
            Expr::Closure { params, .. } => {
                let ps = params
                    .iter()
                    .map(|(n, t)| if let Some(ty) = t { format!("{}: {}", n, ty.to_fef9()) } else { n.clone() })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("|{}| {{ ... }}", ps)
            }
            Expr::ArrayLit(items) => {
                let it = items.iter().map(Self::fmt_ast_expr).collect::<Vec<_>>().join(", ");
                format!("[{}]", it)
            }
            Expr::ArrayRepeat { value, len } => format!("[{}; {}]", Self::fmt_ast_expr(value), len),
            Expr::SizeOf(ty) => format!("sizeof({})", ty.to_fef9()),
        }
    }

    fn fmt_stmt(s: &FmtStmt) -> String {
        match s {
            FmtStmt::Let { name, value } => format!("let {} = {}", name, Self::fmt_expr(value)),
            FmtStmt::Return(Some(e)) => format!("return {}", Self::fmt_expr(e)),
            FmtStmt::Return(None) => "return".into(),
        }
    }

    fn fmt_expr(e: &FmtExpr) -> String {
        match e {
            FmtExpr::Ident(s) => s.clone(),
            FmtExpr::Binary { op, lhs, rhs } => format!("{} {} {}", Self::fmt_expr(lhs), op, Self::fmt_expr(rhs)),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LintFinding {
    pub code: &'static str,
    pub severity: &'static str,
    pub symbol: String,
    pub message: String,
    pub suggested_fix: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LintReport {
    pub schema_version: &'static str,
    pub tool: &'static str,
    pub ok: bool,
    pub findings: Vec<LintFinding>,
}

pub struct Linter;
impl Linter {
    pub fn lint_program(p: &FmtProgram) -> LintReport {
        let mut findings = Vec::new();
        for f in &p.functions {
            if !f.name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
                findings.push(LintFinding {
                    code: "L0101",
                    severity: "warning",
                    symbol: f.name.clone(),
                    message: format!("Function `{}` should use snake_case", f.name),
                    suggested_fix: None,
                });
            }
            if f.is_pub && f.effects.is_empty() {
                findings.push(LintFinding {
                    code: "L0102",
                    severity: "warning",
                    symbol: f.name.clone(),
                    message: format!("Public function `{}` is missing explicit `effects [...]`", f.name),
                    suggested_fix: Some("effects [no_alloc]".into()),
                });
            }
        }
        LintReport {
            schema_version: "0.2",
            tool: "fef9-lint 0.3.0",
            ok: !findings.iter().any(|x| x.severity == "error"),
            findings,
        }
    }

    pub fn lint_ast(p: &Program) -> LintReport {
        let mut findings = Vec::new();
        for f in p.all_functions() {
            let check_name = f.name.split("__").last().unwrap_or(&f.name);
            if !check_name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
                findings.push(LintFinding {
                    code: "L0101",
                    severity: "warning",
                    symbol: f.name.clone(),
                    message: format!("Function `{}` should use snake_case", f.name),
                    suggested_fix: None,
                });
            }
            if f.is_pub && f.effects.is_empty() && f.name != "main" {
                findings.push(LintFinding {
                    code: "L0102",
                    severity: "warning",
                    symbol: f.name.clone(),
                    message: format!("Public function `{}` is missing explicit `effects [...]`", f.name),
                    suggested_fix: Some("effects [no_alloc]".into()),
                });
            }
            if f.is_pure {
                for eff in &f.effects {
                    if IMPURE_EFFECTS.contains(&eff.as_str()) {
                        findings.push(LintFinding {
                            code: "L0103",
                            severity: "error",
                            symbol: f.name.clone(),
                            message: format!("`pure fn {}` declares impure effect `{}`", f.name, eff),
                            suggested_fix: Some("remove impure effect or remove `pure`".into()),
                        });
                    }
                }
            }
            Self::lint_stmts_match_reach(&f.name, &f.stmts, &mut findings);
        }
        LintReport {
            schema_version: "0.3",
            tool: "fef9-lint 0.3.0",
            ok: !findings.iter().any(|x| x.severity == "error"),
            findings,
        }
    }

    fn lint_stmts_match_reach(fn_name: &str, stmts: &[Stmt], findings: &mut Vec<LintFinding>) {
        for s in stmts {
            match s {
                Stmt::Match { arms, .. } => {
                    let mut saw_catchall = false;
                    for a in arms {
                        if saw_catchall {
                            findings.push(LintFinding {
                                code: "L0104",
                                severity: "warning",
                                symbol: fn_name.into(),
                                message: "Unreachable match arm after wildcard/binding pattern".into(),
                                suggested_fix: None,
                            });
                        }
                        if a.guard.is_none()
                            && matches!(a.pat, crate::Pattern::Wildcard | crate::Pattern::Binding(_))
                        {
                            saw_catchall = true;
                        }
                        Self::lint_stmts_match_reach(fn_name, &a.body, findings);
                    }
                }
                Stmt::If { then_body, else_body, .. } => {
                    Self::lint_stmts_match_reach(fn_name, then_body, findings);
                    Self::lint_stmts_match_reach(fn_name, else_body, findings);
                }
                Stmt::While { body, .. }
                | Stmt::Loop { body }
                | Stmt::For { body, .. }
                | Stmt::Arena { body, .. }
                | Stmt::Unsafe(body) => Self::lint_stmts_match_reach(fn_name, body, findings),
                _ => {}
            }
        }
    }
}
