use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::{Mutex, OnceLock};
use serde::Serialize;
use crate::async_lower::lower_async_program;
use crate::frontend::{parse_source, resolve_std_module};
use crate::reflection::{json_derive_helpers_source, synthesize_json_methods};
use crate::{
    EnumDecl, EnumVariantDecl, Expr, FnDecl, GenericParam, ImplDecl, MatchArm, Pattern, Program,
    Stmt, StructDecl, StructFieldDecl, TypeExpr, VariantPayload,
};

#[derive(Debug, Clone, Serialize)]
pub struct MonomorphError {
    pub code: &'static str,
    pub severity: &'static str,
    pub stage: &'static str,
    pub symbol: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub enum TypeArg {
    Named(String),
    ConstUsize(usize),
}

impl TypeArg {
    fn mangle(&self) -> String {
        match self {
            TypeArg::Named(s) => s.replace("::", "_"),
            TypeArg::ConstUsize(n) => format!("N{}", n),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct GenericTemplate {
    pub name: String,
    pub param_count: usize,
    pub body_template: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MonomorphInstance {
    pub mangled_name: String,
    pub base_name: String,
    pub args: Vec<TypeArg>,
    pub specialized_ir: String,
}

pub struct Monomorphizer {
    templates: HashMap<String, GenericTemplate>,
    emitted: HashSet<String>,
    instances: Vec<MonomorphInstance>,
}

impl Default for Monomorphizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Monomorphizer {
    pub fn new() -> Self {
        Self { templates: HashMap::new(), emitted: HashSet::new(), instances: Vec::new() }
    }
    pub fn register_template(&mut self, tmpl: GenericTemplate) {
        self.templates.insert(tmpl.name.clone(), tmpl);
    }
    pub fn instantiate(&mut self, base_name: &str, args: Vec<TypeArg>) -> Result<String, String> {
        let tmpl = self.templates.get(base_name).ok_or_else(|| format!("Template `{}` not found", base_name))?;
        let mangled = format!("{}__{}", base_name, args.iter().map(TypeArg::mangle).collect::<Vec<_>>().join("_"));
        if self.emitted.insert(mangled.clone()) {
            let mut ir = tmpl.body_template.replace("{FN_NAME}", &mangled);
            for (i, a) in args.iter().enumerate() {
                ir = ir.replace(
                    &format!("{{T{}}}", i),
                    &match a {
                        TypeArg::Named(s) => s.clone(),
                        TypeArg::ConstUsize(n) => n.to_string(),
                    },
                );
            }
            self.instances.push(MonomorphInstance { mangled_name: mangled.clone(), base_name: base_name.into(), args, specialized_ir: ir });
        }
        Ok(mangled)
    }
    pub fn instances(&self) -> &[MonomorphInstance] {
        &self.instances
    }
}

const MAX_MONO_DEPTH: usize = 32;

pub fn mangle_type(ty: &TypeExpr) -> String {
    match ty {
        TypeExpr::I8 => "i8".into(),
        TypeExpr::I16 => "i16".into(),
        TypeExpr::I32 => "i32".into(),
        TypeExpr::I64 => "i64".into(),
        TypeExpr::U8 => "u8".into(),
        TypeExpr::U16 => "u16".into(),
        TypeExpr::U32 => "u32".into(),
        TypeExpr::U64 => "u64".into(),
        TypeExpr::Usize => "usize".into(),
        TypeExpr::Isize => "isize".into(),
        TypeExpr::I128 => "i128".into(),
        TypeExpr::U128 => "u128".into(),
        TypeExpr::BitInt { bits, signed } => format!("{}{}", if *signed { "i" } else { "u" }, bits),
        TypeExpr::F32 => "f32".into(),
        TypeExpr::F64 => "f64".into(),
        TypeExpr::Bool => "bool".into(),
        TypeExpr::Void => "void".into(),
        TypeExpr::Ptr(inner) => format!("ptr_{}", mangle_type(inner)),
        TypeExpr::Slice { elem, is_mut } => {
            if *is_mut { format!("mslice_{}", mangle_type(elem)) } else { format!("slice_{}", mangle_type(elem)) }
        }
        TypeExpr::StrSlice => "strslice".into(),
        TypeExpr::FnPtr { params, ret } => {
            let ps = params.iter().map(mangle_type).collect::<Vec<_>>().join("_");
            format!("fn_{}_{}", ps, mangle_type(ret))
        }
        TypeExpr::Array { elem, len, .. } => format!("arr{}_{}", len, mangle_type(elem)),
        TypeExpr::Matrix { elem, rows, cols, .. } => format!("mat{}x{}_{}", rows, cols, mangle_type(elem)),
        TypeExpr::Generic { name, args } => mangle_name(name, args),
        TypeExpr::ConstInt(n) => format!("N{}", n),
        TypeExpr::Named(n) => n.replace("::", "_"),
    }
}

pub fn mangle_name(base: &str, args: &[TypeExpr]) -> String {
    if args.is_empty() {
        return base.to_string();
    }
    format!("{}__{}", base, args.iter().map(mangle_type).collect::<Vec<_>>().join("__"))
}

fn prelude_option_enum() -> EnumDecl {
    EnumDecl {
        is_pub: true,
        name: "Option".into(),
        generics: vec![GenericParam::Type { name: "T".into(), bounds: vec![] }],
        variants: vec![
            EnumVariantDecl { name: "Some".into(), payload: VariantPayload::Tuple(vec![TypeExpr::Named("T".into())]), value: None },
            EnumVariantDecl { name: "None".into(), payload: VariantPayload::Unit, value: None },
        ],
    }
}

fn prelude_option_impl() -> ImplDecl {
    let self_ty = TypeExpr::Ptr(Box::new(TypeExpr::Named("Option".into())));
    ImplDecl {
        generics: vec![GenericParam::Type { name: "T".into(), bounds: vec![] }],
        trait_name: None,
        target: "Option".into(),
        target_args: vec![TypeExpr::Named("T".into())],
        methods: vec![
            FnDecl {
                is_pub: true, is_pure: false, is_async: false, is_no_mangle: false, is_export_c: false, is_test: false,
                name: "Option__is_some".into(), generics: vec![],
                params: vec![("self".into(), self_ty.clone())], ret_type: TypeExpr::Bool,
                effects: vec!["no_alloc".into()], pre_conds: vec![], post_conds: vec![],
                stmts: vec![Stmt::Match {
                    expr: Expr::Unary { op: "*", operand: Box::new(Expr::Ident("self".into())) },
                    arms: vec![
                        MatchArm { pat: Pattern::Variant { enum_name: Some("Option".into()), variant: "Some".into(), bindings: vec!["_".into()], field_bindings: vec![] }, guard: None, body: vec![Stmt::Return(Some(Expr::Bool(true)))] },
                        MatchArm { pat: Pattern::Variant { enum_name: Some("Option".into()), variant: "None".into(), bindings: vec![], field_bindings: vec![] }, guard: None, body: vec![Stmt::Return(Some(Expr::Bool(false)))] },
                    ],
                }],
            },
            FnDecl {
                is_pub: true, is_pure: false, is_async: false, is_no_mangle: false, is_export_c: false, is_test: false,
                name: "Option__is_none".into(), generics: vec![],
                params: vec![("self".into(), self_ty.clone())], ret_type: TypeExpr::Bool,
                effects: vec!["no_alloc".into()], pre_conds: vec![], post_conds: vec![],
                stmts: vec![Stmt::Match {
                    expr: Expr::Unary { op: "*", operand: Box::new(Expr::Ident("self".into())) },
                    arms: vec![
                        MatchArm { pat: Pattern::Variant { enum_name: Some("Option".into()), variant: "Some".into(), bindings: vec!["_".into()], field_bindings: vec![] }, guard: None, body: vec![Stmt::Return(Some(Expr::Bool(false)))] },
                        MatchArm { pat: Pattern::Variant { enum_name: Some("Option".into()), variant: "None".into(), bindings: vec![], field_bindings: vec![] }, guard: None, body: vec![Stmt::Return(Some(Expr::Bool(true)))] },
                    ],
                }],
            },
            FnDecl {
                is_pub: true, is_pure: false, is_async: false, is_no_mangle: false, is_export_c: false, is_test: false,
                name: "Option__unwrap_or".into(), generics: vec![],
                params: vec![("self".into(), self_ty), ("default".into(), TypeExpr::Named("T".into()))], ret_type: TypeExpr::Named("T".into()),
                effects: vec!["no_alloc".into()], pre_conds: vec![], post_conds: vec![],
                stmts: vec![Stmt::Match {
                    expr: Expr::Unary { op: "*", operand: Box::new(Expr::Ident("self".into())) },
                    arms: vec![
                        MatchArm { pat: Pattern::Variant { enum_name: Some("Option".into()), variant: "Some".into(), bindings: vec!["v".into()], field_bindings: vec![] }, guard: None, body: vec![Stmt::Return(Some(Expr::Ident("v".into())))] },
                        MatchArm { pat: Pattern::Variant { enum_name: Some("Option".into()), variant: "None".into(), bindings: vec![], field_bindings: vec![] }, guard: None, body: vec![Stmt::Return(Some(Expr::Ident("default".into())))] },
                    ],
                }],
            },
        ],
    }
}

fn prelude_result_enum() -> EnumDecl {
    EnumDecl {
        is_pub: true,
        name: "Result".into(),
        generics: vec![
            GenericParam::Type { name: "T".into(), bounds: vec![] },
            GenericParam::Type { name: "E".into(), bounds: vec![] },
        ],
        variants: vec![
            EnumVariantDecl { name: "Ok".into(), payload: VariantPayload::Tuple(vec![TypeExpr::Named("T".into())]), value: None },
            EnumVariantDecl { name: "Err".into(), payload: VariantPayload::Tuple(vec![TypeExpr::Named("E".into())]), value: None },
        ],
    }
}

fn prelude_result_impl() -> ImplDecl {
    let self_ty = TypeExpr::Ptr(Box::new(TypeExpr::Named("Result".into())));
    ImplDecl {
        generics: vec![
            GenericParam::Type { name: "T".into(), bounds: vec![] },
            GenericParam::Type { name: "E".into(), bounds: vec![] },
        ],
        trait_name: None,
        target: "Result".into(),
        target_args: vec![TypeExpr::Named("T".into()), TypeExpr::Named("E".into())],
        methods: vec![
            FnDecl {
                is_pub: true, is_pure: false, is_async: false, is_no_mangle: false, is_export_c: false, is_test: false,
                name: "Result__is_ok".into(), generics: vec![],
                params: vec![("self".into(), self_ty.clone())], ret_type: TypeExpr::Bool,
                effects: vec!["no_alloc".into()], pre_conds: vec![], post_conds: vec![],
                stmts: vec![Stmt::Match {
                    expr: Expr::Unary { op: "*", operand: Box::new(Expr::Ident("self".into())) },
                    arms: vec![
                        MatchArm { pat: Pattern::Variant { enum_name: Some("Result".into()), variant: "Ok".into(), bindings: vec!["_".into()], field_bindings: vec![] }, guard: None, body: vec![Stmt::Return(Some(Expr::Bool(true)))] },
                        MatchArm { pat: Pattern::Variant { enum_name: Some("Result".into()), variant: "Err".into(), bindings: vec!["_".into()], field_bindings: vec![] }, guard: None, body: vec![Stmt::Return(Some(Expr::Bool(false)))] },
                    ],
                }],
            },
            FnDecl {
                is_pub: true, is_pure: false, is_async: false, is_no_mangle: false, is_export_c: false, is_test: false,
                name: "Result__is_err".into(), generics: vec![],
                params: vec![("self".into(), self_ty.clone())], ret_type: TypeExpr::Bool,
                effects: vec!["no_alloc".into()], pre_conds: vec![], post_conds: vec![],
                stmts: vec![Stmt::Match {
                    expr: Expr::Unary { op: "*", operand: Box::new(Expr::Ident("self".into())) },
                    arms: vec![
                        MatchArm { pat: Pattern::Variant { enum_name: Some("Result".into()), variant: "Ok".into(), bindings: vec!["_".into()], field_bindings: vec![] }, guard: None, body: vec![Stmt::Return(Some(Expr::Bool(false)))] },
                        MatchArm { pat: Pattern::Variant { enum_name: Some("Result".into()), variant: "Err".into(), bindings: vec!["_".into()], field_bindings: vec![] }, guard: None, body: vec![Stmt::Return(Some(Expr::Bool(true)))] },
                    ],
                }],
            },
            FnDecl {
                is_pub: true, is_pure: false, is_async: false, is_no_mangle: false, is_export_c: false, is_test: false,
                name: "Result__unwrap_or".into(), generics: vec![],
                params: vec![("self".into(), self_ty), ("default".into(), TypeExpr::Named("T".into()))], ret_type: TypeExpr::Named("T".into()),
                effects: vec!["no_alloc".into()], pre_conds: vec![], post_conds: vec![],
                stmts: vec![Stmt::Match {
                    expr: Expr::Unary { op: "*", operand: Box::new(Expr::Ident("self".into())) },
                    arms: vec![
                        MatchArm { pat: Pattern::Variant { enum_name: Some("Result".into()), variant: "Ok".into(), bindings: vec!["v".into()], field_bindings: vec![] }, guard: None, body: vec![Stmt::Return(Some(Expr::Ident("v".into())))] },
                        MatchArm { pat: Pattern::Variant { enum_name: Some("Result".into()), variant: "Err".into(), bindings: vec!["_".into()], field_bindings: vec![] }, guard: None, body: vec![Stmt::Return(Some(Expr::Ident("default".into())))] },
                    ],
                }],
            },
        ],
    }
}

fn load_std_source(mod_name: &str) -> Option<Program> {
    static STD_AST_CACHE: OnceLock<Mutex<HashMap<String, Option<Program>>>> = OnceLock::new();
    let cache = STD_AST_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(cached) = guard.get(mod_name) {
            return cached.clone();
        }
    }
    let parsed = resolve_std_module(mod_name)
        .and_then(|p| fs::read_to_string(&p).ok())
        .map(|src| parse_source(&src).0);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(mod_name.to_string(), parsed.clone());
    }
    parsed
}

fn load_json_derive_helpers() -> Program {
    static JSON_DERIVE_CACHE: OnceLock<Program> = OnceLock::new();
    JSON_DERIVE_CACHE
        .get_or_init(|| {
            let (helpers, h_diags) = parse_source(json_derive_helpers_source());
            debug_assert!(
                h_diags.iter().all(|d| d.severity != "error"),
                "json_derive_helpers_source parse errors: {:?}",
                h_diags
            );
            helpers
        })
        .clone()
}

#[allow(dead_code)]
fn program_mentions_type_or_json(program: &Program, names: &[&str]) -> bool {
    fn ty_hits(t: &TypeExpr, names: &[&str]) -> bool {
        match t {
            TypeExpr::Named(n) | TypeExpr::Generic { name: n, .. } => {
                if names.contains(&n.as_str()) { return true; }
                match t {
                    TypeExpr::Generic { args, .. } => args.iter().any(|a| ty_hits(a, names)),
                    _ => false,
                }
            }
            TypeExpr::Ptr(i) => ty_hits(i, names),
            TypeExpr::Slice { elem, .. } | TypeExpr::Array { elem, .. } | TypeExpr::Matrix { elem, .. } => ty_hits(elem, names),
            TypeExpr::FnPtr { params, ret } => params.iter().any(|p| ty_hits(p, names)) || ty_hits(ret, names),
            _ => false,
        }
    }
    fn expr_hits(e: &Expr, names: &[&str]) -> bool {
        match e {
            Expr::Call { callee, type_args, args } => {
                names.iter().any(|n| callee.starts_with(&format!("{}__", n)))
                    || type_args.iter().any(|t| ty_hits(t, names))
                    || args.iter().any(|(_, a)| expr_hits(a, names))
            }
            Expr::StructLit { name, type_args, fields } => {
                names.contains(&name.as_str())
                    || type_args.iter().any(|t| ty_hits(t, names))
                    || fields.iter().any(|(_, v)| expr_hits(v, names))
            }
            Expr::EnumLit { type_args, tuple_args, struct_fields, .. } => {
                type_args.iter().any(|t| ty_hits(t, names))
                    || tuple_args.iter().any(|a| expr_hits(a, names))
                    || struct_fields.iter().any(|(_, v)| expr_hits(v, names))
            }
            Expr::MethodCall { receiver, args, .. } => {
                expr_hits(receiver, names) || args.iter().any(|(_, a)| expr_hits(a, names))
            }
            Expr::Binary { lhs, rhs, .. } => expr_hits(lhs, names) || expr_hits(rhs, names),
            Expr::Unary { operand, .. } | Expr::Try(operand) | Expr::Await(operand) | Expr::Field { base: operand, .. } => {
                expr_hits(operand, names)
            }
            Expr::Cast { expr: i, ty } => expr_hits(i, names) || ty_hits(ty, names),
            Expr::SizeOf(ty) => ty_hits(ty, names),
            Expr::Index { base, index } => expr_hits(base, names) || expr_hits(index, names),
            Expr::Slice { base, start, end } => {
                expr_hits(base, names)
                    || start.as_ref().map(|x| expr_hits(x, names)).unwrap_or(false)
                    || end.as_ref().map(|x| expr_hits(x, names)).unwrap_or(false)
            }
            Expr::MultiIndex { base, row, col } => expr_hits(base, names) || expr_hits(row, names) || expr_hits(col, names),
            Expr::ArrayLit(is) => is.iter().any(|i| expr_hits(i, names)),
            Expr::ArrayRepeat { value, .. } => expr_hits(value, names),
            Expr::Match { expr, arms } => expr_hits(expr, names) || arms.iter().any(|a| stmts_hit(&a.body, names)),
            Expr::Closure { body, params, ret_type } => {
                params.iter().any(|(_, t)| t.as_ref().map(|x| ty_hits(x, names)).unwrap_or(false))
                    || ret_type.as_ref().map(|x| ty_hits(x, names)).unwrap_or(false)
                    || stmts_hit(body, names)
            }
            _ => false,
        }
    }
    fn stmts_hit(stmts: &[Stmt], names: &[&str]) -> bool {
        stmts.iter().any(|s| match s {
            Stmt::Let { ty, value, .. } => ty.as_ref().map(|t| ty_hits(t, names)).unwrap_or(false) || expr_hits(value, names),
            Stmt::Assign { target, value, .. } => expr_hits(target, names) || expr_hits(value, names),
            Stmt::Expr(e) | Stmt::Return(Some(e)) => expr_hits(e, names),
            Stmt::If { cond, then_body, else_body } => expr_hits(cond, names) || stmts_hit(then_body, names) || stmts_hit(else_body, names),
            Stmt::While { cond, body } => expr_hits(cond, names) || stmts_hit(body, names),
            Stmt::For { start, end, body, .. } => expr_hits(start, names) || expr_hits(end, names) || stmts_hit(body, names),
            Stmt::Loop { body } | Stmt::Unsafe(body) => stmts_hit(body, names),
            Stmt::Arena { size_bytes, body, .. } => expr_hits(size_bytes, names) || stmts_hit(body, names),
            Stmt::Match { expr, arms } => expr_hits(expr, names) || arms.iter().any(|a| stmts_hit(&a.body, names)),
            _ => false,
        })
    }
    program.structs.iter().any(|s| s.fields.iter().any(|f| ty_hits(&f.ty, names)))
        || program.enums.iter().any(|e| {
            e.variants.iter().any(|v| match &v.payload {
                VariantPayload::Tuple(ts) => ts.iter().any(|t| ty_hits(t, names)),
                VariantPayload::Struct(fs) => fs.iter().any(|f| ty_hits(&f.ty, names)),
                VariantPayload::Unit => false,
            })
        })
        || program.all_functions().iter().any(|f| {
            ty_hits(&f.ret_type, names)
                || f.params.iter().any(|(_, t)| ty_hits(t, names))
                || stmts_hit(&f.stmts, names)
        })
}

fn collect_free_vars(stmts: &[Stmt], bound: &HashSet<String>, outer: &HashMap<String, TypeExpr>, out: &mut Vec<(String, TypeExpr)>, seen: &mut HashSet<String>) {
    fn walk_expr(e: &Expr, bound: &HashSet<String>, outer: &HashMap<String, TypeExpr>, out: &mut Vec<(String, TypeExpr)>, seen: &mut HashSet<String>) {
        match e {
            Expr::Ident(n) => {
                if !bound.contains(n) && outer.contains_key(n) && seen.insert(n.clone()) {
                    out.push((n.clone(), outer[n].clone()));
                }
            }
            Expr::Binary { lhs, rhs, .. } => {
                walk_expr(lhs, bound, outer, out, seen);
                walk_expr(rhs, bound, outer, out, seen);
            }
            Expr::Unary { operand, .. } | Expr::Cast { expr: operand, .. } | Expr::Try(operand) | Expr::Await(operand) | Expr::Field { base: operand, .. } => {
                walk_expr(operand, bound, outer, out, seen);
            }
            Expr::Call { args, .. } => {
                for (_, a) in args { walk_expr(a, bound, outer, out, seen); }
            }
            Expr::MethodCall { receiver, args, .. } => {
                walk_expr(receiver, bound, outer, out, seen);
                for (_, a) in args { walk_expr(a, bound, outer, out, seen); }
            }
            Expr::Index { base, index } => {
                walk_expr(base, bound, outer, out, seen);
                walk_expr(index, bound, outer, out, seen);
            }
            Expr::Slice { base, start, end } => {
                walk_expr(base, bound, outer, out, seen);
                if let Some(s) = start { walk_expr(s, bound, outer, out, seen); }
                if let Some(x) = end { walk_expr(x, bound, outer, out, seen); }
            }
            Expr::StructLit { fields, .. } => {
                for (_, v) in fields { walk_expr(v, bound, outer, out, seen); }
            }
            Expr::EnumLit { tuple_args, struct_fields, .. } => {
                for a in tuple_args { walk_expr(a, bound, outer, out, seen); }
                for (_, v) in struct_fields { walk_expr(v, bound, outer, out, seen); }
            }
            Expr::ArrayLit(items) => {
                for i in items { walk_expr(i, bound, outer, out, seen); }
            }
            Expr::ArrayRepeat { value, .. } => walk_expr(value, bound, outer, out, seen),
            Expr::Match { expr, arms } => {
                walk_expr(expr, bound, outer, out, seen);
                for a in arms {
                    let mut inner_b = bound.clone();
                    match &a.pat {
                        Pattern::Binding(b) => { inner_b.insert(b.clone()); }
                        Pattern::Variant { bindings, field_bindings, .. } => {
                            for b in bindings { inner_b.insert(b.clone()); }
                            for (_, b) in field_bindings { inner_b.insert(b.clone()); }
                        }
                        _ => {}
                    }
                    if let Some(ref g) = a.guard { walk_expr(g, &inner_b, outer, out, seen); }
                    collect_free_vars(&a.body, &inner_b, outer, out, seen);
                }
            }
            _ => {}
        }
    }
    let mut local_bound = bound.clone();
    for s in stmts {
        match s {
            Stmt::Let { name, value, .. } => {
                walk_expr(value, &local_bound, outer, out, seen);
                local_bound.insert(name.clone());
            }
            Stmt::Assign { target, value, .. } => {
                walk_expr(target, &local_bound, outer, out, seen);
                walk_expr(value, &local_bound, outer, out, seen);
            }
            Stmt::Expr(e) | Stmt::Return(Some(e)) => walk_expr(e, &local_bound, outer, out, seen),
            Stmt::If { cond, then_body, else_body } => {
                walk_expr(cond, &local_bound, outer, out, seen);
                collect_free_vars(then_body, &local_bound, outer, out, seen);
                collect_free_vars(else_body, &local_bound, outer, out, seen);
            }
            Stmt::While { cond, body } => {
                walk_expr(cond, &local_bound, outer, out, seen);
                collect_free_vars(body, &local_bound, outer, out, seen);
            }
            Stmt::For { var, start, end, body } => {
                walk_expr(start, &local_bound, outer, out, seen);
                walk_expr(end, &local_bound, outer, out, seen);
                let mut b2 = local_bound.clone();
                b2.insert(var.clone());
                collect_free_vars(body, &b2, outer, out, seen);
            }
            Stmt::Loop { body } | Stmt::Unsafe(body) => collect_free_vars(body, &local_bound, outer, out, seen),
            Stmt::Arena { size_bytes, body, .. } => {
                walk_expr(size_bytes, &local_bound, outer, out, seen);
                collect_free_vars(body, &local_bound, outer, out, seen);
            }
            Stmt::Match { expr, arms } => {
                walk_expr(expr, &local_bound, outer, out, seen);
                for a in arms {
                    let mut inner_b = local_bound.clone();
                    match &a.pat {
                        Pattern::Binding(b) => { inner_b.insert(b.clone()); }
                        Pattern::Variant { bindings, field_bindings, .. } => {
                            for b in bindings { inner_b.insert(b.clone()); }
                            for (_, b) in field_bindings { inner_b.insert(b.clone()); }
                        }
                        _ => {}
                    }
                    if let Some(ref g) = a.guard { walk_expr(g, &inner_b, outer, out, seen); }
                    collect_free_vars(&a.body, &inner_b, outer, out, seen);
                }
            }
            _ => {}
        }
    }
}

fn rewrite_captured_stmts(stmts: &[Stmt], captured: &HashSet<String>, bound: &HashSet<String>) -> Vec<Stmt> {
    fn rw_expr(e: &Expr, cap: &HashSet<String>, bound: &HashSet<String>) -> Expr {
        match e {
            Expr::Ident(n) if cap.contains(n) && !bound.contains(n) => {
                Expr::Field { base: Box::new(Expr::Ident("self".into())), field: n.clone() }
            }
            Expr::Binary { op, lhs, rhs } => Expr::Binary { op, lhs: Box::new(rw_expr(lhs, cap, bound)), rhs: Box::new(rw_expr(rhs, cap, bound)) },
            Expr::Unary { op, operand } => Expr::Unary { op, operand: Box::new(rw_expr(operand, cap, bound)) },
            Expr::Cast { expr, ty } => Expr::Cast { expr: Box::new(rw_expr(expr, cap, bound)), ty: ty.clone() },
            Expr::Try(i) => Expr::Try(Box::new(rw_expr(i, cap, bound))),
            Expr::Await(i) => Expr::Await(Box::new(rw_expr(i, cap, bound))),
            Expr::Field { base, field } => Expr::Field { base: Box::new(rw_expr(base, cap, bound)), field: field.clone() },
            Expr::Index { base, index } => Expr::Index { base: Box::new(rw_expr(base, cap, bound)), index: Box::new(rw_expr(index, cap, bound)) },
            Expr::Call { callee, type_args, args } => Expr::Call {
                callee: callee.clone(),
                type_args: type_args.clone(),
                args: args.iter().map(|(l, a)| (l.clone(), rw_expr(a, cap, bound))).collect(),
            },
            Expr::MethodCall { receiver, method, args } => Expr::MethodCall {
                receiver: Box::new(rw_expr(receiver, cap, bound)),
                method: method.clone(),
                args: args.iter().map(|(l, a)| (l.clone(), rw_expr(a, cap, bound))).collect(),
            },
            _ => e.clone(),
        }
    }
    let mut lb = bound.clone();
    let mut out = Vec::new();
    for s in stmts {
        match s {
            Stmt::Let { name, is_mut, ty, value } => {
                let nv = rw_expr(value, captured, &lb);
                lb.insert(name.clone());
                out.push(Stmt::Let { name: name.clone(), is_mut: *is_mut, ty: ty.clone(), value: nv });
            }
            Stmt::Assign { target, op, value } => out.push(Stmt::Assign {
                target: rw_expr(target, captured, &lb),
                op,
                value: rw_expr(value, captured, &lb),
            }),
            Stmt::Expr(e) => out.push(Stmt::Expr(rw_expr(e, captured, &lb))),
            Stmt::Return(Some(e)) => out.push(Stmt::Return(Some(rw_expr(e, captured, &lb)))),
            Stmt::If { cond, then_body, else_body } => out.push(Stmt::If {
                cond: rw_expr(cond, captured, &lb),
                then_body: rewrite_captured_stmts(then_body, captured, &lb),
                else_body: rewrite_captured_stmts(else_body, captured, &lb),
            }),
            Stmt::While { cond, body } => out.push(Stmt::While {
                cond: rw_expr(cond, captured, &lb),
                body: rewrite_captured_stmts(body, captured, &lb),
            }),
            Stmt::For { var, start, end, body } => {
                let mut b2 = lb.clone();
                b2.insert(var.clone());
                out.push(Stmt::For {
                    var: var.clone(),
                    start: rw_expr(start, captured, &lb),
                    end: rw_expr(end, captured, &lb),
                    body: rewrite_captured_stmts(body, captured, &b2),
                });
            }
            Stmt::Loop { body } => out.push(Stmt::Loop { body: rewrite_captured_stmts(body, captured, &lb) }),
            Stmt::Unsafe(body) => out.push(Stmt::Unsafe(rewrite_captured_stmts(body, captured, &lb))),
            other => out.push(other.clone()),
        }
    }
    out
}

struct AstMono {
    generic_structs: HashMap<String, StructDecl>,
    generic_enums: HashMap<String, EnumDecl>,
    generic_fns: HashMap<String, FnDecl>,
    generic_impls: Vec<ImplDecl>,
    trait_impls: Vec<(String, String)>,

    concrete_structs: Vec<StructDecl>,
    concrete_struct_map: HashMap<String, StructDecl>,
    concrete_enums: Vec<EnumDecl>,
    concrete_enum_map: HashMap<String, EnumDecl>,
    concrete_fns: Vec<FnDecl>,
    concrete_fn_sigs: HashMap<String, (Vec<(String, TypeExpr)>, TypeExpr)>,

    fn_module: HashMap<String, String>,
    item_origins: HashMap<String, (String, bool)>,
    field_origins: HashMap<(String, String), (String, bool)>,
    cur_module: String,

    emitted_structs: HashSet<String>,
    emitted_enums: HashSet<String>,
    emitted_fns: HashSet<String>,
    instantiated_origin: HashMap<String, (String, Vec<TypeExpr>)>,
    pending_impl_methods: HashSet<String>,
    next_closure_id: usize,
    errors: Vec<MonomorphError>,
}

impl AstMono {
    fn new(program: &Program) -> Self {
        let mut generic_structs = HashMap::new();
        let mut concrete_structs = Vec::new();
        let mut concrete_struct_map = HashMap::new();
        let mut emitted_structs = HashSet::new();

        for s in &program.structs {
            if !s.generics.is_empty() {
                generic_structs.insert(s.name.clone(), s.clone());
            } else {
                concrete_structs.push(s.clone());
                concrete_struct_map.insert(s.name.clone(), s.clone());
                emitted_structs.insert(s.name.clone());
            }
        }

        let mut generic_enums = HashMap::new();
        let mut concrete_enums = Vec::new();
        let mut concrete_enum_map = HashMap::new();
        let mut emitted_enums = HashSet::new();

        for e in &program.enums {
            if !e.generics.is_empty() {
                generic_enums.insert(e.name.clone(), e.clone());
            } else {
                concrete_enums.push(e.clone());
                concrete_enum_map.insert(e.name.clone(), e.clone());
                emitted_enums.insert(e.name.clone());
            }
        }
        generic_enums.entry("Option".into()).or_insert_with(prelude_option_enum);
        generic_enums.entry("Result".into()).or_insert_with(prelude_result_enum);

        let mut generic_fns = HashMap::new();
        let mut concrete_fns = Vec::new();
        let mut concrete_fn_sigs = HashMap::new();
        let mut emitted_fns = HashSet::new();

        for f in &program.functions {
            if !f.generics.is_empty() {
                generic_fns.insert(f.name.clone(), f.clone());
            } else {
                concrete_fns.push(f.clone());
                concrete_fn_sigs.insert(f.name.clone(), (f.params.clone(), f.ret_type.clone()));
                emitted_fns.insert(f.name.clone());
            }
        }

        let mut generic_impls = vec![prelude_option_impl(), prelude_result_impl()];
        let mut trait_impls = Vec::new();

        for imp in &program.impls {
            if let Some(ref tr) = imp.trait_name {
                trait_impls.push((tr.clone(), imp.target.clone()));
            }
            if !imp.generics.is_empty() || generic_structs.contains_key(&imp.target) || generic_enums.contains_key(&imp.target) {
                generic_impls.push(imp.clone());
            } else {
                for m in &imp.methods {
                    if !m.generics.is_empty() {
                        generic_fns.insert(m.name.clone(), m.clone());
                    } else {
                        concrete_fns.push(m.clone());
                        concrete_fn_sigs.insert(m.name.clone(), (m.params.clone(), m.ret_type.clone()));
                        emitted_fns.insert(m.name.clone());
                    }
                }
            }
        }

        Self {
            generic_structs,
            generic_enums,
            generic_fns,
            generic_impls,
            trait_impls,
            concrete_structs,
            concrete_struct_map,
            concrete_enums,
            concrete_enum_map,
            concrete_fns,
            concrete_fn_sigs,
            fn_module: program.fn_module.clone(),
            item_origins: program.item_origins.clone(),
            field_origins: program.field_origins.clone(),
            cur_module: "root".into(),
            emitted_structs,
            emitted_enums,
            emitted_fns,
            instantiated_origin: HashMap::new(),
            pending_impl_methods: HashSet::new(),
            next_closure_id: 0,
            errors: Vec::new(),
        }
    }

    fn err(&mut self, code: &'static str, symbol: &str, msg: String) {
        self.errors.push(MonomorphError { code, severity: "error", stage: "monomorph", symbol: symbol.into(), message: msg });
    }

    fn satisfies_trait(&self, ty: &TypeExpr, trait_name: &str) -> bool {
        let is_num = ty.is_int() || ty.is_float();
        let is_prim = is_num || matches!(ty, TypeExpr::Bool | TypeExpr::Ptr(_) | TypeExpr::StrSlice);
        match trait_name {
            "Copy" | "Clone" | "Eq" | "Debug" | "Display" if is_prim => return true,
            "Ord" if is_num || *ty == TypeExpr::Bool => return true,
            "Hash" if ty.is_int() || *ty == TypeExpr::Bool => return true,
            _ => {}
        }
        let target_name = match ty {
            TypeExpr::Named(n) => self.instantiated_origin.get(n).map(|(b, _)| b.as_str()).unwrap_or(n.as_str()),
            TypeExpr::Generic { name, .. } => name.as_str(),
            _ => return false,
        };
        self.trait_impls.iter().any(|(tr, tgt)| tr == trait_name && tgt == target_name)
    }

    fn check_bounds(&mut self, owner: &str, params: &[GenericParam], args: &[TypeExpr]) {
        if params.len() != args.len() {
            self.err("E0312", owner, format!("`{}` expects {} generic arg(s), got {}", owner, params.len(), args.len()));
            return;
        }
        for (p, a) in params.iter().zip(args.iter()) {
            match p {
                GenericParam::Type { name, bounds } => {
                    for b in bounds {
                        if !self.satisfies_trait(a, b) {
                            self.err("E0311", owner, format!("Type `{}` does not satisfy trait bound `{}` for generic parameter `{}`", a.to_fef9(), b, name));
                        }
                    }
                }
                GenericParam::Const { name, .. } => {
                    if !matches!(a, TypeExpr::ConstInt(_)) {
                        self.err("E0312", owner, format!("Const generic parameter `{}` expects an integer constant, found `{}`", name, a.to_fef9()));
                    }
                }
            }
        }
    }

    fn build_maps(params: &[GenericParam], args: &[TypeExpr]) -> (HashMap<String, TypeExpr>, HashMap<String, usize>) {
        let mut tmap = HashMap::new();
        let mut cmap = HashMap::new();
        for (p, a) in params.iter().zip(args.iter()) {
            match p {
                GenericParam::Type { name, .. } => { tmap.insert(name.clone(), a.clone()); }
                GenericParam::Const { name, .. } => { if let TypeExpr::ConstInt(n) = a { cmap.insert(name.clone(), *n); } }
            }
        }
        (tmap, cmap)
    }

    fn sub_type(&mut self, ty: &TypeExpr, tmap: &HashMap<String, TypeExpr>, cmap: &HashMap<String, usize>, depth: usize) -> TypeExpr {
        if depth > MAX_MONO_DEPTH {
            self.err("E0313", "<type>", "Infinite or overly deep recursive generic instantiation".into());
            return TypeExpr::I64;
        }
        match ty {
            TypeExpr::Named(n) => tmap.get(n).cloned().unwrap_or_else(|| ty.clone()),
            TypeExpr::Ptr(inner) => TypeExpr::Ptr(Box::new(self.sub_type(inner, tmap, cmap, depth))),
            TypeExpr::Slice { elem, is_mut } => TypeExpr::Slice { elem: Box::new(self.sub_type(elem, tmap, cmap, depth)), is_mut: *is_mut },
            TypeExpr::FnPtr { params, ret } => TypeExpr::FnPtr {
                params: params.iter().map(|p| self.sub_type(p, tmap, cmap, depth)).collect(),
                ret: Box::new(self.sub_type(ret, tmap, cmap, depth)),
            },
            TypeExpr::Array { elem, len, len_const } => {
                let new_len = len_const.as_ref().and_then(|c| cmap.get(c).copied()).unwrap_or(*len);
                let new_lc = if len_const.as_ref().map(|c| cmap.contains_key(c)).unwrap_or(false) { None } else { len_const.clone() };
                TypeExpr::Array { elem: Box::new(self.sub_type(elem, tmap, cmap, depth)), len: new_len, len_const: new_lc }
            }
            TypeExpr::Matrix { elem, rows, cols, rows_const, cols_const, col_major } => {
                let nr = rows_const.as_ref().and_then(|c| cmap.get(c).copied()).unwrap_or(*rows);
                let nc = cols_const.as_ref().and_then(|c| cmap.get(c).copied()).unwrap_or(*cols);
                TypeExpr::Matrix {
                    elem: Box::new(self.sub_type(elem, tmap, cmap, depth)),
                    rows: nr, cols: nc,
                    rows_const: if rows_const.as_ref().map(|c| cmap.contains_key(c)).unwrap_or(false) { None } else { rows_const.clone() },
                    cols_const: if cols_const.as_ref().map(|c| cmap.contains_key(c)).unwrap_or(false) { None } else { cols_const.clone() },
                    col_major: *col_major,
                }
            }
            TypeExpr::Generic { name, args } => {
                let resolved_args: Vec<TypeExpr> = args.iter().map(|a| self.sub_type(a, tmap, cmap, depth)).collect();
                if self.generic_structs.contains_key(name) {
                    TypeExpr::Named(self.instantiate_struct(name, &resolved_args, depth + 1))
                } else if self.generic_enums.contains_key(name) {
                    TypeExpr::Named(self.instantiate_enum(name, &resolved_args, depth + 1))
                } else {
                    self.err("E0312", name, format!("Unknown generic type `{}`", name));
                    TypeExpr::Named(name.clone())
                }
            }
            _ => ty.clone(),
        }
    }

    fn instantiate_struct(&mut self, name: &str, args: &[TypeExpr], depth: usize) -> String {
        if depth > MAX_MONO_DEPTH {
            self.err("E0313", name, format!("Recursive generic struct instantiation limit exceeded for `{}`", name));
            return mangle_name(name, args);
        }
        let Some(tmpl) = self.generic_structs.get(name).cloned() else { return name.to_string(); };
        self.check_bounds(name, &tmpl.generics, args);
        if tmpl.generics.len() != args.len() { return mangle_name(name, args); }
        let mangled = mangle_name(name, args);
        if !self.emitted_structs.insert(mangled.clone()) { return mangled; }
        self.instantiated_origin.insert(mangled.clone(), (name.to_string(), args.to_vec()));
        let (tmap, cmap) = Self::build_maps(&tmpl.generics, args);
        let fields = tmpl.fields.iter().map(|f| StructFieldDecl { is_pub: f.is_pub, name: f.name.clone(), ty: self.sub_type(&f.ty, &tmap, &cmap, depth) }).collect();
        let decl = StructDecl { is_pub: tmpl.is_pub, is_packed: tmpl.is_packed, is_repr_c: tmpl.is_repr_c, is_json: tmpl.is_json, name: mangled.clone(), generics: Vec::new(), fields };
        self.concrete_struct_map.insert(mangled.clone(), decl.clone());
        self.concrete_structs.push(decl);
        mangled
    }

    fn instantiate_enum(&mut self, name: &str, args: &[TypeExpr], depth: usize) -> String {
        if depth > MAX_MONO_DEPTH {
            self.err("E0313", name, format!("Recursive generic enum instantiation limit exceeded for `{}`", name));
            return mangle_name(name, args);
        }
        let Some(tmpl) = self.generic_enums.get(name).cloned() else { return name.to_string(); };
        self.check_bounds(name, &tmpl.generics, args);
        if tmpl.generics.len() != args.len() { return mangle_name(name, args); }
        let mangled = mangle_name(name, args);
        if !self.emitted_enums.insert(mangled.clone()) { return mangled; }
        self.instantiated_origin.insert(mangled.clone(), (name.to_string(), args.to_vec()));
        let (tmap, cmap) = Self::build_maps(&tmpl.generics, args);
        let variants = tmpl.variants.iter().map(|v| EnumVariantDecl {
            name: v.name.clone(),
            payload: match &v.payload {
                VariantPayload::Unit => VariantPayload::Unit,
                VariantPayload::Tuple(ts) => VariantPayload::Tuple(ts.iter().map(|t| self.sub_type(t, &tmap, &cmap, depth)).collect()),
                VariantPayload::Struct(fs) => VariantPayload::Struct(fs.iter().map(|f| StructFieldDecl { is_pub: f.is_pub, name: f.name.clone(), ty: self.sub_type(&f.ty, &tmap, &cmap, depth) }).collect()),
            },
            value: v.value,
        }).collect();
        let decl = EnumDecl { is_pub: tmpl.is_pub, name: mangled.clone(), generics: Vec::new(), variants };
        self.concrete_enum_map.insert(mangled.clone(), decl.clone());
        self.concrete_enums.push(decl);
        mangled
    }

    fn instantiate_fn(&mut self, name: &str, args: &[TypeExpr], depth: usize) -> String {
        if depth > MAX_MONO_DEPTH {
            self.err("E0313", name, format!("Recursive generic function instantiation limit exceeded for `{}`", name));
            return mangle_name(name, args);
        }
        let Some(tmpl) = self.generic_fns.get(name).cloned() else { return name.to_string(); };
        self.check_bounds(name, &tmpl.generics, args);
        if tmpl.generics.len() != args.len() { return mangle_name(name, args); }
        let mangled = mangle_name(name, args);
        if !self.emitted_fns.insert(mangled.clone()) { return mangled; }
        let (tmap, cmap) = Self::build_maps(&tmpl.generics, args);
        let specialized = self.specialize_fn_decl(&tmpl, &mangled, &tmap, &cmap, depth);
        self.fn_module.insert(mangled.clone(), self.cur_module.clone());
        self.concrete_fn_sigs.insert(mangled.clone(), (specialized.params.clone(), specialized.ret_type.clone()));
        self.concrete_fns.push(specialized);
        mangled
    }

    fn instantiate_impl_method(&mut self, concrete_type: &str, method: &str, depth: usize) -> Option<String> {
        let mangled = format!("{}__{}", concrete_type, method);
        if self.emitted_fns.contains(&mangled) || self.pending_impl_methods.contains(&mangled) {
            return Some(mangled);
        }
        let (base_name, concrete_args) = self.instantiated_origin.get(concrete_type)?.clone();
        let target_full_name = format!("{}__{}", base_name, method);
        let mut found: Option<(ImplDecl, FnDecl)> = None;
        for imp in &self.generic_impls {
            if imp.target == base_name {
                if let Some(m) = imp.methods.iter().find(|m| m.name == target_full_name) {
                    found = Some((imp.clone(), m.clone()));
                    break;
                }
            }
        }
        let (imp, m) = found?;
        self.pending_impl_methods.insert(mangled.clone());
        let (mut tmap, cmap) = Self::build_maps(&imp.generics, &concrete_args);
        tmap.entry("Self".into()).or_insert_with(|| TypeExpr::Named(concrete_type.to_string()));
        tmap.entry(base_name.clone()).or_insert_with(|| TypeExpr::Named(concrete_type.to_string()));
        let mut specialized = self.specialize_fn_decl(&m, &mangled, &tmap, &cmap, depth + 1);
        if let Some((pname, pty)) = specialized.params.first_mut() {
            if pname == "self" && pty.is_ptr() {
                *pty = TypeExpr::Ptr(Box::new(TypeExpr::Named(concrete_type.to_string())));
            }
        }
        self.emitted_fns.insert(mangled.clone());
        let owner_mod = self.fn_module.get(&target_full_name).cloned().unwrap_or_else(|| "std".into());
        self.fn_module.insert(mangled.clone(), owner_mod);
        self.concrete_fn_sigs.insert(mangled.clone(), (specialized.params.clone(), specialized.ret_type.clone()));
        self.concrete_fns.push(specialized);
        Some(mangled)
    }

    fn instantiate_generic_builtin(&mut self, callee: &str, type_args: &[TypeExpr], depth: usize) -> Option<(String, TypeExpr)> {
        let t0 = type_args.first()?;
        let m0 = mangle_type(t0);
        match callee {
            "ptr_read" => {
                let name = format!("ptr_read__{}", m0);
                self.concrete_fn_sigs.insert(name.clone(), (vec![("p".into(), TypeExpr::Ptr(Box::new(TypeExpr::U8))), ("idx".into(), TypeExpr::I64)], t0.clone()));
                Some((name, t0.clone()))
            }
            "ptr_write" => {
                let name = format!("ptr_write__{}", m0);
                self.concrete_fn_sigs.insert(name.clone(), (vec![("p".into(), TypeExpr::Ptr(Box::new(TypeExpr::U8))), ("idx".into(), TypeExpr::I64), ("val".into(), t0.clone())], TypeExpr::Void));
                Some((name, TypeExpr::Void))
            }
            "drop_in_place" => {
                let name = format!("drop_in_place__{}", m0);
                self.concrete_fn_sigs.insert(name.clone(), (vec![("p".into(), TypeExpr::Ptr(Box::new(TypeExpr::U8)))], TypeExpr::Void));
                Some((name, TypeExpr::Void))
            }
            "needs_drop" => {
                let name = format!("needs_drop__{}", m0);
                self.concrete_fn_sigs.insert(name.clone(), (Vec::new(), TypeExpr::Bool));
                Some((name, TypeExpr::Bool))
            }
            "slice_from_raw" => {
                let name = format!("slice_from_raw__{}", m0);
                let sl = TypeExpr::Slice { elem: Box::new(t0.clone()), is_mut: false };
                self.concrete_fn_sigs.insert(name.clone(), (vec![("p".into(), TypeExpr::Ptr(Box::new(TypeExpr::U8))), ("len".into(), TypeExpr::I64)], sl.clone()));
                Some((name, sl))
            }
            "hash_key" => {
                let name = format!("hash_key__{}", m0);
                self.concrete_fn_sigs.insert(name.clone(), (vec![("k".into(), TypeExpr::Ptr(Box::new(t0.clone())))], TypeExpr::U64));
                Some((name, TypeExpr::U64))
            }
            "eq_key" => {
                let name = format!("eq_key__{}", m0);
                self.concrete_fn_sigs.insert(name.clone(), (vec![("a".into(), TypeExpr::Ptr(Box::new(t0.clone()))), ("b".into(), TypeExpr::Ptr(Box::new(t0.clone())))], TypeExpr::Bool));
                Some((name, TypeExpr::Bool))
            }
            "type_name" => {
                let _ = depth;
                let name = format!("type_name__{}", m0);
                self.concrete_fn_sigs.insert(name.clone(), (vec![], TypeExpr::StrSlice));
                Some((name, TypeExpr::StrSlice))
            }
            "field_count" => {
                let name = format!("field_count__{}", m0);
                self.concrete_fn_sigs.insert(name.clone(), (vec![], TypeExpr::I64));
                Some((name, TypeExpr::I64))
            }
            _ => None,
        }
    }

    fn specialize_fn_decl(&mut self, f: &FnDecl, new_name: &str, tmap: &HashMap<String, TypeExpr>, cmap: &HashMap<String, usize>, depth: usize) -> FnDecl {
        let params: Vec<(String, TypeExpr)> = f.params.iter().map(|(n, t)| (n.clone(), self.sub_type(t, tmap, cmap, depth))).collect();
        let ret_type = self.sub_type(&f.ret_type, tmap, cmap, depth);
        let mut locals: HashMap<String, TypeExpr> = params.iter().cloned().collect();
        let pre_conds = f.pre_conds.iter().map(|e| self.rewrite_expr(e, tmap, cmap, &mut locals, Some(&TypeExpr::Bool), depth)).collect();
        let stmts = self.rewrite_stmts(&f.stmts, tmap, cmap, &mut locals, &ret_type, depth);
        let post_conds = f.post_conds.iter().map(|(rn, e)| (rn.clone(), self.rewrite_expr(e, tmap, cmap, &mut locals, Some(&TypeExpr::Bool), depth))).collect();
        FnDecl {
            is_pub: f.is_pub, is_pure: f.is_pure, is_async: f.is_async,
            is_no_mangle: f.is_no_mangle, is_export_c: f.is_export_c, is_test: f.is_test,
            name: new_name.to_string(), generics: Vec::new(), params, ret_type,
            effects: f.effects.clone(), pre_conds, post_conds, stmts,
        }
    }

    fn rewrite_stmts(&mut self, stmts: &[Stmt], tmap: &HashMap<String, TypeExpr>, cmap: &HashMap<String, usize>, locals: &mut HashMap<String, TypeExpr>, ret_ty: &TypeExpr, depth: usize) -> Vec<Stmt> {
        stmts.iter().map(|s| self.rewrite_stmt(s, tmap, cmap, locals, ret_ty, depth)).collect()
    }

    fn rewrite_stmt(&mut self, stmt: &Stmt, tmap: &HashMap<String, TypeExpr>, cmap: &HashMap<String, usize>, locals: &mut HashMap<String, TypeExpr>, ret_ty: &TypeExpr, depth: usize) -> Stmt {
        match stmt {
            Stmt::Let { name, is_mut, ty, value } => {
                let sub_ty = ty.as_ref().map(|t| self.sub_type(t, tmap, cmap, depth));
                let new_val = self.rewrite_expr(value, tmap, cmap, locals, sub_ty.as_ref(), depth);
                let inferred = sub_ty.clone().or_else(|| self.infer_expr_type(&new_val, locals));
                if let Some(t) = inferred { locals.insert(name.clone(), t); }
                Stmt::Let { name: name.clone(), is_mut: *is_mut, ty: sub_ty, value: new_val }
            }
            Stmt::Assign { target, op, value } => {
                let new_target = self.rewrite_expr(target, tmap, cmap, locals, None, depth);
                let expected = self.infer_expr_type(&new_target, locals);
                let new_val = self.rewrite_expr(value, tmap, cmap, locals, expected.as_ref(), depth);
                Stmt::Assign { target: new_target, op, value: new_val }
            }
            Stmt::Expr(e) => Stmt::Expr(self.rewrite_expr(e, tmap, cmap, locals, None, depth)),
            Stmt::If { cond, then_body, else_body } => {
                let nc = self.rewrite_expr(cond, tmap, cmap, locals, Some(&TypeExpr::Bool), depth);
                let mut l1 = locals.clone();
                let mut l2 = locals.clone();
                Stmt::If {
                    cond: nc,
                    then_body: self.rewrite_stmts(then_body, tmap, cmap, &mut l1, ret_ty, depth),
                    else_body: self.rewrite_stmts(else_body, tmap, cmap, &mut l2, ret_ty, depth),
                }
            }
            Stmt::While { cond, body } => {
                let nc = self.rewrite_expr(cond, tmap, cmap, locals, Some(&TypeExpr::Bool), depth);
                let mut l = locals.clone();
                Stmt::While { cond: nc, body: self.rewrite_stmts(body, tmap, cmap, &mut l, ret_ty, depth) }
            }
            Stmt::Loop { body } => {
                let mut l = locals.clone();
                Stmt::Loop { body: self.rewrite_stmts(body, tmap, cmap, &mut l, ret_ty, depth) }
            }
            Stmt::Unsafe(body) => {
                let mut l = locals.clone();
                Stmt::Unsafe(self.rewrite_stmts(body, tmap, cmap, &mut l, ret_ty, depth))
            }
            Stmt::Arena { name, size_bytes, body } => {
                let ns = self.rewrite_expr(size_bytes, tmap, cmap, locals, None, depth);
                let mut l = locals.clone();
                Stmt::Arena { name: name.clone(), size_bytes: ns, body: self.rewrite_stmts(body, tmap, cmap, &mut l, ret_ty, depth) }
            }
            Stmt::For { var, start, end, body } => {
                let ns = self.rewrite_expr(start, tmap, cmap, locals, None, depth);
                let ne = self.rewrite_expr(end, tmap, cmap, locals, None, depth);
                let mut l = locals.clone();
                l.insert(var.clone(), TypeExpr::I64);
                Stmt::For { var: var.clone(), start: ns, end: ne, body: self.rewrite_stmts(body, tmap, cmap, &mut l, ret_ty, depth) }
            }
            Stmt::Match { expr, arms } => {
                let ne = self.rewrite_expr(expr, tmap, cmap, locals, None, depth);
                let scrut_ty = self.infer_expr_type(&ne, locals);
                let narms = arms.iter().map(|a| self.rewrite_arm(a, scrut_ty.as_ref(), tmap, cmap, locals, ret_ty, depth)).collect();
                Stmt::Match { expr: ne, arms: narms }
            }
            Stmt::Return(Some(e)) => Stmt::Return(Some(self.rewrite_expr(e, tmap, cmap, locals, Some(ret_ty), depth))),
            Stmt::Return(None) => Stmt::Return(None),
            Stmt::Break => Stmt::Break,
            Stmt::Continue => Stmt::Continue,
        }
    }

    fn rewrite_arm(&mut self, arm: &MatchArm, scrut_ty: Option<&TypeExpr>, tmap: &HashMap<String, TypeExpr>, cmap: &HashMap<String, usize>, locals: &HashMap<String, TypeExpr>, ret_ty: &TypeExpr, depth: usize) -> MatchArm {
        let mut arm_locals = locals.clone();
        let new_pat = match &arm.pat {
            Pattern::Variant { enum_name, variant, bindings, field_bindings } => {
                let resolved_en = if let Some(TypeExpr::Named(sn)) = scrut_ty {
                    if self.concrete_enum_map.contains_key(sn) { Some(sn.clone()) } else { enum_name.clone() }
                } else {
                    enum_name.clone()
                };
                if let Some(ref ren) = resolved_en {
                    if let Some(edecl) = self.concrete_enum_map.get(ren).cloned() {
                        if let Some(vdecl) = edecl.variants.iter().find(|v| v.name == *variant) {
                            match &vdecl.payload {
                                VariantPayload::Tuple(tys) => {
                                    for (b, t) in bindings.iter().zip(tys.iter()) {
                                        if b != "_" { arm_locals.insert(b.clone(), t.clone()); }
                                    }
                                }
                                VariantPayload::Struct(fs) => {
                                    for (fname, bname) in field_bindings {
                                        if let Some(fd) = fs.iter().find(|f| f.name == *fname) {
                                            if bname != "_" { arm_locals.insert(bname.clone(), fd.ty.clone()); }
                                        }
                                    }
                                }
                                VariantPayload::Unit => {}
                            }
                        }
                    }
                }
                Pattern::Variant { enum_name: resolved_en, variant: variant.clone(), bindings: bindings.clone(), field_bindings: field_bindings.clone() }
            }
            Pattern::Binding(b) => {
                if let Some(st) = scrut_ty { arm_locals.insert(b.clone(), st.clone()); }
                Pattern::Binding(b.clone())
            }
            Pattern::Literal(e) => Pattern::Literal(self.rewrite_expr(e, tmap, cmap, &mut arm_locals, None, depth)),
            Pattern::Wildcard => Pattern::Wildcard,
        };
        let new_guard = arm.guard.as_ref().map(|g| self.rewrite_expr(g, tmap, cmap, &mut arm_locals, Some(&TypeExpr::Bool), depth));
        let new_body = self.rewrite_stmts(&arm.body, tmap, cmap, &mut arm_locals, ret_ty, depth);
        MatchArm { pat: new_pat, guard: new_guard, body: new_body }
    }

    fn rewrite_expr(&mut self, expr: &Expr, tmap: &HashMap<String, TypeExpr>, cmap: &HashMap<String, usize>, locals: &mut HashMap<String, TypeExpr>, expected: Option<&TypeExpr>, depth: usize) -> Expr {
        match expr {
            Expr::Ident(n) => {
                if let Some(&cv) = cmap.get(n) { return Expr::Int(cv as i64); }
                expr.clone()
            }
            Expr::Closure { params, ret_type, body } => {
                let id = self.next_closure_id;
                self.next_closure_id += 1;
                let mut bound: HashSet<String> = params.iter().map(|(n, _)| n.clone()).collect();
                for fn_name in self.concrete_fn_sigs.keys() { bound.insert(fn_name.clone()); }
                let mut captures: Vec<(String, TypeExpr)> = Vec::new();
                let mut seen: HashSet<String> = HashSet::new();
                collect_free_vars(body, &bound, locals, &mut captures, &mut seen);

                let exp_fn_params: Option<(&[TypeExpr], &TypeExpr)> = match expected {
                    Some(TypeExpr::FnPtr { params: ep, ret: er }) => Some((ep.as_slice(), er.as_ref())),
                    _ => None,
                };
                let concrete_params: Vec<(String, TypeExpr)> = params
                    .iter()
                    .enumerate()
                    .map(|(i, (n, t_opt))| {
                        let t = if let Some(ty) = t_opt {
                            self.sub_type(ty, tmap, cmap, depth)
                        } else if let Some((ep, _)) = exp_fn_params {
                            ep.get(i).cloned().unwrap_or(TypeExpr::I64)
                        } else {
                            TypeExpr::I64
                        };
                        (n.clone(), t)
                    })
                    .collect();

                let mut body_locals = locals.clone();
                for (pn, pt) in &concrete_params { body_locals.insert(pn.clone(), pt.clone()); }
                let inferred_ret = if let Some(rt) = ret_type {
                    self.sub_type(rt, tmap, cmap, depth)
                } else if let Some((_, er)) = exp_fn_params {
                    er.clone()
                } else if let Some(Stmt::Return(Some(re))) = body.last() {
                    self.infer_expr_type(re, &body_locals).unwrap_or(TypeExpr::I64)
                } else if let Some(Stmt::Expr(le)) = body.last() {
                    self.infer_expr_type(le, &body_locals).unwrap_or(TypeExpr::Void)
                } else {
                    TypeExpr::Void
                };

                // Non-capturing closure targeting a `fn(...) -> R` pointer type
                if captures.is_empty() && exp_fn_params.is_some() {
                    let fname = format!("__closure_fn_{}", id);
                    let mut cl_locals: HashMap<String, TypeExpr> = concrete_params.iter().cloned().collect();
                    let new_body = self.rewrite_stmts(body, tmap, cmap, &mut cl_locals, &inferred_ret, depth + 1);
                    let fn_decl = FnDecl {
                        is_pub: false, is_pure: false, is_async: false, is_no_mangle: false, is_export_c: false, is_test: false,
                        name: fname.clone(), generics: Vec::new(), params: concrete_params, ret_type: inferred_ret,
                        effects: vec!["no_alloc".into()], pre_conds: Vec::new(), post_conds: Vec::new(), stmts: new_body,
                    };
                    self.emitted_fns.insert(fname.clone());
                    self.fn_module.insert(fname.clone(), self.cur_module.clone());
                    self.concrete_fn_sigs.insert(fname.clone(), (fn_decl.params.clone(), fn_decl.ret_type.clone()));
                    self.concrete_fns.push(fn_decl);
                    return Expr::Ident(fname);
                }

                // Capturing (or generic-callable) closure -> synthesized struct + `call(&self, ...)` method
                let sname = format!("__Closure_{}", id);
                let fields: Vec<StructFieldDecl> = captures.iter().map(|(n, t)| StructFieldDecl { is_pub: true, name: n.clone(), ty: t.clone() }).collect();
                let sdecl = StructDecl { is_pub: false, is_packed: false, is_repr_c: false, is_json: false, name: sname.clone(), generics: Vec::new(), fields };
                self.emitted_structs.insert(sname.clone());
                self.concrete_struct_map.insert(sname.clone(), sdecl.clone());
                self.concrete_structs.push(sdecl);

                let cap_names: HashSet<String> = captures.iter().map(|(n, _)| n.clone()).collect();
                let p_names: HashSet<String> = concrete_params.iter().map(|(n, _)| n.clone()).collect();
                let rewritten_cap_body = rewrite_captured_stmts(body, &cap_names, &p_names);
                let mut mparams = vec![("self".to_string(), TypeExpr::Ptr(Box::new(TypeExpr::Named(sname.clone()))))];
                mparams.extend(concrete_params);
                let mut mlocals: HashMap<String, TypeExpr> = mparams.iter().cloned().collect();
                let final_body = self.rewrite_stmts(&rewritten_cap_body, tmap, cmap, &mut mlocals, &inferred_ret, depth + 1);
                let mname = format!("{}__call", sname);
                let mdecl = FnDecl {
                    is_pub: false, is_pure: false, is_async: false, is_no_mangle: false, is_export_c: false, is_test: false,
                    name: mname.clone(), generics: Vec::new(), params: mparams, ret_type: inferred_ret,
                    effects: vec!["no_alloc".into()], pre_conds: Vec::new(), post_conds: Vec::new(), stmts: final_body,
                };
                self.emitted_fns.insert(mname.clone());
                self.fn_module.insert(mname.clone(), self.cur_module.clone());
                self.concrete_fn_sigs.insert(mname.clone(), (mdecl.params.clone(), mdecl.ret_type.clone()));
                self.concrete_fns.push(mdecl);

                let lit_fields = captures.into_iter().map(|(n, _)| (n.clone(), Expr::Ident(n))).collect();
                Expr::StructLit { name: sname, type_args: Vec::new(), fields: lit_fields }
            }
            Expr::Cast { expr: inner, ty } => Expr::Cast { expr: Box::new(self.rewrite_expr(inner, tmap, cmap, locals, None, depth)), ty: self.sub_type(ty, tmap, cmap, depth) },
            Expr::SizeOf(ty) => Expr::SizeOf(self.sub_type(ty, tmap, cmap, depth)),
            Expr::Unary { op, operand } => Expr::Unary { op, operand: Box::new(self.rewrite_expr(operand, tmap, cmap, locals, None, depth)) },
            Expr::Binary { op, lhs, rhs } => Expr::Binary { op, lhs: Box::new(self.rewrite_expr(lhs, tmap, cmap, locals, None, depth)), rhs: Box::new(self.rewrite_expr(rhs, tmap, cmap, locals, None, depth)) },
            Expr::Try(inner) => {
                let wrapped_exp = expected.map(|e| TypeExpr::Generic {
                    name: "Result".into(),
                    args: vec![e.clone(), TypeExpr::Named("__any".into())],
                });
                Expr::Try(Box::new(self.rewrite_expr(inner, tmap, cmap, locals, wrapped_exp.as_ref(), depth)))
            }
            Expr::Await(inner) => Expr::Await(Box::new(self.rewrite_expr(inner, tmap, cmap, locals, None, depth))),
            Expr::Field { base, field } => Expr::Field { base: Box::new(self.rewrite_expr(base, tmap, cmap, locals, None, depth)), field: field.clone() },
            Expr::Index { base, index } => Expr::Index { base: Box::new(self.rewrite_expr(base, tmap, cmap, locals, None, depth)), index: Box::new(self.rewrite_expr(index, tmap, cmap, locals, None, depth)) },
            Expr::Slice { base, start, end } => Expr::Slice {
                base: Box::new(self.rewrite_expr(base, tmap, cmap, locals, None, depth)),
                start: start.as_ref().map(|e| Box::new(self.rewrite_expr(e, tmap, cmap, locals, None, depth))),
                end: end.as_ref().map(|e| Box::new(self.rewrite_expr(e, tmap, cmap, locals, None, depth))),
            },
            Expr::MultiIndex { base, row, col } => Expr::MultiIndex {
                base: Box::new(self.rewrite_expr(base, tmap, cmap, locals, None, depth)),
                row: Box::new(self.rewrite_expr(row, tmap, cmap, locals, None, depth)),
                col: Box::new(self.rewrite_expr(col, tmap, cmap, locals, None, depth)),
            },
            Expr::ArrayLit(items) => Expr::ArrayLit(items.iter().map(|i| self.rewrite_expr(i, tmap, cmap, locals, None, depth)).collect()),
            Expr::ArrayRepeat { value, len } => Expr::ArrayRepeat { value: Box::new(self.rewrite_expr(value, tmap, cmap, locals, None, depth)), len: *len },
            Expr::StructLit { name, type_args, fields } => {
                if let Some(tmpl) = self.generic_structs.get(name).cloned() {
                    let resolved_args: Vec<TypeExpr> = if !type_args.is_empty() {
                        type_args.iter().map(|a| self.sub_type(a, tmap, cmap, depth)).collect()
                    } else if let Some(TypeExpr::Named(exp_n)) = expected {
                        if let Some((base, origin_args)) = self.instantiated_origin.get(exp_n) {
                            if base == name { origin_args.clone() } else { Vec::new() }
                        } else { Vec::new() }
                    } else { Vec::new() };
                    if resolved_args.len() == tmpl.generics.len() {
                        let mangled = self.instantiate_struct(name, &resolved_args, depth + 1);
                        let cstruct_opt = self.concrete_struct_map.get(&mangled).cloned();
                        let new_fields = fields.iter().map(|(k, v)| {
                            let fexp = cstruct_opt.as_ref().and_then(|cs| cs.fields.iter().find(|f| f.name == *k).map(|f| &f.ty));
                            (k.clone(), self.rewrite_expr(v, tmap, cmap, locals, fexp, depth))
                        }).collect();
                        return Expr::StructLit { name: mangled, type_args: Vec::new(), fields: new_fields };
                    }
                    let prelim: Vec<(String, Expr)> = fields.iter().map(|(k, v)| (k.clone(), self.rewrite_expr(v, tmap, cmap, locals, None, depth))).collect();
                    let mut inf = HashMap::new();
                    for (fnm, fv) in &prelim {
                        if let Some(fd) = tmpl.fields.iter().find(|f| f.name == *fnm) {
                            if let Some(vt) = self.infer_expr_type(fv, locals) { unify_type(&fd.ty, &vt, &tmpl.generics, &mut inf); }
                        }
                    }
                    let final_args: Vec<TypeExpr> = tmpl.generics.iter().filter_map(|gp| match gp { GenericParam::Type { name: g, .. } => inf.get(g).cloned(), _ => None }).collect();
                    if final_args.len() == tmpl.generics.len() {
                        let mangled = self.instantiate_struct(name, &final_args, depth + 1);
                        let cstruct_opt = self.concrete_struct_map.get(&mangled).cloned();
                        let new_fields = fields.iter().map(|(k, v)| {
                            let fexp = cstruct_opt.as_ref().and_then(|cs| cs.fields.iter().find(|f| f.name == *k).map(|f| &f.ty));
                            (k.clone(), self.rewrite_expr(v, tmap, cmap, locals, fexp, depth))
                        }).collect();
                        return Expr::StructLit { name: mangled, type_args: Vec::new(), fields: new_fields };
                    }
                    self.err("E0312", name, format!("Cannot infer generic arguments for struct `{}`", name));
                    return Expr::StructLit { name: name.clone(), type_args: Vec::new(), fields: prelim };
                }
                let cstruct_opt = self.concrete_struct_map.get(name).cloned();
                let new_fields = fields.iter().map(|(k, v)| {
                    let fexp = cstruct_opt.as_ref().and_then(|cs| cs.fields.iter().find(|f| f.name == *k).map(|f| &f.ty));
                    (k.clone(), self.rewrite_expr(v, tmap, cmap, locals, fexp, depth))
                }).collect();
                Expr::StructLit { name: name.clone(), type_args: Vec::new(), fields: new_fields }
            }
            Expr::EnumLit { enum_name, variant, type_args, tuple_args, struct_fields } => {
                let base_name = enum_name.clone().unwrap_or_else(|| match variant.as_str() { "Some" | "None" => "Option".into(), "Ok" | "Err" => "Result".into(), _ => String::new() });
                let new_tuple: Vec<Expr> = tuple_args.iter().map(|a| self.rewrite_expr(a, tmap, cmap, locals, None, depth)).collect();
                let new_fields: Vec<(String, Expr)> = struct_fields.iter().map(|(k, v)| (k.clone(), self.rewrite_expr(v, tmap, cmap, locals, None, depth))).collect();

                if let Some(tmpl) = self.generic_enums.get(&base_name).cloned() {
                    let resolved_args: Vec<TypeExpr> = if !type_args.is_empty() {
                        type_args.iter().map(|a| self.sub_type(a, tmap, cmap, depth)).collect()
                    } else if let Some(TypeExpr::Named(exp_n)) = expected {
                        if let Some((b, oargs)) = self.instantiated_origin.get(exp_n) {
                            if b == &base_name { oargs.clone() } else { Vec::new() }
                        } else if exp_n.starts_with(&format!("{}__", base_name)) && self.concrete_enum_map.contains_key(exp_n) {
                            return Expr::EnumLit { enum_name: Some(exp_n.clone()), variant: variant.clone(), type_args: Vec::new(), tuple_args: new_tuple, struct_fields: new_fields };
                        } else { Vec::new() }
                    } else if let Some(TypeExpr::Generic { name: gn, args: gargs }) = expected {
                        if gn == &base_name { gargs.iter().map(|a| self.sub_type(a, tmap, cmap, depth)).collect() } else { Vec::new() }
                    } else { Vec::new() };

                    let final_args = if resolved_args.len() == tmpl.generics.len() {
                        resolved_args
                    } else {
                        let mut inf = HashMap::new();
                        if let Some(vd) = tmpl.variants.iter().find(|v| v.name == *variant) {
                            match &vd.payload {
                                VariantPayload::Tuple(pts) => {
                                    for (pt, arg) in pts.iter().zip(new_tuple.iter()) {
                                        if let Some(at) = self.infer_expr_type(arg, locals) { unify_type(pt, &at, &tmpl.generics, &mut inf); }
                                    }
                                }
                                VariantPayload::Struct(pfs) => {
                                    for (fnm, fv) in &new_fields {
                                        if let Some(pf) = pfs.iter().find(|f| f.name == *fnm) {
                                            if let Some(at) = self.infer_expr_type(fv, locals) { unify_type(&pf.ty, &at, &tmpl.generics, &mut inf); }
                                        }
                                    }
                                }
                                VariantPayload::Unit => {}
                            }
                        }
                        tmpl.generics.iter().filter_map(|gp| match gp { GenericParam::Type { name: g, .. } => inf.get(g).cloned(), _ => None }).collect()
                    };
                    if final_args.len() == tmpl.generics.len() {
                        let mangled = self.instantiate_enum(&base_name, &final_args, depth + 1);
                        return Expr::EnumLit { enum_name: Some(mangled), variant: variant.clone(), type_args: Vec::new(), tuple_args: new_tuple, struct_fields: new_fields };
                    }
                    self.err("E0312", &base_name, format!("Cannot infer generic type arguments for `{}::{}` (add a type annotation or turbofish)", base_name, variant));
                }
                Expr::EnumLit { enum_name: if base_name.is_empty() { None } else { Some(base_name) }, variant: variant.clone(), type_args: Vec::new(), tuple_args: new_tuple, struct_fields: new_fields }
            }
            Expr::Match { expr: inner, arms } => {
                let ne = self.rewrite_expr(inner, tmap, cmap, locals, None, depth);
                let scrut_ty = self.infer_expr_type(&ne, locals);
                let narms = arms.iter().map(|a| self.rewrite_arm(a, scrut_ty.as_ref(), tmap, cmap, locals, &TypeExpr::Void, depth)).collect();
                Expr::Match { expr: Box::new(ne), arms: narms }
            }
            Expr::MethodCall { receiver, method, args } => {
                let nrecv = self.rewrite_expr(receiver, tmap, cmap, locals, None, depth);
                let recv_ty = self.infer_expr_type(&nrecv, locals);
                let concrete_name = match recv_ty {
                    Some(TypeExpr::Named(n)) => Some(n),
                    Some(TypeExpr::Ptr(inner)) => match *inner { TypeExpr::Named(n) => Some(n), _ => None },
                    _ => None,
                };
                if let Some(ref cn) = concrete_name {
                    let gkey = format!("{}__{}", cn, method);
                    if let Some(tmpl) = self.generic_fns.get(&gkey).cloned() {
                        let mut inf = HashMap::new();
                        if let Some(exp_ret) = expected {
                            unify_type(&tmpl.ret_type, exp_ret, &tmpl.generics, &mut inf);
                        }
                        let resolved: Vec<TypeExpr> = tmpl.generics.iter().filter_map(|gp| match gp {
                            GenericParam::Type { name: g, .. } => inf.get(g).cloned(),
                            _ => None,
                        }).collect();
                        if resolved.len() == tmpl.generics.len() {
                            let mangled = self.instantiate_fn(&gkey, &resolved, depth + 1);
                            let mut call_args = vec![(None, Expr::Unary { op: "&mut", operand: Box::new(nrecv) })];
                            for (lbl, a) in args {
                                call_args.push((lbl.clone(), self.rewrite_expr(a, tmap, cmap, locals, None, depth)));
                            }
                            return Expr::Call { callee: mangled, type_args: Vec::new(), args: call_args };
                        }
                    } else {
                        let _ = self.instantiate_impl_method(cn, method, depth);
                    }
                }
                let sig_params = concrete_name.as_ref().and_then(|cn| self.concrete_fn_sigs.get(&format!("{}__{}", cn, method))).map(|(ps, _)| ps.clone());
                let nargs = args.iter().enumerate().map(|(i, (lbl, a))| {
                    let exp = sig_params.as_ref().and_then(|ps| ps.get(i + 1)).map(|(_, t)| t);
                    (lbl.clone(), self.rewrite_expr(a, tmap, cmap, locals, exp, depth))
                }).collect();
                Expr::MethodCall { receiver: Box::new(nrecv), method: method.clone(), args: nargs }
            }
            Expr::Call { callee, type_args, args } => {
                // Calling a local closure variable `f(x)` -> `f.call(x)`
                if let Some(TypeExpr::Named(cl_name)) = locals.get(callee).cloned() {
                    if cl_name.starts_with("__Closure_") {
                        let sig_params = self.concrete_fn_sigs.get(&format!("{}__call", cl_name)).map(|(ps, _)| ps.clone());
                        let nargs = args.iter().enumerate().map(|(i, (lbl, a))| {
                            let exp = sig_params.as_ref().and_then(|ps| ps.get(i + 1)).map(|(_, t)| t);
                            (lbl.clone(), self.rewrite_expr(a, tmap, cmap, locals, exp, depth))
                        }).collect();
                        return Expr::MethodCall { receiver: Box::new(Expr::Ident(callee.clone())), method: "call".into(), args: nargs };
                    }
                }
                // Low-level generic builtins (`ptr_read::<T>`, `ptr_write::<T>`, `hash_key::<K>`, `eq_key::<K>`, etc.)
                if matches!(callee.as_str(), "ptr_read" | "ptr_write" | "drop_in_place" | "needs_drop" | "slice_from_raw" | "hash_key" | "eq_key" | "type_name" | "field_count") {
                    let r_targs: Vec<TypeExpr> = type_args.iter().map(|t| self.sub_type(t, tmap, cmap, depth)).collect();
                    if let Some((mname, _)) = self.instantiate_generic_builtin(callee, &r_targs, depth) {
                        let nargs = args.iter().map(|(lbl, a)| (lbl.clone(), self.rewrite_expr(a, tmap, cmap, locals, None, depth))).collect();
                        return Expr::Call { callee: mname, type_args: Vec::new(), args: nargs };
                    }
                }
                // Static associated generic call like `Vec::<i64>::new()` or `Box::<i64>::new(42)`
                if let Some((prefix, rest)) = callee.split_once("__") {
                    if let Some(rep) = tmap.get(prefix) {
                        let new_callee = format!("{}__{}", mangle_type(rep), rest);
                        let nargs = args.iter().map(|(lbl, a)| (lbl.clone(), self.rewrite_expr(a, tmap, cmap, locals, None, depth))).collect();
                        return Expr::Call { callee: new_callee, type_args: Vec::new(), args: nargs };
                    }
                    if self.generic_structs.contains_key(prefix) {
                        let r_targs: Vec<TypeExpr> = if !type_args.is_empty() {
                            type_args.iter().map(|t| self.sub_type(t, tmap, cmap, depth)).collect()
                        } else if let Some(TypeExpr::Named(exp_n)) = expected {
                            self.instantiated_origin.get(exp_n).filter(|(b, _)| b == prefix).map(|(_, a)| a.clone()).unwrap_or_default()
                        } else if let Some(TypeExpr::Generic { name: gn, args: ga }) = expected {
                            if gn == prefix { ga.iter().map(|t| self.sub_type(t, tmap, cmap, depth)).collect() } else { Vec::new() }
                        } else {
                            Vec::new()
                        };
                        let tmpl = self.generic_structs.get(prefix).unwrap().clone();
                        let final_args = if r_targs.len() == tmpl.generics.len() {
                            r_targs
                        } else {
                            // Try inferring from method params (e.g., `Box::new(42)`)
                            let mut inf = HashMap::new();
                            if let Some(imp) = self.generic_impls.iter().find(|im| im.target == prefix) {
                                if let Some(m) = imp.methods.iter().find(|m| m.name == *callee) {
                                    for ((_, pt), (_, a)) in m.params.iter().zip(args.iter()) {
                                        if let Some(at) = self.infer_expr_type(a, locals) {
                                            unify_type(pt, &at, &tmpl.generics, &mut inf);
                                        }
                                    }
                                }
                            }
                            tmpl.generics.iter().filter_map(|gp| match gp { GenericParam::Type { name: g, .. } => inf.get(g).cloned(), _ => None }).collect()
                        };
                        if final_args.len() == tmpl.generics.len() {
                            let mangled_ty = self.instantiate_struct(prefix, &final_args, depth + 1);
                            if let Some(mname) = self.instantiate_impl_method(&mangled_ty, rest, depth) {
                                let sig_params = self.concrete_fn_sigs.get(&mname).map(|(ps, _)| ps.clone());
                                let nargs = args.iter().enumerate().map(|(i, (lbl, a))| {
                                    let exp = sig_params.as_ref().and_then(|ps| ps.get(i)).map(|(_, t)| t);
                                    (lbl.clone(), self.rewrite_expr(a, tmap, cmap, locals, exp, depth))
                                }).collect();
                                return Expr::Call { callee: mname, type_args: Vec::new(), args: nargs };
                            }
                        }
                    }
                }

                let mut nargs: Vec<(Option<String>, Expr)> = args.iter().map(|(lbl, a)| (lbl.clone(), self.rewrite_expr(a, tmap, cmap, locals, None, depth))).collect();
                if let Some(tmpl) = self.generic_fns.get(callee).cloned() {
                    let resolved_args: Vec<TypeExpr> = if !type_args.is_empty() {
                        type_args.iter().map(|a| self.sub_type(a, tmap, cmap, depth)).collect()
                    } else {
                        let mut inf = HashMap::new();
                        for ((_, param_ty), (_, arg_expr)) in tmpl.params.iter().zip(nargs.iter()) {
                            if let Some(at) = self.infer_expr_type(arg_expr, locals) { unify_type(param_ty, &at, &tmpl.generics, &mut inf); }
                        }
                        if let Some(exp_ret) = expected { unify_type(&tmpl.ret_type, exp_ret, &tmpl.generics, &mut inf); }
                        tmpl.generics.iter().filter_map(|gp| match gp { GenericParam::Type { name: g, .. } => inf.get(g).cloned(), _ => None }).collect()
                    };
                    if resolved_args.len() == tmpl.generics.len() {
                        let mangled = self.instantiate_fn(callee, &resolved_args, depth + 1);
                        if let Some((ps, _)) = self.concrete_fn_sigs.get(&mangled).cloned() {
                            nargs = args.iter().enumerate().map(|(i, (lbl, a))| {
                                let exp = ps.get(i).map(|(_, t)| t);
                                (lbl.clone(), self.rewrite_expr(a, tmap, cmap, locals, exp, depth))
                            }).collect();
                        }
                        return Expr::Call { callee: mangled, type_args: Vec::new(), args: nargs };
                    }
                    self.err("E0312", callee, format!("Cannot infer generic arguments for call to `{}`", callee));
                } else if let Some((ps, _)) = self.concrete_fn_sigs.get(callee).cloned() {
                    nargs = args.iter().enumerate().map(|(i, (lbl, a))| {
                        let exp = ps.get(i).map(|(_, t)| t);
                        (lbl.clone(), self.rewrite_expr(a, tmap, cmap, locals, exp, depth))
                    }).collect();
                }
                Expr::Call { callee: callee.clone(), type_args: Vec::new(), args: nargs }
            }
            _ => expr.clone(),
        }
    }

    fn infer_expr_type(&self, expr: &Expr, locals: &HashMap<String, TypeExpr>) -> Option<TypeExpr> {
        match expr {
            Expr::Int(_) => Some(TypeExpr::I64),
            Expr::Int128(_) => Some(TypeExpr::I128),
            Expr::Float(_) => Some(TypeExpr::F64),
            Expr::Float32(_) => Some(TypeExpr::F32),
            Expr::Bool(_) => Some(TypeExpr::Bool),
            Expr::Char(_) => Some(TypeExpr::U8),
            Expr::Str(_) => Some(TypeExpr::Ptr(Box::new(TypeExpr::U8))),
            Expr::Ident(n) => locals.get(n).cloned(),
            Expr::Unary { op, operand } => {
                let inner = self.infer_expr_type(operand, locals)?;
                match *op {
                    "&" | "&mut" => Some(TypeExpr::Ptr(Box::new(inner))),
                    "*" => match inner { TypeExpr::Ptr(t) => Some(*t), _ => None },
                    _ => Some(inner),
                }
            }
            Expr::Cast { ty, .. } => Some(ty.clone()),
            Expr::SizeOf(_) => Some(TypeExpr::I64),
            Expr::StructLit { name, .. } => Some(TypeExpr::Named(name.clone())),
            Expr::EnumLit { enum_name, .. } => enum_name.as_ref().map(|e| TypeExpr::Named(e.clone())),
            Expr::Field { base, field } => {
                let bt = self.infer_expr_type(base, locals)?;
                if matches!(bt, TypeExpr::Slice { .. } | TypeExpr::StrSlice) && field == "len" { return Some(TypeExpr::I64); }
                let sname = match bt { TypeExpr::Named(n) => n, TypeExpr::Ptr(inner) => match *inner { TypeExpr::Named(n) => n, _ => return None }, _ => return None };
                let sd = self.concrete_struct_map.get(&sname)?;
                sd.fields.iter().find(|f| f.name == *field).map(|f| f.ty.clone())
            }
            Expr::Call { callee, .. } => {
                if let Some((_, ret)) = self.concrete_fn_sigs.get(callee) { return Some(ret.clone()); }
                match callee.as_str() {
                    "sqrt" | "rsqrt" | "fabs" | "floor" | "ceil" | "sin" | "cos" | "exp" | "log" | "pow" | "fma" | "min_f64" | "max_f64" | "ptr_read_f64" => Some(TypeExpr::F64),
                    "sqrt_f32" | "fabs_f32" | "floor_f32" | "ceil_f32" | "sin_f32" | "cos_f32" | "exp_f32" | "log_f32" | "pow_f32" | "fma_f32" | "min_f32" | "max_f32" | "ptr_read_f32" => Some(TypeExpr::F32),
                    "ptr_read_u8" => Some(TypeExpr::U8),
                    "ptr_read_u32" => Some(TypeExpr::U32),
                    "ptr_read_u64" => Some(TypeExpr::U64),
                    "cstr_len" => Some(TypeExpr::I64),
                    "str_slice_from_raw" => Some(TypeExpr::StrSlice),
                    "alloc_bytes" | "alloc_uninit" | "realloc_bytes" => Some(TypeExpr::Ptr(Box::new(TypeExpr::U8))),
                    _ => None,
                }
            }
            Expr::MethodCall { receiver, method, .. } => {
                let rt = self.infer_expr_type(receiver, locals)?;
                let sn = match rt { TypeExpr::Named(n) => n, TypeExpr::Ptr(i) => match *i { TypeExpr::Named(n) => n, _ => return None }, _ => return None };
                self.concrete_fn_sigs.get(&format!("{}__{}", sn, method)).map(|(_, r)| r.clone())
            }
            Expr::Try(inner) => {
                let it = self.infer_expr_type(inner, locals)?;
                if let TypeExpr::Named(en) = it {
                    if let Some(edecl) = self.concrete_enum_map.get(&en) {
                        if let Some(v0) = edecl.variants.first() {
                            if let VariantPayload::Tuple(ts) = &v0.payload { return ts.first().cloned(); }
                        }
                    }
                }
                None
            }
            Expr::Binary { op, lhs, rhs } => {
                if matches!(*op, "==" | "!=" | "<" | "<=" | ">" | ">=" | "&&" | "||") { return Some(TypeExpr::Bool); }
                self.infer_expr_type(lhs, locals).or_else(|| self.infer_expr_type(rhs, locals))
            }
            _ => None,
        }
    }
}

fn unify_type(formal: &TypeExpr, actual: &TypeExpr, params: &[GenericParam], out: &mut HashMap<String, TypeExpr>) {
    match formal {
        TypeExpr::Named(n) => {
            if !matches!(actual, TypeExpr::Named(an) if an == "__any")
                && params.iter().any(|p| matches!(p, GenericParam::Type { name, .. } if name == n))
            {
                out.entry(n.clone()).or_insert_with(|| actual.clone());
            }
        }
        TypeExpr::Ptr(fi) => { if let TypeExpr::Ptr(ai) = actual { unify_type(fi, ai, params, out); } }
        TypeExpr::Slice { elem: fe, .. } => { if let TypeExpr::Slice { elem: ae, .. } = actual { unify_type(fe, ae, params, out); } }
        TypeExpr::Array { elem: fe, .. } => { if let TypeExpr::Array { elem: ae, .. } = actual { unify_type(fe, ae, params, out); } }
        TypeExpr::Generic { name: fnm, args: fargs } => {
            if let TypeExpr::Generic { name: anm, args: aargs } = actual {
                if fnm == anm {
                    for (fa, aa) in fargs.iter().zip(aargs.iter()) {
                        unify_type(fa, aa, params, out);
                    }
                }
            }
        }
        _ => {}
    }
}

#[derive(Default)]
struct StdNeeds {
    needs_core: bool,
    needs_sync: bool,
    needs_thread: bool,
    needs_string: bool,
    needs_coll: bool,
    needs_arena: bool,
    has_generics: bool,
    has_async: bool,
    has_json: bool,
    has_closures: bool,
    has_generic_builtins: bool,
}

fn scan_program_needs(program: &Program) -> StdNeeds {
    let mut n = StdNeeds::default();

    fn record_name(name: &str, n: &mut StdNeeds) {
        let base = name.split("__").next().unwrap_or(name);
        match base {
            "Poll" | "YieldOnce" => n.needs_core = true,
            "AtomicI64" | "AtomicBool" | "MutexI64" | "Channel" => n.needs_sync = true,
            "JoinHandle" => n.needs_thread = true,
            "String" => n.needs_string = true,
            "Box" | "Vec" | "HashMap" => n.needs_coll = true,
            "Arena" | "ArenaRef" | "ByteArena" | "ArenaBytes" => n.needs_arena = true,
            _ => {}
        }
        if matches!(
            name,
            "ptr_read" | "ptr_write" | "drop_in_place" | "needs_drop"
                | "slice_from_raw" | "hash_key" | "eq_key" | "type_name" | "field_count"
                | "block_on"
        ) {
            n.has_generic_builtins = true;
        }
    }

    fn scan_ty(t: &TypeExpr, n: &mut StdNeeds) {
        match t {
            TypeExpr::Named(name) => record_name(name, n),
            TypeExpr::Generic { name, args } => {
                n.has_generics = true;
                record_name(name, n);
                for a in args {
                    scan_ty(a, n);
                }
            }
            TypeExpr::Ptr(i) => scan_ty(i, n),
            TypeExpr::Slice { elem, .. } | TypeExpr::Array { elem, .. } | TypeExpr::Matrix { elem, .. } => {
                scan_ty(elem, n);
            }
            TypeExpr::FnPtr { params, ret } => {
                for p in params {
                    scan_ty(p, n);
                }
                scan_ty(ret, n);
            }
            _ => {}
        }
    }

    fn scan_expr(e: &Expr, n: &mut StdNeeds) {
        match e {
            Expr::Call { callee, type_args, args } => {
                record_name(callee, n);
                if !type_args.is_empty() {
                    n.has_generics = true;
                }
                for t in type_args {
                    scan_ty(t, n);
                }
                for (_, a) in args {
                    scan_expr(a, n);
                }
            }
            Expr::StructLit { name, type_args, fields } => {
                record_name(name, n);
                if !type_args.is_empty() {
                    n.has_generics = true;
                }
                for t in type_args {
                    scan_ty(t, n);
                }
                for (_, v) in fields {
                    scan_expr(v, n);
                }
            }
            Expr::EnumLit { type_args, tuple_args, struct_fields, .. } => {
                if !type_args.is_empty() {
                    n.has_generics = true;
                }
                for t in type_args {
                    scan_ty(t, n);
                }
                for a in tuple_args {
                    scan_expr(a, n);
                }
                for (_, v) in struct_fields {
                    scan_expr(v, n);
                }
            }
            Expr::MethodCall { receiver, args, .. } => {
                scan_expr(receiver, n);
                for (_, a) in args {
                    scan_expr(a, n);
                }
            }
            Expr::Binary { lhs, rhs, .. } => {
                scan_expr(lhs, n);
                scan_expr(rhs, n);
            }
            Expr::Unary { operand, .. } => scan_expr(operand, n),
            Expr::Cast { expr, ty } => {
                scan_expr(expr, n);
                scan_ty(ty, n);
            }
            Expr::Try(inner) => scan_expr(inner, n),
            Expr::Await(inner) => {
                n.has_async = true;
                scan_expr(inner, n);
            }
            Expr::Field { base, .. } => scan_expr(base, n),
            Expr::Index { base, index } => {
                scan_expr(base, n);
                scan_expr(index, n);
            }
            Expr::Slice { base, start, end } => {
                scan_expr(base, n);
                if let Some(s) = start { scan_expr(s, n); }
                if let Some(en) = end { scan_expr(en, n); }
            }
            Expr::MultiIndex { base, row, col } => {
                scan_expr(base, n);
                scan_expr(row, n);
                scan_expr(col, n);
            }
            Expr::ArrayLit(is) => {
                for i in is { scan_expr(i, n); }
            }
            Expr::ArrayRepeat { value, .. } => scan_expr(value, n),
            Expr::SizeOf(t) => scan_ty(t, n),
            Expr::Match { expr, arms } => {
                scan_expr(expr, n);
                for a in arms {
                    scan_stmts(&a.body, n);
                }
            }
            Expr::Closure { params, ret_type, body } => {
                n.has_closures = true;
                for (_, t) in params {
                    if let Some(x) = t { scan_ty(x, n); }
                }
                if let Some(r) = ret_type { scan_ty(r, n); }
                scan_stmts(body, n);
            }
            _ => {}
        }
    }

    fn scan_stmts(stmts: &[Stmt], n: &mut StdNeeds) {
        for s in stmts {
            match s {
                Stmt::Let { ty, value, .. } => {
                    if let Some(t) = ty { scan_ty(t, n); }
                    scan_expr(value, n);
                }
                Stmt::Assign { target, value, .. } => {
                    scan_expr(target, n);
                    scan_expr(value, n);
                }
                Stmt::Expr(e) | Stmt::Return(Some(e)) => scan_expr(e, n),
                Stmt::If { cond, then_body, else_body } => {
                    scan_expr(cond, n);
                    scan_stmts(then_body, n);
                    scan_stmts(else_body, n);
                }
                Stmt::While { cond, body } => {
                    scan_expr(cond, n);
                    scan_stmts(body, n);
                }
                Stmt::Loop { body } | Stmt::Unsafe(body) => scan_stmts(body, n),
                Stmt::Arena { size_bytes, body, .. } => {
                    scan_expr(size_bytes, n);
                    scan_stmts(body, n);
                }
                Stmt::For { start, end, body, .. } => {
                    scan_expr(start, n);
                    scan_expr(end, n);
                    scan_stmts(body, n);
                }
                Stmt::Match { expr, arms } => {
                    scan_expr(expr, n);
                    for a in arms {
                        scan_stmts(&a.body, n);
                    }
                }
                Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
            }
        }
    }

    for s in &program.structs {
        if s.is_json { n.has_json = true; }
        if !s.generics.is_empty() { n.has_generics = true; }
        for f in &s.fields { scan_ty(&f.ty, &mut n); }
    }
    for e in &program.enums {
        if !e.generics.is_empty() { n.has_generics = true; }
        for v in &e.variants {
            match &v.payload {
                VariantPayload::Tuple(ts) => { for t in ts { scan_ty(t, &mut n); } }
                VariantPayload::Struct(fs) => { for f in fs { scan_ty(&f.ty, &mut n); } }
                VariantPayload::Unit => {}
            }
        }
    }
    for imp in &program.impls {
        if !imp.generics.is_empty() { n.has_generics = true; }
        for m in &imp.methods {
            if m.is_async { n.has_async = true; }
            if !m.generics.is_empty() { n.has_generics = true; }
            scan_ty(&m.ret_type, &mut n);
            for (_, t) in &m.params { scan_ty(t, &mut n); }
            scan_stmts(&m.stmts, &mut n);
        }
    }
    for f in &program.functions {
        if f.is_async { n.has_async = true; }
        if !f.generics.is_empty() { n.has_generics = true; }
        scan_ty(&f.ret_type, &mut n);
        for (_, t) in &f.params { scan_ty(t, &mut n); }
        scan_stmts(&f.stmts, &mut n);
    }
    n
}

pub fn monomorphize_program(program: &Program) -> Result<Program, Vec<MonomorphError>> {
    // Single-pass scan for std auto-injection needs and fast-path bypass
    let needs = scan_program_needs(program);
    if !needs.needs_core
        && !needs.needs_sync
        && !needs.needs_thread
        && !needs.needs_string
        && !needs.needs_coll
        && !needs.needs_arena
        && !needs.has_generics
        && !needs.has_async
        && !needs.has_json
        && !needs.has_closures
        && !needs.has_generic_builtins
        && program.impls.is_empty()
        && program.enums.is_empty()
        && program.traits.is_empty()
    {
        return Ok(program.clone());
    }

    let mut aug = program.clone();

    // Lower stackless `async fn` / `.await` / `block_on` before monomorphizing Poll<T>.
    if needs.has_async || needs.has_generic_builtins {
        lower_async_program(&mut aug);
    }

    let mut seen_fns: HashSet<String> = aug.functions.iter().map(|f| f.name.clone()).collect();
    let mut seen_structs: HashSet<String> = aug.structs.iter().map(|s| s.name.clone()).collect();
    let mut seen_enums: HashSet<String> = aug.enums.iter().map(|e| e.name.clone()).collect();
    let mut seen_statics: HashSet<String> = aug.statics.iter().map(|s| s.name.clone()).collect();
    let mut seen_impls: HashSet<(String, Option<String>)> = aug
        .impls
        .iter()
        .map(|i| (i.target.clone(), i.trait_name.clone()))
        .collect();

    let impl_already_flattened = |seen_fns: &HashSet<String>, imp: &ImplDecl| -> bool {
        imp.generics.is_empty()
            && !imp.methods.is_empty()
            && imp.methods.iter().all(|m| seen_fns.contains(&m.name))
    };

    // Auto-inject pure-FEF9 core `Poll<T>` and `YieldOnce` (zero heap, bare-metal safe)
    if needs.needs_core || needs.has_async {
        if let Some(cp) = load_std_source("core") {
            for e in cp.enums {
                let prefix = format!("{}__", e.name);
                let already_mono = seen_enums.iter().any(|en| en.starts_with(&prefix));
                if !already_mono && seen_enums.insert(e.name.clone()) {
                    aug.enums.push(e);
                }
            }
            for s in cp.structs {
                if seen_structs.insert(s.name.clone()) {
                    aug.structs.push(s);
                }
            }
            for imp in cp.impls {
                if impl_already_flattened(&seen_fns, &imp) {
                    continue;
                }
                if seen_impls.insert((imp.target.clone(), imp.trait_name.clone())) {
                    aug.impls.push(imp);
                }
            }
        }
    }

    // Auto-inject pure-FEF9 std::sync when concurrency primitives are used
    if needs.needs_sync {
        if let Some(sp) = load_std_source("sync") {
            for s in sp.structs {
                if seen_structs.insert(s.name.clone()) {
                    aug.structs.push(s);
                }
            }
            for imp in sp.impls {
                if impl_already_flattened(&seen_fns, &imp) {
                    continue;
                }
                if seen_impls.insert((imp.target.clone(), imp.trait_name.clone())) {
                    for m in &imp.methods { aug.fn_module.insert(m.name.clone(), "std::sync".into()); }
                    aug.impls.push(imp);
                }
            }
        }
    }

    // Auto-inject pure-FEF9 std::thread when JoinHandle or thread:: is used
    if needs.needs_thread {
        if let Some(tp) = load_std_source("thread") {
            for s in tp.structs {
                if seen_structs.insert(s.name.clone()) {
                    aug.structs.push(s);
                }
            }
            for imp in tp.impls {
                if impl_already_flattened(&seen_fns, &imp) {
                    continue;
                }
                if seen_impls.insert((imp.target.clone(), imp.trait_name.clone())) {
                    for m in &imp.methods { aug.fn_module.insert(m.name.clone(), "std::thread".into()); }
                    aug.impls.push(imp);
                }
            }
            for f in tp.functions {
                if seen_fns.insert(f.name.clone()) {
                    aug.fn_module.insert(f.name.clone(), "std::thread".into());
                    aug.functions.push(f);
                }
            }
        }
    }

    // Auto-inject pure-FEF9 std::string when `String` or `@json` is used
    let has_json = needs.has_json;
    let needs_string = has_json || needs.needs_string;
    if needs_string && !seen_structs.contains("String") {
        if let Some(sp) = load_std_source("string") {
            for f in &sp.functions {
                aug.fn_module.insert(f.name.clone(), "std::string".into());
                seen_fns.insert(f.name.clone());
            }
            for imp in &sp.impls {
                if !impl_already_flattened(&seen_fns, imp) {
                    for m in &imp.methods { aug.fn_module.insert(m.name.clone(), "std::string".into()); }
                    seen_impls.insert((imp.target.clone(), imp.trait_name.clone()));
                    aug.impls.push(imp.clone());
                }
            }
            for s in &sp.structs { seen_structs.insert(s.name.clone()); }
            aug.structs.extend(sp.structs);
            aug.functions.extend(sp.functions);
        }
    }

    // Auto-inject pure-FEF9 std::collections when `Box`, `Vec`, `HashMap`, or `@json` is used
    let needs_coll = has_json || needs.needs_coll;
    if needs_coll {
        if let Some(cp) = load_std_source("collections") {
            for s in cp.structs {
                if seen_structs.insert(s.name.clone()) {
                    aug.structs.push(s);
                }
            }
            for imp in cp.impls {
                if impl_already_flattened(&seen_fns, &imp) {
                    continue;
                }
                if seen_impls.insert((imp.target.clone(), imp.trait_name.clone())) {
                    for m in &imp.methods { aug.fn_module.insert(m.name.clone(), "std::collections".into()); }
                    aug.impls.push(imp);
                }
            }
        }
    }

    // Auto-inject pure-FEF9 std::arena when `Arena`, `ArenaRef`, `ByteArena`, or `ArenaBytes` is used
    let needs_arena = needs.needs_arena;
    if needs_arena {
        if let Some(ap) = load_std_source("arena") {
            for st in ap.statics {
                if seen_statics.insert(st.name.clone()) {
                    aug.statics.push(st);
                }
            }
            for s in ap.structs {
                if seen_structs.insert(s.name.clone()) {
                    aug.structs.push(s);
                }
            }
            for imp in ap.impls {
                if impl_already_flattened(&seen_fns, &imp) {
                    continue;
                }
                if seen_impls.insert((imp.target.clone(), imp.trait_name.clone())) {
                    for m in &imp.methods { aug.fn_module.insert(m.name.clone(), "std::arena".into()); }
                    aug.impls.push(imp);
                }
            }
            for f in ap.functions {
                if seen_fns.insert(f.name.clone()) {
                    aug.fn_module.insert(f.name.clone(), "std::arena".into());
                    aug.functions.push(f);
                }
            }
        }
    }

    // Wire reflection.rs `@json` derive methods for every `@json` struct!
    if has_json {
        let helpers = load_json_derive_helpers();
        for hf in helpers.functions {
            if seen_fns.insert(hf.name.clone()) {
                aug.fn_module.insert(hf.name.clone(), "std::json_derive".into());
                aug.functions.push(hf);
            }
        }
        let json_structs: Vec<StructDecl> = aug.structs.iter().filter(|s| s.is_json && s.generics.is_empty()).cloned().collect();
        for js in json_structs {
            let derived = synthesize_json_methods(&js);
            for m in derived {
                if seen_fns.insert(m.name.clone()) {
                    aug.fn_module.insert(m.name.clone(), aug.item_origins.get(&js.name).map(|(md, _)| md.clone()).unwrap_or_else(|| "root".into()));
                    aug.functions.push(m);
                }
            }
        }
    }

    let mut mono = AstMono::new(&aug);
    let empty_t = HashMap::new();
    let empty_c = HashMap::new();

    let orig_structs = mono.concrete_structs.clone();
    mono.concrete_structs.clear();
    mono.concrete_struct_map.clear();
    for s in orig_structs {
        let fields = s.fields.iter().map(|f| StructFieldDecl { is_pub: f.is_pub, name: f.name.clone(), ty: mono.sub_type(&f.ty, &empty_t, &empty_c, 0) }).collect();
        let ns = StructDecl { fields, ..s };
        mono.concrete_struct_map.insert(ns.name.clone(), ns.clone());
        mono.concrete_structs.push(ns);
    }

    let orig_enums = mono.concrete_enums.clone();
    mono.concrete_enums.clear();
    mono.concrete_enum_map.clear();
    for e in orig_enums {
        let variants = e.variants.iter().map(|v| EnumVariantDecl {
            name: v.name.clone(),
            payload: match &v.payload {
                VariantPayload::Unit => VariantPayload::Unit,
                VariantPayload::Tuple(ts) => VariantPayload::Tuple(ts.iter().map(|t| mono.sub_type(t, &empty_t, &empty_c, 0)).collect()),
                VariantPayload::Struct(fs) => VariantPayload::Struct(fs.iter().map(|f| StructFieldDecl { is_pub: f.is_pub, name: f.name.clone(), ty: mono.sub_type(&f.ty, &empty_t, &empty_c, 0) }).collect()),
            },
            value: v.value,
        }).collect();
        let ne = EnumDecl { variants, ..e };
        mono.concrete_enum_map.insert(ne.name.clone(), ne.clone());
        mono.concrete_enums.push(ne);
    }

    let orig_fns_len = mono.concrete_fns.len();
    for i in 0..orig_fns_len {
        let f = mono.concrete_fns[i].clone();
        let params: Vec<(String, TypeExpr)> = f.params.iter().map(|(n, t)| (n.clone(), mono.sub_type(t, &empty_t, &empty_c, 0))).collect();
        let ret_type = mono.sub_type(&f.ret_type, &empty_t, &empty_c, 0);
        mono.concrete_fn_sigs.insert(f.name.clone(), (params.clone(), ret_type.clone()));
        mono.concrete_fns[i].params = params;
        mono.concrete_fns[i].ret_type = ret_type;
    }

    let mut idx = 0;
    while idx < mono.concrete_fns.len() {
        let f = mono.concrete_fns[idx].clone();
        mono.cur_module = mono.fn_module.get(&f.name).cloned().unwrap_or_else(|| "root".into());
        let mut locals: HashMap<String, TypeExpr> = f.params.iter().cloned().collect();
        let pre_conds = f.pre_conds.iter().map(|e| mono.rewrite_expr(e, &empty_t, &empty_c, &mut locals, Some(&TypeExpr::Bool), 0)).collect();
        let stmts = mono.rewrite_stmts(&f.stmts, &empty_t, &empty_c, &mut locals, &f.ret_type, 0);
        let post_conds = f.post_conds.iter().map(|(rn, e)| (rn.clone(), mono.rewrite_expr(e, &empty_t, &empty_c, &mut locals, Some(&TypeExpr::Bool), 0))).collect();
        mono.concrete_fns[idx].pre_conds = pre_conds;
        mono.concrete_fns[idx].stmts = stmts;
        mono.concrete_fns[idx].post_conds = post_conds;
        idx += 1;
    }

    if !mono.errors.is_empty() {
        return Err(mono.errors);
    }

    Ok(Program {
        module_path: aug.module_path,
        imports: aug.imports,
        submodules: aug.submodules,
        consts: aug.consts,
        statics: aug.statics,
        structs: mono.concrete_structs,
        enums: mono.concrete_enums,
        traits: aug.traits,
        extern_fns: aug.extern_fns,
        impls: Vec::new(),
        functions: mono.concrete_fns,
        source_files: aug.source_files,
        item_origins: mono.item_origins,
        field_origins: mono.field_origins,
        fn_module: mono.fn_module,
    })
}
