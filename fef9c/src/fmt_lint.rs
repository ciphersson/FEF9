use std::collections::HashSet;
use std::fmt::Write;
use serde::Serialize;
use crate::{
    EnumDecl, Expr, GenericParam, Pattern, Program, Stmt, TraitDecl, TypeExpr, VariantPayload,
};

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

fn canonical_sorted_dedup(items: &[String]) -> Vec<String> {
    let mut out: Vec<String> = items.to_vec();
    out.sort();
    out.dedup();
    out
}

pub struct Formatter;
impl Formatter {
    pub fn format_source(source: &str) -> Result<String, String> {
        let (prog, diags) = crate::frontend::parse_source(source);
        if let Some(err) = diags.iter().find(|d| d.severity == "error") {
            return Err(format!("{}: {}", err.code, err.message));
        }
        Ok(Self::format_ast(&prog))
    }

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
            if !f.effects.is_empty() {
                let effs = canonical_sorted_dedup(&f.effects);
                writeln!(out, "    effects [{}]", effs.join(", ")).unwrap();
            }
            writeln!(out, "{{").unwrap();
            for s in &f.stmts { writeln!(out, "    {}", Self::fmt_stmt(s)).unwrap(); }
            writeln!(out, "}}").unwrap();
        }
        out
    }

    fn fmt_type(t: &TypeExpr) -> String {
        match t {
            TypeExpr::Matrix { col_major, .. } => {
                let layout = if *col_major { "col_major" } else { "row_major" };
                format!("{} @layout({})", t.to_fef9(), layout)
            }
            _ => t.to_fef9(),
        }
    }

    fn fmt_generics(generics: &[GenericParam]) -> String {
        if generics.is_empty() {
            return String::new();
        }
        let parts: Vec<String> = generics
            .iter()
            .map(|g| match g {
                GenericParam::Type { name, bounds } => {
                    if bounds.is_empty() {
                        name.clone()
                    } else {
                        format!("{}: {}", name, bounds.join(" + "))
                    }
                }
                GenericParam::Const { name, ty } => format!("const {}: {}", name, Self::fmt_type(ty)),
            })
            .collect();
        format!("<{}>", parts.join(", "))
    }

    pub fn format_ast(p: &Program) -> String {
        let mut out = String::new();
        if !p.module_path.is_empty() {
            writeln!(out, "module {}\n", p.module_path.join("::")).unwrap();
        }
        if !p.submodules.is_empty() {
            for m in canonical_sorted_dedup(&p.submodules) {
                writeln!(out, "mod {}", m).unwrap();
            }
            writeln!(out).unwrap();
        }
        if !p.imports.is_empty() {
            for imp in canonical_sorted_dedup(&p.imports) {
                writeln!(out, "use {}", imp).unwrap();
            }
            writeln!(out).unwrap();
        }
        for c in &p.consts {
            writeln!(
                out,
                "{}const {}: {} = {}",
                if c.is_pub { "pub " } else { "" },
                c.name,
                Self::fmt_type(&c.ty),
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
                Self::fmt_type(&st.ty),
                init
            ).unwrap();
        }
        if !p.consts.is_empty() || !p.statics.is_empty() { writeln!(out).unwrap(); }
        for s in &p.structs {
            if s.is_packed { writeln!(out, "@packed").unwrap(); }
            if s.is_repr_c { writeln!(out, "@repr(C)").unwrap(); }
            if s.is_json { writeln!(out, "@json").unwrap(); }
            writeln!(
                out,
                "{}struct {}{} {{",
                if s.is_pub { "pub " } else { "" },
                s.name,
                Self::fmt_generics(&s.generics)
            ).unwrap();
            for (i, f) in s.fields.iter().enumerate() {
                let comma = if i + 1 < s.fields.len() { "," } else { "" };
                writeln!(out, "    {}{}: {}{}", if f.is_pub { "pub " } else { "" }, f.name, Self::fmt_type(&f.ty), comma).unwrap();
            }
            writeln!(out, "}}\n").unwrap();
        }
        for e in &p.enums {
            Self::fmt_ast_enum(&mut out, e);
        }
        for t in &p.traits {
            Self::fmt_ast_trait(&mut out, t);
        }
        for ef in &p.extern_fns {
            let mut ps: Vec<String> = ef.params.iter().map(|(n, t)| format!("{}: {}", n, Self::fmt_type(t))).collect();
            if ef.is_variadic { ps.push("...".into()); }
            let ret = if ef.ret_type == TypeExpr::Void { String::new() } else { format!(" -> {}", Self::fmt_type(&ef.ret_type)) };
            writeln!(out, "extern \"C\" fn {}({}){}", ef.name, ps.join(", "), ret).unwrap();
        }
        if !p.extern_fns.is_empty() { writeln!(out).unwrap(); }
        for f in &p.functions {
            Self::fmt_ast_fn(&mut out, f, 0, &f.name);
        }
        for imp in &p.impls {
            let g = Self::fmt_generics(&imp.generics);
            let target_args = if imp.target_args.is_empty() {
                String::new()
            } else {
                format!(
                    "<{}>",
                    imp.target_args.iter().map(Self::fmt_type).collect::<Vec<_>>().join(", ")
                )
            };
            if let Some(tr) = &imp.trait_name {
                writeln!(out, "impl{} {} for {}{} {{", g, tr, imp.target, target_args).unwrap();
            } else {
                writeln!(out, "impl{} {}{} {{", g, imp.target, target_args).unwrap();
            }
            for m in &imp.methods {
                let short = m.name.split("__").last().unwrap_or(&m.name);
                Self::fmt_ast_fn(&mut out, m, 1, short);
            }
            writeln!(out, "}}\n").unwrap();
        }

        // Normalize to exactly one trailing newline
        while out.ends_with('\n') || out.ends_with('\r') {
            out.pop();
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out
    }

    fn fmt_ast_enum(out: &mut String, e: &EnumDecl) {
        writeln!(
            out,
            "{}enum {}{} {{",
            if e.is_pub { "pub " } else { "" },
            e.name,
            Self::fmt_generics(&e.generics)
        ).unwrap();
        for (i, v) in e.variants.iter().enumerate() {
            let comma = if i + 1 < e.variants.len() { "," } else { "" };
            match &v.payload {
                VariantPayload::Unit => {
                    if let Some(val) = v.value {
                        writeln!(out, "    {} = {}{}", v.name, val, comma).unwrap();
                    } else {
                        writeln!(out, "    {}{}", v.name, comma).unwrap();
                    }
                }
                VariantPayload::Tuple(types) => {
                    let ts = types.iter().map(Self::fmt_type).collect::<Vec<_>>().join(", ");
                    writeln!(out, "    {}({}){}", v.name, ts, comma).unwrap();
                }
                VariantPayload::Struct(fields) => {
                    let fs = fields
                        .iter()
                        .map(|f| format!("{}: {}", f.name, Self::fmt_type(&f.ty)))
                        .collect::<Vec<_>>()
                        .join(", ");
                    writeln!(out, "    {} {{ {} }}{}", v.name, fs, comma).unwrap();
                }
            }
        }
        writeln!(out, "}}\n").unwrap();
    }

    fn fmt_ast_trait(out: &mut String, t: &TraitDecl) {
        writeln!(
            out,
            "{}trait {}{} {{",
            if t.is_pub { "pub " } else { "" },
            t.name,
            Self::fmt_generics(&t.generics)
        ).unwrap();
        for m in &t.methods {
            let mut h = String::new();
            if m.is_pure { h.push_str("pure "); }
            if m.is_async { h.push_str("async "); }
            let ps = m.params.iter().map(|(n, ty)| {
                if n == "self" {
                    if matches!(ty, TypeExpr::Ptr(_)) { "&mut self".into() } else { "&self".into() }
                } else {
                    format!("{}: {}", n, Self::fmt_type(ty))
                }
            }).collect::<Vec<_>>().join(", ");
            write!(h, "fn {}{}({})", m.name, Self::fmt_generics(&m.generics), ps).unwrap();
            if m.ret_type != TypeExpr::Void {
                write!(h, " -> {}", Self::fmt_type(&m.ret_type)).unwrap();
            }
            writeln!(out, "    {}", h).unwrap();
            if !m.effects.is_empty() {
                let effs = canonical_sorted_dedup(&m.effects);
                writeln!(out, "        effects [{}]", effs.join(", ")).unwrap();
            }
        }
        writeln!(out, "}}\n").unwrap();
    }

    fn fmt_ast_fn(out: &mut String, f: &crate::FnDecl, indent: usize, name: &str) {
        let pad = "    ".repeat(indent);
        if f.is_test { writeln!(out, "{}@test", pad).unwrap(); }
        if f.is_no_mangle { writeln!(out, "{}@no_mangle", pad).unwrap(); }
        if f.is_export_c { writeln!(out, "{}@export_c", pad).unwrap(); }
        let mut h = String::new();
        if f.is_pub { h.push_str("pub "); }
        if f.is_pure { h.push_str("pure "); }
        if f.is_async { h.push_str("async "); }
        let ps = f.params.iter().map(|(n, t)| {
            if n == "self" { "&mut self".into() } else { format!("{}: {}", n, Self::fmt_type(t)) }
        }).collect::<Vec<_>>().join(", ");
        write!(h, "fn {}{}({})", name, Self::fmt_generics(&f.generics), ps).unwrap();
        if f.ret_type != TypeExpr::Void {
            write!(h, " -> {}", Self::fmt_type(&f.ret_type)).unwrap();
        }
        writeln!(out, "{}{}", pad, h).unwrap();
        if !f.effects.is_empty() {
            let effs = canonical_sorted_dedup(&f.effects);
            writeln!(out, "{}    effects [{}]", pad, effs.join(", ")).unwrap();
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

    fn fmt_ast_stmt_inline(s: &Stmt) -> String {
        let mut buf = String::new();
        Self::fmt_ast_stmt(&mut buf, s, 0);
        buf.trim().to_string()
    }

    fn fmt_ast_stmt(out: &mut String, s: &Stmt, indent: usize) {
        let pad = "    ".repeat(indent);
        match s {
            Stmt::Let { name, is_mut, ty, value } => {
                let ty_s = ty.as_ref().map(|t| format!(": {}", Self::fmt_type(t))).unwrap_or_default();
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

    fn fmt_pattern(p: &Pattern) -> String {
        match p {
            Pattern::Wildcard => "_".into(),
            Pattern::Literal(e) => Self::fmt_ast_expr(e),
            Pattern::Binding(n) => n.clone(),
            Pattern::Variant { enum_name, variant, bindings, field_bindings } => {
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

    fn fmt_type_args(type_args: &[TypeExpr]) -> String {
        if type_args.is_empty() {
            String::new()
        } else {
            format!(
                "::<{}>",
                type_args.iter().map(Self::fmt_type).collect::<Vec<_>>().join(", ")
            )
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
            Expr::Cast { expr, ty } => format!("({} as {})", Self::fmt_ast_expr(expr), Self::fmt_type(ty)),
            Expr::Try(inner) => format!("{}?", Self::fmt_ast_expr(inner)),
            Expr::Await(inner) => format!("{}.await", Self::fmt_ast_expr(inner)),
            Expr::Call { callee, type_args, args } => {
                let a = args.iter().map(|(lbl, e)| {
                    if let Some(l) = lbl { format!("{}: {}", l, Self::fmt_ast_expr(e)) } else { Self::fmt_ast_expr(e) }
                }).collect::<Vec<_>>().join(", ");
                let ta = Self::fmt_type_args(type_args);
                if let Some((base, member)) = callee.split_once("__") {
                    if base.starts_with(|c: char| c.is_ascii_uppercase()) {
                        return format!("{}{}::{}({})", base, ta, member, a);
                    }
                }
                format!("{}{}({})", callee, ta, a)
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
            Expr::StructLit { name, type_args, fields } => {
                let fs = fields.iter().map(|(k, v)| format!("{}: {}", k, Self::fmt_ast_expr(v))).collect::<Vec<_>>().join(", ");
                format!("{}{} {{ {} }}", name, Self::fmt_type_args(type_args), fs)
            }
            Expr::EnumLit { enum_name, variant, type_args, tuple_args, struct_fields } => {
                let prefix = match enum_name {
                    Some(e) => format!("{}{}::", e, Self::fmt_type_args(type_args)),
                    None => String::new(),
                };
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
                    .map(|a| {
                        let p = Self::fmt_pattern(&a.pat);
                        let g = a.guard.as_ref().map(|ge| format!(" if {}", Self::fmt_ast_expr(ge))).unwrap_or_default();
                        if a.body.len() == 1 {
                            if let Stmt::Expr(e) = &a.body[0] {
                                return format!("{}{} => {}", p, g, Self::fmt_ast_expr(e));
                            }
                        }
                        let stmts = a.body.iter().map(Self::fmt_ast_stmt_inline).collect::<Vec<_>>().join("\n        ");
                        format!("{}{} => {{ {} }}", p, g, stmts)
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("match {} {{ {} }}", Self::fmt_ast_expr(expr), arm_strs)
            }
            Expr::Closure { params, ret_type, body } => {
                let ps = params
                    .iter()
                    .map(|(n, t)| if let Some(ty) = t { format!("{}: {}", n, Self::fmt_type(ty)) } else { n.clone() })
                    .collect::<Vec<_>>()
                    .join(", ");
                let rt = ret_type.as_ref().map(|t| format!(" -> {}", Self::fmt_type(t))).unwrap_or_default();
                if body.len() == 1 {
                    if let Stmt::Expr(e) = &body[0] {
                        return format!("|{}|{} {}", ps, rt, Self::fmt_ast_expr(e));
                    }
                }
                let inner = body.iter().map(Self::fmt_ast_stmt_inline).collect::<Vec<_>>().join("; ");
                format!("|{}|{} {{ {} }}", ps, rt, inner)
            }
            Expr::ArrayLit(items) => {
                let it = items.iter().map(Self::fmt_ast_expr).collect::<Vec<_>>().join(", ");
                format!("[{}]", it)
            }
            Expr::ArrayRepeat { value, len } => format!("[{}; {}]", Self::fmt_ast_expr(value), len),
            Expr::SizeOf(ty) => format!("sizeof({})", Self::fmt_type(ty)),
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

fn root_ident(e: &Expr) -> Option<&str> {
    match e {
        Expr::Ident(n) => Some(n.as_str()),
        Expr::Field { base, .. } => root_ident(base),
        Expr::Index { base, .. } => root_ident(base),
        Expr::MultiIndex { base, .. } => root_ident(base),
        Expr::Slice { base, .. } => root_ident(base),
        Expr::Unary { operand, .. } => root_ident(operand),
        _ => None,
    }
}

fn collect_expr_usage(e: &Expr, used: &mut HashSet<String>, mutated: &mut HashSet<String>, bool_cmps: &mut usize) {
    match e {
        Expr::Ident(n) => { used.insert(n.clone()); }
        Expr::Unary { op, operand } => {
            if *op == "&mut" {
                if let Some(r) = root_ident(operand) {
                    mutated.insert(r.to_string());
                }
            }
            collect_expr_usage(operand, used, mutated, bool_cmps);
        }
        Expr::Binary { op, lhs, rhs } => {
            if (*op == "==" || *op == "!=")
                && (matches!(lhs.as_ref(), Expr::Bool(_)) || matches!(rhs.as_ref(), Expr::Bool(_)))
            {
                *bool_cmps += 1;
            }
            collect_expr_usage(lhs, used, mutated, bool_cmps);
            collect_expr_usage(rhs, used, mutated, bool_cmps);
        }
        Expr::Cast { expr, .. } | Expr::Try(expr) | Expr::Await(expr) => {
            collect_expr_usage(expr, used, mutated, bool_cmps);
        }
        Expr::Call { args, .. } => {
            for (_, a) in args {
                collect_expr_usage(a, used, mutated, bool_cmps);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            if let Some(r) = root_ident(receiver) {
                mutated.insert(r.to_string());
            }
            collect_expr_usage(receiver, used, mutated, bool_cmps);
            for (_, a) in args {
                collect_expr_usage(a, used, mutated, bool_cmps);
            }
        }
        Expr::Field { base, .. } => collect_expr_usage(base, used, mutated, bool_cmps),
        Expr::Index { base, index } => {
            collect_expr_usage(base, used, mutated, bool_cmps);
            collect_expr_usage(index, used, mutated, bool_cmps);
        }
        Expr::Slice { base, start, end } => {
            collect_expr_usage(base, used, mutated, bool_cmps);
            if let Some(s) = start { collect_expr_usage(s, used, mutated, bool_cmps); }
            if let Some(en) = end { collect_expr_usage(en, used, mutated, bool_cmps); }
        }
        Expr::MultiIndex { base, row, col } => {
            collect_expr_usage(base, used, mutated, bool_cmps);
            collect_expr_usage(row, used, mutated, bool_cmps);
            collect_expr_usage(col, used, mutated, bool_cmps);
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_expr_usage(v, used, mutated, bool_cmps);
            }
        }
        Expr::EnumLit { tuple_args, struct_fields, .. } => {
            for a in tuple_args {
                collect_expr_usage(a, used, mutated, bool_cmps);
            }
            for (_, v) in struct_fields {
                collect_expr_usage(v, used, mutated, bool_cmps);
            }
        }
        Expr::Match { expr, arms } => {
            collect_expr_usage(expr, used, mutated, bool_cmps);
            for a in arms {
                if let Some(g) = &a.guard {
                    collect_expr_usage(g, used, mutated, bool_cmps);
                }
                for st in &a.body {
                    let mut dummy_decl = Vec::new();
                    let mut dummy_seen = HashSet::new();
                    collect_stmt_usage(st, &mut dummy_decl, &mut dummy_seen, used, mutated, bool_cmps);
                }
            }
        }
        Expr::Closure { body, .. } => {
            for st in body {
                let mut dummy_decl = Vec::new();
                let mut dummy_seen = HashSet::new();
                collect_stmt_usage(st, &mut dummy_decl, &mut dummy_seen, used, mutated, bool_cmps);
            }
        }
        Expr::ArrayLit(items) => {
            for it in items {
                collect_expr_usage(it, used, mutated, bool_cmps);
            }
        }
        Expr::ArrayRepeat { value, .. } => collect_expr_usage(value, used, mutated, bool_cmps),
        _ => {}
    }
}

fn collect_stmt_usage(
    s: &Stmt,
    declared: &mut Vec<(String, bool)>,
    seen_decl: &mut HashSet<String>,
    used: &mut HashSet<String>,
    mutated: &mut HashSet<String>,
    bool_cmps: &mut usize,
) {
    match s {
        Stmt::Let { name, is_mut, value, .. } => {
            collect_expr_usage(value, used, mutated, bool_cmps);
            if !name.starts_with('_') && seen_decl.insert(name.clone()) {
                declared.push((name.clone(), *is_mut));
            }
        }
        Stmt::Assign { target, value, .. } => {
            if let Some(r) = root_ident(target) {
                mutated.insert(r.to_string());
                used.insert(r.to_string());
            }
            collect_expr_usage(target, used, mutated, bool_cmps);
            collect_expr_usage(value, used, mutated, bool_cmps);
        }
        Stmt::Expr(e) => collect_expr_usage(e, used, mutated, bool_cmps),
        Stmt::Return(Some(e)) => collect_expr_usage(e, used, mutated, bool_cmps),
        Stmt::If { cond, then_body, else_body } => {
            collect_expr_usage(cond, used, mutated, bool_cmps);
            for b in then_body {
                collect_stmt_usage(b, declared, seen_decl, used, mutated, bool_cmps);
            }
            for b in else_body {
                collect_stmt_usage(b, declared, seen_decl, used, mutated, bool_cmps);
            }
        }
        Stmt::While { cond, body } => {
            collect_expr_usage(cond, used, mutated, bool_cmps);
            for b in body {
                collect_stmt_usage(b, declared, seen_decl, used, mutated, bool_cmps);
            }
        }
        Stmt::Loop { body } | Stmt::Unsafe(body) => {
            for b in body {
                collect_stmt_usage(b, declared, seen_decl, used, mutated, bool_cmps);
            }
        }
        Stmt::For { start, end, body, .. } => {
            collect_expr_usage(start, used, mutated, bool_cmps);
            collect_expr_usage(end, used, mutated, bool_cmps);
            for b in body {
                collect_stmt_usage(b, declared, seen_decl, used, mutated, bool_cmps);
            }
        }
        Stmt::Arena { size_bytes, body, .. } => {
            collect_expr_usage(size_bytes, used, mutated, bool_cmps);
            for b in body {
                collect_stmt_usage(b, declared, seen_decl, used, mutated, bool_cmps);
            }
        }
        Stmt::Match { expr, arms } => {
            collect_expr_usage(expr, used, mutated, bool_cmps);
            for a in arms {
                if let Some(g) = &a.guard {
                    collect_expr_usage(g, used, mutated, bool_cmps);
                }
                for b in &a.body {
                    collect_stmt_usage(b, declared, seen_decl, used, mutated, bool_cmps);
                }
            }
        }
        Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
    }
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
            schema_version: "1.0",
            tool: concat!("fef9-lint ", env!("CARGO_PKG_VERSION")),
            ok: !findings.iter().any(|x| x.severity == "error"),
            findings,
        }
    }

    pub fn lint_source(source: &str) -> Vec<LintFinding> {
        let mut findings = Vec::new();
        let mut in_block_comment = false;
        for (idx, raw_line) in source.lines().enumerate() {
            let bytes = raw_line.as_bytes();
            let mut code = String::new();
            let mut i = 0usize;
            let mut in_str = false;
            while i < bytes.len() {
                if in_block_comment {
                    if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        in_block_comment = false;
                        i += 2;
                    } else {
                        i += 1;
                    }
                    continue;
                }
                if in_str {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        in_str = false;
                    }
                    i += 1;
                    continue;
                }
                if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
                    break;
                }
                if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    in_block_comment = true;
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    in_str = true;
                    i += 1;
                    continue;
                }
                code.push(bytes[i] as char);
                i += 1;
            }
            if code.trim_end().ends_with(';') {
                findings.push(LintFinding {
                    code: "L0108",
                    severity: "warning",
                    symbol: "<source>".into(),
                    message: format!(
                        "Unnecessary trailing semicolon on line {} (FEF9 statements are newline-terminated)",
                        idx + 1
                    ),
                    suggested_fix: Some("remove trailing `;`".into()),
                });
            }
        }
        findings
    }

    pub fn lint_file_full(p: &Program, source: &str, strict: bool) -> LintReport {
        let mut report = Self::lint_ast(p);
        report.findings.extend(Self::lint_source(source));
        report.ok = if strict {
            report.findings.is_empty()
        } else {
            !report.findings.iter().any(|x| x.severity == "error")
        };
        report
    }

    pub fn lint_ast(p: &Program) -> LintReport {
        let mut findings = Vec::new();
        // L0107: unsorted or duplicate `use` imports
        if p.imports.len() > 1 {
            let canonical_imps = canonical_sorted_dedup(&p.imports);
            if p.imports != canonical_imps {
                findings.push(LintFinding {
                    code: "L0107",
                    severity: "warning",
                    symbol: "<module>".into(),
                    message: "Imports are not in canonical sorted order; sort and deduplicate `use` declarations".into(),
                    suggested_fix: Some(
                        canonical_imps
                            .iter()
                            .map(|i| format!("use {}", i))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    ),
                });
            }
        }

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
            // L0106: unsorted or duplicate `effects [...]`
            if !f.effects.is_empty() {
                let canonical_effs = canonical_sorted_dedup(&f.effects);
                if f.effects != canonical_effs {
                    let eff_str = format!("effects [{}]", canonical_effs.join(", "));
                    findings.push(LintFinding {
                        code: "L0106",
                        severity: "warning",
                        symbol: f.name.clone(),
                        message: format!(
                            "Effects on `{}` are not in canonical sorted order; use `{}`",
                            f.name, eff_str
                        ),
                        suggested_fix: Some(eff_str),
                    });
                }
            }

            Self::lint_stmts_match_reach(&f.name, &f.stmts, &mut findings);

            // L0105 (unused locals / unnecessary `let mut`) + L0108 (redundant bool comparisons)
            let mut declared = Vec::new();
            let mut seen_decl = HashSet::new();
            let mut used = HashSet::new();
            let mut mutated = HashSet::new();
            let mut bool_cmps = 0usize;
            for pre in &f.pre_conds {
                collect_expr_usage(pre, &mut used, &mut mutated, &mut bool_cmps);
            }
            for (_, post) in &f.post_conds {
                collect_expr_usage(post, &mut used, &mut mutated, &mut bool_cmps);
            }
            for st in &f.stmts {
                collect_stmt_usage(st, &mut declared, &mut seen_decl, &mut used, &mut mutated, &mut bool_cmps);
            }
            for (name, is_mut) in declared {
                if !used.contains(&name) {
                    findings.push(LintFinding {
                        code: "L0105",
                        severity: "warning",
                        symbol: f.name.clone(),
                        message: format!("Unused variable `{}` (prefix with `_` if intentional)", name),
                        suggested_fix: Some(format!("_{}", name)),
                    });
                } else if is_mut && !mutated.contains(&name) {
                    findings.push(LintFinding {
                        code: "L0105",
                        severity: "warning",
                        symbol: f.name.clone(),
                        message: format!("Variable `{}` does not need to be mutable (use `let`)", name),
                        suggested_fix: Some(format!("let {}", name)),
                    });
                }
            }
            if bool_cmps > 0 {
                findings.push(LintFinding {
                    code: "L0108",
                    severity: "warning",
                    symbol: f.name.clone(),
                    message: format!("Redundant boolean comparison in `{}`; use canonical boolean expression", f.name),
                    suggested_fix: Some("remove `== true` / `!= false` or negate directly".into()),
                });
            }
        }
        LintReport {
            schema_version: "1.0",
            tool: concat!("fef9-lint ", env!("CARGO_PKG_VERSION")),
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
                            && matches!(a.pat, Pattern::Wildcard | Pattern::Binding(_))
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
