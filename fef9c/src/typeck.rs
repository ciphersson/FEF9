use std::collections::{HashMap, HashSet};
use serde::Serialize;
use crate::monomorph::monomorphize_program;
use crate::{EnumDecl, Expr, FnDecl, Pattern, Program, Stmt, StructDecl, TypeExpr, VariantPayload};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Ty {
    IntLit,
    FloatLit,
    I8, I16, I32, I64, I128,
    U8, U16, U32, U64, U128,
    BitInt { bits: u16, signed: bool },
    F32, F64, Bool, Unit,
    Ptr(String), // inner summary or "any"
    Slice(Box<Ty>, bool),
    StrSlice,
    FnPtr(Vec<Ty>, Box<Ty>),
    Array(Box<Ty>, usize),
    Matrix(Box<Ty>, usize, usize),
    Generic(String),
    Named(String),
    Unknown,
}

impl Ty {
    pub fn from_ast(t: &TypeExpr) -> Self {
        match t {
            TypeExpr::I8 => Ty::I8,
            TypeExpr::I16 => Ty::I16,
            TypeExpr::I32 => Ty::I32,
            TypeExpr::I64 | TypeExpr::Isize => Ty::I64,
            TypeExpr::I128 => Ty::I128,
            TypeExpr::U8 => Ty::U8,
            TypeExpr::U16 => Ty::U16,
            TypeExpr::U32 => Ty::U32,
            TypeExpr::U64 | TypeExpr::Usize => Ty::U64,
            TypeExpr::U128 => Ty::U128,
            TypeExpr::BitInt { bits, signed } => Ty::BitInt { bits: *bits, signed: *signed },
            TypeExpr::F32 => Ty::F32,
            TypeExpr::F64 => Ty::F64,
            TypeExpr::Bool => Ty::Bool,
            TypeExpr::Void => Ty::Unit,
            TypeExpr::Ptr(inner) => match inner.as_ref() {
                TypeExpr::Named(n) => Ty::Ptr(n.clone()),
                TypeExpr::I8 => Ty::Ptr("i8".into()),
                TypeExpr::I16 => Ty::Ptr("i16".into()),
                TypeExpr::I32 => Ty::Ptr("i32".into()),
                TypeExpr::I64 | TypeExpr::Isize => Ty::Ptr("i64".into()),
                TypeExpr::I128 => Ty::Ptr("i128".into()),
                TypeExpr::U8 => Ty::Ptr("u8".into()),
                TypeExpr::U16 => Ty::Ptr("u16".into()),
                TypeExpr::U32 => Ty::Ptr("u32".into()),
                TypeExpr::U64 | TypeExpr::Usize => Ty::Ptr("u64".into()),
                TypeExpr::U128 => Ty::Ptr("u128".into()),
                TypeExpr::F32 => Ty::Ptr("f32".into()),
                TypeExpr::F64 => Ty::Ptr("f64".into()),
                TypeExpr::Bool => Ty::Ptr("bool".into()),
                _ => Ty::Ptr("any".into()),
            },
            TypeExpr::Slice { elem, is_mut } => Ty::Slice(Box::new(Ty::from_ast(elem)), *is_mut),
            TypeExpr::StrSlice => Ty::StrSlice,
            TypeExpr::FnPtr { params, ret } => Ty::FnPtr(
                params.iter().map(Ty::from_ast).collect(),
                Box::new(Ty::from_ast(ret)),
            ),
            TypeExpr::Array { elem, len, .. } => Ty::Array(Box::new(Ty::from_ast(elem)), *len),
            TypeExpr::Matrix { elem, rows, cols, .. } => Ty::Matrix(Box::new(Ty::from_ast(elem)), *rows, *cols),
            TypeExpr::Generic { name, .. } => Ty::Generic(name.clone()),
            TypeExpr::ConstInt(_) => Ty::IntLit,
            TypeExpr::Named(n) => Ty::Named(n.clone()),
        }
    }

    pub fn is_int(&self) -> bool {
        matches!(
            self,
            Ty::IntLit
                | Ty::I8 | Ty::I16 | Ty::I32 | Ty::I64 | Ty::I128
                | Ty::U8 | Ty::U16 | Ty::U32 | Ty::U64 | Ty::U128
                | Ty::BitInt { .. }
        )
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Ty::FloatLit | Ty::F32 | Ty::F64)
    }

    pub fn is_ptr(&self) -> bool {
        matches!(self, Ty::Ptr(_))
    }

    fn compatible(&self, other: &Ty) -> bool {
        if *self == Ty::Unknown || *other == Ty::Unknown || self == other {
            return true;
        }
        // Untyped integer literals adapt to any integer type
        if (*self == Ty::IntLit && other.is_int()) || (*other == Ty::IntLit && self.is_int()) {
            return true;
        }
        // Untyped float literals adapt to f32 or f64; f32 and f64 remain strictly distinct!
        if (*self == Ty::FloatLit && matches!(other, Ty::F32 | Ty::F64))
            || (*other == Ty::FloatLit && matches!(self, Ty::F32 | Ty::F64))
        {
            return true;
        }
        // Pointers to different inner types are compatible with opaque ptr
        if self.is_ptr() && other.is_ptr() {
            return true;
        }
        // Function pointer compatibility with fn address literal
        if (matches!(self, Ty::FnPtr(_, _)) && matches!(other, Ty::Ptr(s) if s == "fn" || s == "any"))
            || (matches!(other, Ty::FnPtr(_, _)) && matches!(self, Ty::Ptr(s) if s == "fn" || s == "any"))
        {
            return true;
        }
        // Array/Matrix decay to ptr cleanly for FFI/kernel buffers
        if (matches!(self, Ty::Array(_, _) | Ty::Matrix(_, _, _)) && other.is_ptr())
            || (self.is_ptr() && matches!(other, Ty::Array(_, _) | Ty::Matrix(_, _, _)))
        {
            return true;
        }
        // Array/Matrix element-wise compatibility (so [0; 64] adapts to u64[64]/u8[256] and [..] initializes f64[M,N])
        if let (Ty::Array(e1, l1), Ty::Array(e2, l2)) = (self, other) {
            return (l1 == l2 || *l1 == 0 || *l2 == 0) && e1.compatible(e2);
        }
        if let (Ty::Matrix(em, r, c), Ty::Array(ea, la))
        | (Ty::Array(ea, la), Ty::Matrix(em, r, c)) = (self, other)
        {
            return (*r * *c == *la) && em.compatible(ea);
        }
        // Slice compatibility (mut -> immut, array -> slice)
        if let (Ty::Slice(e1, _), Ty::Slice(e2, _)) = (self, other) {
            return e1.compatible(e2);
        }
        if let (Ty::Slice(es, _), Ty::Array(ea, _)) | (Ty::Array(ea, _), Ty::Slice(es, _)) = (self, other) {
            return es.compatible(ea);
        }
        // String literal ptr("u8") -> &str fat pointer
        if (*self == Ty::StrSlice && matches!(other, Ty::Ptr(s) if s == "u8" || s == "any"))
            || (*other == Ty::StrSlice && matches!(self, Ty::Ptr(s) if s == "u8" || s == "any"))
        {
            return true;
        }
        // Generic Result/Option compatibility
        if matches!(self, Ty::Generic(_)) || matches!(other, Ty::Generic(_)) {
            return true;
        }
        false
    }

    fn assign_compatible(&self, other: &Ty) -> bool {
        if self.compatible(other) {
            return true;
        }
        // Allow integer width assignment only for compatible integer kinds when needed? No, strict!
        // Generic Result/Option compatibility
        if matches!(self, Ty::Generic(_)) || matches!(other, Ty::Generic(_)) {
            return true;
        }
        false
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TypeError {
    pub code: &'static str,
    pub severity: &'static str,
    pub stage: &'static str,
    pub function: String,
    pub message: String,
}

struct FnSig {
    param_count: usize,
    param_types: Vec<Ty>,
    is_variadic: bool,
    ret: Ty,
}

#[derive(Clone)]
struct VarInfo {
    ty: Ty,
    is_mut: bool,
}

pub struct TypeChecker {
    fns: HashMap<String, FnSig>,
    structs: HashMap<String, HashMap<String, Ty>>,
    enums: HashMap<String, Vec<String>>,
    enum_decls: HashMap<String, EnumDecl>,
    globals: HashMap<String, VarInfo>,
    item_origins: HashMap<String, (String, bool)>,
    field_origins: HashMap<(String, String), (String, bool)>,
    fn_module: HashMap<String, String>,
    send_impls: HashSet<String>,
    cur_module: String,
    cur_ret_ty: Ty,
    errors: Vec<TypeError>,
}

impl Default for TypeChecker {
    fn default() -> Self {
        Self::new()
    }
}

impl TypeChecker {
    pub fn new() -> Self {
        let mut fns = HashMap::new();
        let any_ptr = Ty::Ptr("any".into());
        let builtins: &[(&str, usize, Ty)] = &[
            ("mmio_write32", 2, Ty::Unit),
            ("mmio_read32", 1, Ty::U32),
            ("mmio_write8", 2, Ty::Unit),
            ("mmio_read8", 1, Ty::U8),
            ("mem_write64", 2, Ty::Unit),
            ("mem_read64", 1, Ty::U64),
            ("mem_write32", 2, Ty::Unit),
            ("mem_read32", 1, Ty::U32),
            ("mem_write16", 2, Ty::Unit),
            ("mem_read16", 1, Ty::U16),
            ("mem_write8", 2, Ty::Unit),
            ("mem_read8", 1, Ty::U8),
            ("ptr_read_u8", 2, Ty::U8),
            ("ptr_write_u8", 3, Ty::Unit),
            ("ptr_read_u32", 2, Ty::U32),
            ("ptr_write_u32", 3, Ty::Unit),
            ("ptr_read_u64", 2, Ty::U64),
            ("ptr_write_u64", 3, Ty::Unit),
            ("ptr_read_f64", 2, Ty::F64),
            ("ptr_write_f64", 3, Ty::Unit),
            ("ptr_read_f32", 2, Ty::F32),
            ("ptr_write_f32", 3, Ty::Unit),
            ("ptr_add", 2, any_ptr.clone()),
            ("ptr_to_u64", 1, Ty::U64),
            ("u64_to_ptr", 1, any_ptr.clone()),
            ("alloc_bytes", 1, any_ptr.clone()),
            ("alloc_uninit", 1, any_ptr.clone()),
            ("realloc_bytes", 2, any_ptr.clone()),
            ("memcpy_bytes", 3, Ty::Unit),
            ("memcmp_bytes", 3, Ty::I32),
            ("cstr_len", 1, Ty::I64),
            ("str_slice_from_raw", 2, Ty::StrSlice),
            ("free_bytes", 1, Ty::Unit),
            ("arena_trap", 1, Ty::Unit),
            ("matmul_f64", 4, Ty::Unit),
            ("matmul_f64_colmajor", 4, Ty::Unit),
            ("matmul_f32", 4, Ty::Unit),
            ("cpu_dispatch_tier", 0, Ty::I32),
            ("sqrt", 1, Ty::F64),
            ("rsqrt", 1, Ty::F64),
            ("fabs", 1, Ty::F64),
            ("floor", 1, Ty::F64),
            ("ceil", 1, Ty::F64),
            ("sin", 1, Ty::F64),
            ("cos", 1, Ty::F64),
            ("exp", 1, Ty::F64),
            ("log", 1, Ty::F64),
            ("pow", 2, Ty::F64),
            ("fma", 3, Ty::F64),
            ("min_f64", 2, Ty::F64),
            ("max_f64", 2, Ty::F64),
            ("sqrt_f32", 1, Ty::F32),
            ("fabs_f32", 1, Ty::F32),
            ("floor_f32", 1, Ty::F32),
            ("ceil_f32", 1, Ty::F32),
            ("sin_f32", 1, Ty::F32),
            ("cos_f32", 1, Ty::F32),
            ("exp_f32", 1, Ty::F32),
            ("log_f32", 1, Ty::F32),
            ("pow_f32", 2, Ty::F32),
            ("fma_f32", 3, Ty::F32),
            ("min_f32", 2, Ty::F32),
            ("max_f32", 2, Ty::F32),
            ("file_size", 1, Ty::I64),
            ("file_read_all", 2, any_ptr.clone()),
            ("file_write_all", 3, Ty::I32),
            ("checked_add_i64", 3, Ty::I64),
            ("atomic_load_i64", 1, Ty::I64),
            ("atomic_store_i64", 2, Ty::Unit),
            ("atomic_add_i64", 2, Ty::I64),
            ("atomic_sub_i64", 2, Ty::I64),
            ("atomic_xchg_i64", 2, Ty::I64),
            ("atomic_cas_i64", 3, Ty::Bool),
            ("atomic_fence", 0, Ty::Unit),
            ("thread_spawn", 2, any_ptr.clone()),
            ("thread_join", 1, Ty::I64),
            ("thread_sleep_ms", 1, Ty::Unit),
            ("thread_yield", 0, Ty::Unit),
            ("mutex_new", 0, any_ptr.clone()),
            ("mutex_lock", 1, Ty::Unit),
            ("mutex_unlock", 1, Ty::Unit),
            ("mutex_free", 1, Ty::Unit),
            ("rwlock_new", 0, any_ptr.clone()),
            ("rwlock_read_lock", 1, Ty::Unit),
            ("rwlock_read_unlock", 1, Ty::Unit),
            ("rwlock_write_lock", 1, Ty::Unit),
            ("rwlock_write_unlock", 1, Ty::Unit),
            ("rwlock_free", 1, Ty::Unit),
            ("block_on", 1, Ty::Unknown),
            ("time_monotonic_ns", 0, Ty::I64),
            ("time_unix_secs", 0, Ty::I64),
            ("time_sleep_ms", 1, Ty::Unit),
            ("fs_open", 2, any_ptr.clone()),
            ("fs_close", 1, Ty::I32),
            ("fs_read", 3, Ty::I64),
            ("fs_write", 3, Ty::I64),
            ("fs_seek", 3, Ty::I64),
            ("fs_flush", 1, Ty::I32),
            ("fs_exists", 1, Ty::Bool),
            ("fs_is_dir", 1, Ty::Bool),
            ("fs_remove_file", 1, Ty::Bool),
            ("fs_mkdir", 1, Ty::Bool),
            ("fs_list_dir", 1, any_ptr.clone()),
            ("io_write_stdout", 2, Ty::I64),
            ("io_write_stderr", 2, Ty::I64),
            ("io_read_stdin", 2, Ty::I64),
            ("env_get", 1, any_ptr.clone()),
            ("env_set", 2, Ty::Bool),
            ("env_current_dir", 0, any_ptr.clone()),
            ("env_temp_dir", 0, any_ptr.clone()),
            ("env_args_raw", 0, any_ptr.clone()),
            ("proc_run_capture", 2, any_ptr.clone()),
            ("proc_exit", 1, Ty::Unit),
            ("os_rand_bytes", 2, Ty::Bool),
            ("os_rand_u64", 0, Ty::U64),
            ("net_tcp_listen", 2, Ty::I64),
            ("net_tcp_local_port", 1, Ty::I32),
            ("net_tcp_accept", 1, Ty::I64),
            ("net_tcp_connect", 2, Ty::I64),
            ("net_tcp_read", 3, Ty::I64),
            ("net_tcp_write", 3, Ty::I64),
            ("net_tcp_close", 1, Ty::I32),
            ("net_udp_bind", 2, Ty::I64),
            ("net_udp_send_to", 5, Ty::I64),
            ("net_udp_recv_from", 4, Ty::I64),
            ("net_udp_close", 1, Ty::I32),
            ("net_dns_resolve_v4", 3, Ty::I64),
            ("tls_https_get", 4, any_ptr.clone()),
            ("dsb", 0, Ty::Unit),
            ("wfe", 0, Ty::Unit),
            ("nop", 0, Ty::Unit),
            ("read_cntpct", 0, Ty::U64),
            ("read_cntfrq", 0, Ty::U64),
            ("print_i64", 1, Ty::Unit),
            ("print_u64", 1, Ty::Unit),
            ("print_i128", 1, Ty::Unit),
            ("print_u128", 1, Ty::Unit),
            ("print_f64", 1, Ty::Unit),
            ("print_f64_fixed", 2, Ty::Unit),
            ("print_f32", 1, Ty::Unit),
            ("print_f32_fixed", 2, Ty::Unit),
            ("print_hex", 1, Ty::Unit),
            ("print_str", 1, Ty::Unit),
            ("println_str", 1, Ty::Unit),
            ("print_str_slice", 1, Ty::Unit),
            ("println_str_slice", 1, Ty::Unit),
            ("Ok", 1, Ty::Generic("Result".into())),
            ("Err", 1, Ty::Generic("Result".into())),
            ("Some", 1, Ty::Generic("Option".into())),
        ];
        for &(name, arity, ref ret) in builtins {
            fns.insert(
                name.into(),
                FnSig { param_count: arity, param_types: Vec::new(), is_variadic: false, ret: ret.clone() },
            );
        }
        Self {
            fns,
            structs: HashMap::new(),
            enums: HashMap::new(),
            enum_decls: HashMap::new(),
            globals: HashMap::new(),
            item_origins: HashMap::new(),
            field_origins: HashMap::new(),
            fn_module: HashMap::new(),
            send_impls: HashSet::new(),
            cur_module: "root".into(),
            cur_ret_ty: Ty::Unit,
            errors: Vec::new(),
        }
    }

    pub fn check_program(mut self, program: &Program) -> Vec<TypeError> {
        let concrete = match monomorphize_program(program) {
            Ok(p) => p,
            Err(merrs) => {
                for me in merrs {
                    self.errors.push(TypeError {
                        code: me.code,
                        severity: me.severity,
                        stage: me.stage,
                        function: me.symbol,
                        message: me.message,
                    });
                }
                return self.errors;
            }
        };
        let program = &concrete;
        self.item_origins = program.item_origins.clone();
        self.field_origins = program.field_origins.clone();
        self.fn_module = program.fn_module.clone();
        self.send_impls.clear();
        for imp in &program.impls {
            if imp.trait_name.as_deref() == Some("Send") {
                self.send_impls.insert(imp.target.clone());
            }
        }
        for s in &program.structs {
            let mut flds = HashMap::new();
            for f in &s.fields {
                flds.insert(f.name.clone(), Ty::from_ast(&f.ty));
            }
            self.structs.insert(s.name.clone(), flds);
        }
        for e in &program.enums {
            let vars = e.variants.iter().map(|v| v.name.clone()).collect();
            self.enums.insert(e.name.clone(), vars);
            self.enum_decls.insert(e.name.clone(), e.clone());
        }
        for c in &program.consts {
            self.globals.insert(c.name.clone(), VarInfo { ty: Ty::from_ast(&c.ty), is_mut: false });
        }
        for st in &program.statics {
            self.globals.insert(st.name.clone(), VarInfo { ty: Ty::from_ast(&st.ty), is_mut: st.is_mut });
        }
        for ef in &program.extern_fns {
            self.fns.insert(
                ef.name.clone(),
                FnSig {
                    param_count: ef.params.len(),
                    param_types: ef.params.iter().map(|(_, t)| Ty::from_ast(t)).collect(),
                    is_variadic: ef.is_variadic,
                    ret: Ty::from_ast(&ef.ret_type),
                },
            );
        }
        for f in program.all_functions() {
            if self.fns.contains_key(&f.name) {
                self.err(&f.name, "E0301", format!("Duplicate function `{}`", f.name));
                continue;
            }
            self.fns.insert(
                f.name.clone(),
                FnSig {
                    param_count: f.params.len(),
                    param_types: f.params.iter().map(|(_, t)| Ty::from_ast(t)).collect(),
                    is_variadic: false,
                    ret: Ty::from_ast(&f.ret_type),
                },
            );
        }
        for f in program.all_functions() {
            self.check_fn(f);
        }
        self.errors
    }

    fn check_fn(&mut self, f: &FnDecl) {
        let mut env = self.globals.clone();
        for (p, ty) in &f.params {
            // Pointer parameters may mutate pointee; scalar param binding itself is mutable for FEF9 convenience
            env.insert(p.clone(), VarInfo { ty: Ty::from_ast(ty), is_mut: true });
        }
        let expected_ret = Ty::from_ast(&f.ret_type);
        self.cur_ret_ty = expected_ret.clone();
        self.cur_module = self.fn_module.get(&f.name).cloned().unwrap_or_else(|| "root".into());
        for pre in &f.pre_conds {
            self.check_expr(&f.name, pre, &env);
        }
        self.check_block(&f.name, &f.stmts, &mut env, &expected_ret);
        for (res_name, post) in &f.post_conds {
            let mut penv = env.clone();
            if let Some(rn) = res_name {
                penv.insert(rn.clone(), VarInfo { ty: expected_ret.clone(), is_mut: false });
            }
            self.check_expr(&f.name, post, &penv);
        }
    }

    fn is_target_mutable(&self, target: &Expr, env: &HashMap<String, VarInfo>) -> bool {
        match target {
            Expr::Ident(n) => env.get(n).map(|v| v.is_mut).unwrap_or(true),
            Expr::Field { base, .. } | Expr::Index { base, .. } | Expr::MultiIndex { base, .. } => {
                // Allow writing through pointers, mutable slices, or mutable bindings
                match env.get(root_ident(base).unwrap_or("")) {
                    Some(v) if v.ty.is_ptr() || matches!(v.ty, Ty::Slice(_, true)) => true,
                    Some(v) if matches!(v.ty, Ty::Slice(_, false)) => false,
                    Some(v) => v.is_mut,
                    None => true,
                }
            }
            Expr::Unary { op: "*", .. } => true,
            _ => true,
        }
    }

    fn check_block(&mut self, fn_name: &str, stmts: &[Stmt], env: &mut HashMap<String, VarInfo>, expected_ret: &Ty) {
        for s in stmts {
            match s {
                Stmt::Let { name, is_mut, ty, value } => {
                    let vt = self.check_expr(fn_name, value, env);
                    let final_ty = match ty {
                        Some(t) => {
                            let ann = Ty::from_ast(t);
                            if !ann.assign_compatible(&vt) {
                                self.err(
                                    fn_name,
                                    "E0305",
                                    format!("Type mismatch initializing `{}`: expected `{:?}`, found `{:?}`", name, ann, vt),
                                );
                            }
                            ann
                        }
                        None => match vt {
                            Ty::IntLit => Ty::I64,
                            Ty::FloatLit => Ty::F64,
                            Ty::Array(el, len) => {
                                let concreted = match *el {
                                    Ty::IntLit => Ty::I64,
                                    Ty::FloatLit => Ty::F64,
                                    other => other,
                                };
                                Ty::Array(Box::new(concreted), len)
                            }
                            other => other,
                        },
                    };
                    env.insert(name.clone(), VarInfo { ty: final_ty, is_mut: *is_mut });
                }
                Stmt::Assign { target, value, .. } => {
                    let lt = self.check_expr(fn_name, target, env);
                    let rt = self.check_expr(fn_name, value, env);
                    if !self.is_target_mutable(target, env) {
                        let tname = root_ident(target).unwrap_or("<target>");
                        self.err(
                            fn_name,
                            "E0308",
                            format!("Cannot assign to immutable binding `{}` (use `let mut`)", tname),
                        );
                    }
                    if !lt.assign_compatible(&rt) {
                        self.err(
                            fn_name,
                            "E0305",
                            format!("Type mismatch assigning `{:?}` to `{:?}`", rt, lt),
                        );
                    }
                }
                Stmt::Expr(e) => {
                    self.check_expr(fn_name, e, env);
                }
                Stmt::If { cond, then_body, else_body } => {
                    self.check_expr(fn_name, cond, env);
                    self.check_block(fn_name, then_body, &mut env.clone(), expected_ret);
                    self.check_block(fn_name, else_body, &mut env.clone(), expected_ret);
                }
                Stmt::While { cond, body } => {
                    self.check_expr(fn_name, cond, env);
                    self.check_block(fn_name, body, &mut env.clone(), expected_ret);
                }
                Stmt::Loop { body } | Stmt::Unsafe(body) => {
                    self.check_block(fn_name, body, &mut env.clone(), expected_ret);
                }
                Stmt::Arena { name, size_bytes, body } => {
                    self.check_expr(fn_name, size_bytes, env);
                    let mut inner = env.clone();
                    inner.insert(name.clone(), VarInfo { ty: Ty::Named("__Arena".into()), is_mut: true });
                    self.check_block(fn_name, body, &mut inner, expected_ret);
                }
                Stmt::For { var, start, end, body } => {
                    let st = self.check_expr(fn_name, start, env);
                    self.check_expr(fn_name, end, env);
                    let mut inner = env.clone();
                    let iter_ty = if st.is_int() && st != Ty::IntLit { st } else { Ty::I64 };
                    inner.insert(var.clone(), VarInfo { ty: iter_ty, is_mut: false });
                    self.check_block(fn_name, body, &mut inner, expected_ret);
                }
                Stmt::Match { expr, arms } => {
                    let scrut_ty = self.check_expr(fn_name, expr, env);
                    self.check_match_arms(fn_name, &scrut_ty, arms, env, expected_ret);
                }
                Stmt::Return(Some(e)) => {
                    let rt = self.check_expr(fn_name, e, env);
                    if *expected_ret == Ty::Unit {
                        self.err(
                            fn_name,
                            "E0309",
                            format!("Function `{}` returns void, cannot return `{:?}`", fn_name, rt),
                        );
                    } else if !expected_ret.compatible(&rt) {
                        self.err(
                            fn_name,
                            "E0309",
                            format!("Return type mismatch in `{}`: expected `{:?}`, found `{:?}`", fn_name, expected_ret, rt),
                        );
                    }
                }
                Stmt::Return(None) => {
                    if *expected_ret != Ty::Unit && *expected_ret != Ty::Unknown {
                        self.err(
                            fn_name,
                            "E0309",
                            format!("Missing return value in `{}` (expected `{:?}`)", fn_name, expected_ret),
                        );
                    }
                }
                Stmt::Break | Stmt::Continue => {}
            }
        }
    }

    fn check_expr(&mut self, fn_name: &str, expr: &Expr, env: &HashMap<String, VarInfo>) -> Ty {
        match expr {
            Expr::Int(_) => Ty::IntLit,
            Expr::Int128(_) => Ty::IntLit,
            Expr::Float(_) => Ty::FloatLit,
            Expr::Float32(_) => Ty::F32,
            Expr::Bool(_) => Ty::Bool,
            Expr::Char(_) => Ty::U8,
            Expr::Str(_) => Ty::Ptr("u8".into()),
            Expr::Ident(n) => {
                if let Some(v) = env.get(n) {
                    v.ty.clone()
                } else if self.fns.contains_key(n) {
                    Ty::Ptr("fn".into())
                } else {
                    self.err(fn_name, "E0302", format!("Undefined variable `{}`", n));
                    Ty::Unknown
                }
            }
            Expr::Path { base, member } => {
                if let Some((has_var, is_tagged)) = self.enum_decls.get(base).map(|edecl| {
                    (edecl.variants.iter().any(|v| v.name == *member), edecl.is_tagged_union())
                }) {
                    if !has_var {
                        self.err(fn_name, "E0306", format!("Unknown variant `{}::{}`", base, member));
                    }
                    if is_tagged {
                        Ty::Named(base.clone())
                    } else {
                        Ty::IntLit
                    }
                } else {
                    Ty::Unknown
                }
            }
            Expr::Unary { op, operand } => {
                let ot = self.check_expr(fn_name, operand, env);
                if matches!(operand.as_ref(), Expr::Slice { .. }) && (*op == "&" || *op == "&mut") {
                    if let Ty::Slice(elem, _) = ot {
                        return Ty::Slice(elem, *op == "&mut");
                    }
                    if ot == Ty::StrSlice {
                        return Ty::StrSlice;
                    }
                }
                match *op {
                    "&" | "&mut" => match ot {
                        Ty::Named(n) => Ty::Ptr(n),
                        Ty::I8 => Ty::Ptr("i8".into()),
                        Ty::I16 => Ty::Ptr("i16".into()),
                        Ty::I32 => Ty::Ptr("i32".into()),
                        Ty::I64 => Ty::Ptr("i64".into()),
                        Ty::I128 => Ty::Ptr("i128".into()),
                        Ty::U8 => Ty::Ptr("u8".into()),
                        Ty::U16 => Ty::Ptr("u16".into()),
                        Ty::U32 => Ty::Ptr("u32".into()),
                        Ty::U64 => Ty::Ptr("u64".into()),
                        Ty::U128 => Ty::Ptr("u128".into()),
                        Ty::F32 => Ty::Ptr("f32".into()),
                        Ty::F64 => Ty::Ptr("f64".into()),
                        Ty::Bool => Ty::Ptr("bool".into()),
                        _ => Ty::Ptr("any".into()),
                    },
                    "*" => match ot {
                        Ty::Ptr(s) => match s.as_str() {
                            "i8" => Ty::I8,
                            "i16" => Ty::I16,
                            "i32" => Ty::I32,
                            "i64" => Ty::I64,
                            "i128" => Ty::I128,
                            "u8" => Ty::U8,
                            "u16" => Ty::U16,
                            "u32" => Ty::U32,
                            "u64" => Ty::U64,
                            "u128" => Ty::U128,
                            "f32" => Ty::F32,
                            "f64" => Ty::F64,
                            "bool" => Ty::Bool,
                            "any" | "fn" => Ty::Unknown,
                            other => Ty::Named(other.to_string()),
                        },
                        other => other,
                    },
                    "!" => if ot == Ty::Bool { Ty::Bool } else { ot },
                    _ => ot,
                }
            }
            Expr::Binary { op, lhs, rhs } => {
                let l = self.check_expr(fn_name, lhs, env);
                let r = self.check_expr(fn_name, rhs, env);
                if *op == "@" {
                    if let (Ty::Matrix(el, r1, c1), Ty::Matrix(_, r2, c2)) = (&l, &r) {
                        if c1 != r2 {
                            self.err(
                                fn_name,
                                "E0310",
                                format!("Matrix dimension mismatch for '@': [{}, {}] @ [{}, {}]", r1, c1, r2, c2),
                            );
                        }
                        return Ty::Matrix(el.clone(), *r1, *c2);
                    }
                }
                match *op {
                    "==" | "!=" | "<" | "<=" | ">" | ">=" | "&&" | "||" => Ty::Bool,
                    _ => {
                        if l == Ty::IntLit {
                            r
                        } else if r == Ty::IntLit {
                            l
                        } else if l == Ty::FloatLit && matches!(r, Ty::F32 | Ty::F64) {
                            r
                        } else if r == Ty::FloatLit && matches!(l, Ty::F32 | Ty::F64) {
                            l
                        } else if l == Ty::Unknown {
                            r
                        } else {
                            l
                        }
                    }
                }
            }
            Expr::Cast { expr, ty } => {
                self.check_expr(fn_name, expr, env);
                Ty::from_ast(ty)
            }
            Expr::Try(inner) => {
                let it = self.check_expr(fn_name, inner, env);
                let ret = self.cur_ret_ty.clone();
                self.check_try_op(fn_name, &it, &ret)
            }
            Expr::Await(inner) => {
                self.check_expr(fn_name, inner, env)
            }
            Expr::Call { callee, args, .. } => {
                let mut arg_tys = Vec::with_capacity(args.len());
                for (_, a) in args {
                    arg_tys.push(self.check_expr(fn_name, a, env));
                }
                // Indirect call via local function-pointer variable
                if let Some(var) = env.get(callee) {
                    if let Ty::FnPtr(ref pts, ref ret) = var.ty {
                        if args.len() != pts.len() {
                            self.err(fn_name, "E0304", format!("Function pointer `{}` expects {} args, got {}", callee, pts.len(), args.len()));
                        }
                        return *ret.clone();
                    }
                }
                // Enforce cross-module visibility (E0316)
                if let Some((def_mod, is_pub)) = self.item_origins.get(callee).cloned() {
                    if !is_pub && def_mod != self.cur_module {
                        self.err(fn_name, "E0316", format!("Function `{}` is private to module `{}`", callee, def_mod));
                    }
                }
                // Accept monomorphized generic builtins (`ptr_read__*`, `ptr_write__*`, `drop_in_place__*`, `needs_drop__*`, `hash_key__*`, `eq_key__*`, `slice_from_raw__*`, `type_name__*`, `field_count__*`)
                if callee.starts_with("ptr_read__")
                    || callee.starts_with("ptr_write__")
                    || callee.starts_with("drop_in_place__")
                    || callee.starts_with("needs_drop__")
                    || callee.starts_with("slice_from_raw__")
                    || callee.starts_with("hash_key__")
                    || callee.starts_with("eq_key__")
                    || callee.starts_with("type_name__")
                    || callee.starts_with("field_count__")
                {
                    return if callee.starts_with("ptr_write__") || callee.starts_with("drop_in_place__") {
                        Ty::Unit
                    } else if callee.starts_with("needs_drop__") {
                        Ty::Bool
                    } else if callee.starts_with("hash_key__") {
                        Ty::U64
                    } else if callee.starts_with("eq_key__") {
                        Ty::Bool
                    } else if callee.starts_with("type_name__") {
                        Ty::StrSlice
                    } else if callee.starts_with("field_count__") {
                        Ty::I64
                    } else if callee.starts_with("slice_from_raw__") {
                        Ty::Slice(Box::new(Ty::Unknown), false)
                    } else {
                        Ty::Unknown
                    };
                }
                let sig_info = self.fns.get(callee).map(|s| (s.param_count, s.param_types.clone(), s.is_variadic, s.ret.clone()));
                match sig_info {
                    Some((param_count, param_types, is_variadic, ret)) => {
                        if !is_variadic && args.len() != param_count {
                            self.err(
                                fn_name,
                                "E0304",
                                format!("`{}` expects {} args, got {}", callee, param_count, args.len()),
                            );
                        } else if is_variadic && args.len() < param_count {
                            self.err(
                                fn_name,
                                "E0304",
                                format!("`{}` expects at least {} args, got {}", callee, param_count, args.len()),
                            );
                        }
                        for (pt, at) in param_types.iter().zip(arg_tys.iter()) {
                            if matches!(pt, Ty::FnPtr(..))
                                && matches!(at, Ty::Named(n) if n.starts_with("__Closure_"))
                            {
                                self.err(
                                    fn_name,
                                    "E0305",
                                    format!(
                                        "Cannot pass capturing closure to `fn(...)` pointer parameter of `{}`; capturing closures cannot convert to raw function pointers",
                                        callee
                                    ),
                                );
                            }
                        }
                        ret
                    }
                    None => {
                        self.err(fn_name, "E0303", format!("Undefined function `{}`", callee));
                        Ty::Unknown
                    }
                }
            }
            Expr::MethodCall { receiver, method, args } => {
                let rt = self.check_expr(fn_name, receiver, env);
                for (_, a) in args {
                    self.check_expr(fn_name, a, env);
                }
                if rt == Ty::Named("__Arena".into()) && method == "alloc" {
                    return Ty::Ptr("u8".into());
                }
                if rt == Ty::Named("__Arena".into()) && method == "reset" {
                    return Ty::Unit;
                }
                let struct_name = match &rt {
                    Ty::Named(n) | Ty::Ptr(n) if n != "any" && n != "u8" && n != "fn" => Some(n.clone()),
                    _ => None,
                };
                if let Some(sn) = struct_name {
                    if sn.starts_with("Arena__") && matches!(method.as_str(), "get" | "get_checked") {
                        let elem_name = sn.strip_prefix("Arena__").unwrap_or("");
                        if self.is_droppable_name(elem_name, 0) {
                            self.err(
                                fn_name,
                                "E0407",
                                format!(
                                    "Cannot copy droppable type `{}` out of `Arena<{}>` via `{}`; use `as_slice()` instead",
                                    elem_name, elem_name, method
                                ),
                            );
                        }
                    }
                    if method == "send" && sn.starts_with("Channel__") {
                        let elem_name = sn.strip_prefix("Channel__").unwrap_or("");
                        if !self.is_send_mangled(elem_name) {
                            self.err(
                                fn_name,
                                "E0505",
                                format!(
                                    "Type `{}` does not implement `Send` and cannot be sent across `Channel`",
                                    elem_name
                                ),
                            );
                        }
                    }
                    let mangled = format!("{}__{}", sn, method);
                    let sig_info = self.fns.get(&mangled).map(|s| (s.param_count, s.ret.clone()));
                    match sig_info {
                        Some((param_count, ret)) => {
                            if args.len() + 1 != param_count {
                                self.err(
                                    fn_name,
                                    "E0304",
                                    format!("`{}.{}` expects {} args, got {}", sn, method, param_count.saturating_sub(1), args.len()),
                                );
                            }
                            return ret;
                        }
                        None => {
                            self.err(fn_name, "E0303", format!("Undefined method `{}::{}`", sn, method));
                            return Ty::Unknown;
                        }
                    }
                }
                self.err(fn_name, "E0303", format!("Cannot call method `{}` on type `{:?}`", method, rt));
                Ty::Unknown
            }
            Expr::Field { base, field } => {
                let bt = self.check_expr(fn_name, base, env);
                if matches!(bt, Ty::Slice(_, _) | Ty::StrSlice) {
                    return match field.as_str() {
                        "len" => Ty::I64,
                        "ptr" => Ty::Ptr("any".into()),
                        _ => {
                            self.err(fn_name, "E0306", format!("Unknown field `{}` on slice (expected `len` or `ptr`)", field));
                            Ty::Unknown
                        }
                    };
                }
                let sname_opt = match bt {
                    Ty::Named(s) => Some(s),
                    Ty::Ptr(s) if s != "any" && s != "u8" && s != "fn" => Some(s),
                    _ => None,
                };
                if let Some(sname) = sname_opt {
                    if let Some((def_mod, is_pub)) = self.field_origins.get(&(sname.clone(), field.clone())).cloned() {
                        if !is_pub && def_mod != self.cur_module {
                            self.err(fn_name, "E0316", format!("Field `{}.{}` is private to module `{}`", sname, field, def_mod));
                        }
                    }
                    if let Some(fields) = self.structs.get(&sname) {
                        if let Some(ft) = fields.get(field) {
                            return ft.clone();
                        }
                        self.err(fn_name, "E0306", format!("Unknown field `{}` on struct `{}`", field, sname));
                        return Ty::Unknown;
                    }
                }
                Ty::Unknown
            }
            Expr::Index { base, index } => {
                let bt = self.check_expr(fn_name, base, env);
                self.check_expr(fn_name, index, env);
                match bt {
                    Ty::Array(elem, _) => *elem,
                    Ty::Slice(elem, _) => *elem,
                    Ty::StrSlice => Ty::U8,
                    Ty::Matrix(elem, _, _) => *elem,
                    Ty::Ptr(_) | Ty::Unknown => Ty::Unknown,
                    other => {
                        self.err(fn_name, "E0307", format!("Cannot index value of type `{:?}`", other));
                        Ty::Unknown
                    }
                }
            }
            Expr::Slice { base, start, end } => {
                let bt = self.check_expr(fn_name, base, env);
                if let Some(s) = start { self.check_expr(fn_name, s, env); }
                if let Some(e) = end { self.check_expr(fn_name, e, env); }
                match bt {
                    Ty::Array(elem, _) => Ty::Slice(elem, false),
                    Ty::Slice(elem, is_mut) => Ty::Slice(elem, is_mut),
                    Ty::StrSlice => Ty::StrSlice,
                    Ty::Ptr(_) => Ty::Slice(Box::new(Ty::U8), false),
                    Ty::Unknown => Ty::Unknown,
                    other => {
                        self.err(fn_name, "E0307", format!("Cannot slice value of type `{:?}`", other));
                        Ty::Unknown
                    }
                }
            }
            Expr::MultiIndex { base, row, col } => {
                let bt = self.check_expr(fn_name, base, env);
                self.check_expr(fn_name, row, env);
                self.check_expr(fn_name, col, env);
                match bt {
                    Ty::Matrix(elem, _, _) => *elem,
                    Ty::Ptr(_) | Ty::Unknown => Ty::F64,
                    other => {
                        self.err(fn_name, "E0307", format!("Cannot 2D-index value of type `{:?}`", other));
                        Ty::Unknown
                    }
                }
            }
            Expr::StructLit { name, fields, .. } => {
                for (_, v) in fields {
                    self.check_expr(fn_name, v, env);
                }
                if !self.structs.contains_key(name) {
                    self.err(fn_name, "E0306", format!("Undefined struct `{}`", name));
                }
                Ty::Named(name.clone())
            }
            Expr::EnumLit { enum_name, variant, tuple_args, struct_fields, .. } => {
                for a in tuple_args {
                    self.check_expr(fn_name, a, env);
                }
                for (_, v) in struct_fields {
                    self.check_expr(fn_name, v, env);
                }
                if let Some(ename) = enum_name {
                    if let Some(edecl) = self.enum_decls.get(ename).cloned() {
                        if let Some(vd) = edecl.variants.iter().find(|v| v.name == *variant) {
                            match &vd.payload {
                                VariantPayload::Tuple(pts) => {
                                    if tuple_args.len() != pts.len() {
                                        self.err(
                                            fn_name,
                                            "E0304",
                                            format!("Variant `{}::{}` expects {} arg(s), got {}", ename, variant, pts.len(), tuple_args.len()),
                                        );
                                    }
                                }
                                VariantPayload::Struct(pfs) => {
                                    for (fname, _) in struct_fields {
                                        if !pfs.iter().any(|f| f.name == *fname) {
                                            self.err(
                                                fn_name,
                                                "E0306",
                                                format!("Unknown field `{}` on variant `{}::{}`", fname, ename, variant),
                                            );
                                        }
                                    }
                                }
                                VariantPayload::Unit => {}
                            }
                        } else {
                            self.err(fn_name, "E0306", format!("Unknown variant `{}::{}`", ename, variant));
                        }
                        return if edecl.is_tagged_union() {
                            Ty::Named(ename.clone())
                        } else {
                            Ty::IntLit
                        };
                    }
                    self.err(fn_name, "E0306", format!("Undefined enum `{}`", ename));
                }
                Ty::Unknown
            }
            Expr::Match { expr: inner, arms } => {
                let scrut_ty = self.check_expr(fn_name, inner, env);
                let ret = self.cur_ret_ty.clone();
                self.check_match_arms(fn_name, &scrut_ty, arms, env, &ret)
            }
            Expr::ArrayLit(items) => {
                let mut elem_ty = Ty::Unknown;
                for it in items {
                    let t = self.check_expr(fn_name, it, env);
                    if elem_ty == Ty::Unknown {
                        elem_ty = t;
                    }
                }
                if elem_ty == Ty::Unknown { elem_ty = Ty::IntLit; }
                Ty::Array(Box::new(elem_ty), items.len())
            }
            Expr::ArrayRepeat { value, len } => {
                let elem_ty = self.check_expr(fn_name, value, env);
                Ty::Array(Box::new(elem_ty), *len)
            }
            Expr::SizeOf(_) => Ty::I64,
            Expr::Closure { params, ret_type, .. } => Ty::FnPtr(
                params.iter().map(|(_, t)| t.as_ref().map(Ty::from_ast).unwrap_or(Ty::Unknown)).collect(),
                Box::new(ret_type.as_ref().map(Ty::from_ast).unwrap_or(Ty::Unknown)),
            ),
        }
    }

    fn check_try_op(&mut self, fn_name: &str, operand_ty: &Ty, expected_ret: &Ty) -> Ty {
        match operand_ty {
            Ty::Named(en) if en.starts_with("Option__") => {
                let ret_ok = match expected_ret {
                    Ty::Named(rn) => rn.starts_with("Option__"),
                    Ty::Generic(g) => g == "Option",
                    Ty::Unknown => true,
                    _ => false,
                };
                if !ret_ok {
                    self.err(
                        fn_name,
                        "E0315",
                        format!("`?` on `{}` requires enclosing function to return `Option<...>`, found `{:?}`", en, expected_ret),
                    );
                }
                if let Some(edecl) = self.enum_decls.get(en) {
                    if let Some(v0) = edecl.variants.iter().find(|v| v.name == "Some") {
                        if let VariantPayload::Tuple(ts) = &v0.payload {
                            if let Some(t0) = ts.first() {
                                return Ty::from_ast(t0);
                            }
                        }
                    }
                }
                Ty::Unknown
            }
            Ty::Named(en) if en.starts_with("Result__") => {
                let ret_ok = match expected_ret {
                    Ty::Named(rn) => rn.starts_with("Result__"),
                    Ty::Generic(g) => g == "Result",
                    Ty::Unknown => true,
                    _ => false,
                };
                if !ret_ok {
                    self.err(
                        fn_name,
                        "E0315",
                        format!("`?` on `{}` requires enclosing function to return `Result<..., E>`, found `{:?}`", en, expected_ret),
                    );
                }
                if let Some(edecl) = self.enum_decls.get(en) {
                    if let Some(v0) = edecl.variants.iter().find(|v| v.name == "Ok") {
                        if let VariantPayload::Tuple(ts) = &v0.payload {
                            if let Some(t0) = ts.first() {
                                return Ty::from_ast(t0);
                            }
                        }
                    }
                }
                Ty::Unknown
            }
            Ty::Generic(g) if g == "Option" || g == "Result" => Ty::Unknown,
            Ty::Unknown => {
                let ret_ok = match expected_ret {
                    Ty::Named(rn) => rn.starts_with("Option__") || rn.starts_with("Result__"),
                    Ty::Generic(g) => g == "Option" || g == "Result",
                    Ty::Unknown => true,
                    _ => false,
                };
                if !ret_ok {
                    self.err(
                        fn_name,
                        "E0315",
                        format!("`?` requires `Option<T>` or `Result<T, E>` return type, found `{:?}`", expected_ret),
                    );
                }
                Ty::Unknown
            }
            other => {
                self.err(
                    fn_name,
                    "E0315",
                    format!("Cannot apply `?` to value of type `{:?}` (expected `Option<T>` or `Result<T, E>`)", other),
                );
                Ty::Unknown
            }
        }
    }

    fn check_match_arms(
        &mut self,
        fn_name: &str,
        scrut_ty: &Ty,
        arms: &[crate::MatchArm],
        env: &HashMap<String, VarInfo>,
        expected_ret: &Ty,
    ) -> Ty {
        let scrut_enum = match scrut_ty {
            Ty::Named(n) if self.enum_decls.contains_key(n) => Some(n.clone()),
            _ => None,
        };
        let mut covered: HashSet<String> = HashSet::new();
        let mut has_wildcard = false;
        let mut result_ty = Ty::Unit;

        for arm in arms {
            let mut arm_env = env.clone();
            match &arm.pat {
                Pattern::Wildcard => {
                    if arm.guard.is_none() {
                        has_wildcard = true;
                    }
                }
                Pattern::Binding(b) => {
                    arm_env.insert(b.clone(), VarInfo { ty: scrut_ty.clone(), is_mut: false });
                    if arm.guard.is_none() {
                        has_wildcard = true;
                    }
                }
                Pattern::Literal(lit) => {
                    self.check_expr(fn_name, lit, env);
                }
                Pattern::Variant { enum_name, variant, bindings, field_bindings } => {
                    if arm.guard.is_none() {
                        covered.insert(variant.clone());
                    }
                    let en_opt = scrut_enum.as_ref().or(enum_name.as_ref());
                    if let Some(en) = en_opt {
                        if let Some(edecl) = self.enum_decls.get(en).cloned() {
                            if let Some(vd) = edecl.variants.iter().find(|v| v.name == *variant) {
                                match &vd.payload {
                                    VariantPayload::Tuple(pts) => {
                                        for (b, pt) in bindings.iter().zip(pts.iter()) {
                                            if b != "_" {
                                                arm_env.insert(b.clone(), VarInfo { ty: Ty::from_ast(pt), is_mut: false });
                                            }
                                        }
                                    }
                                    VariantPayload::Struct(pfs) => {
                                        for (fname, bname) in field_bindings {
                                            if let Some(fd) = pfs.iter().find(|f| f.name == *fname) {
                                                if bname != "_" {
                                                    arm_env.insert(bname.clone(), VarInfo { ty: Ty::from_ast(&fd.ty), is_mut: false });
                                                }
                                            }
                                        }
                                    }
                                    VariantPayload::Unit => {}
                                }
                            } else {
                                self.err(fn_name, "E0306", format!("Unknown variant `{}::{}`", en, variant));
                            }
                        }
                    }
                }
            }
            if let Some(ref g) = arm.guard {
                self.check_expr(fn_name, g, &arm_env);
            }
            self.check_block(fn_name, &arm.body, &mut arm_env, expected_ret);
            if let Some(Stmt::Expr(last_e)) = arm.body.last() {
                let lt = self.check_expr(fn_name, last_e, &arm_env);
                if result_ty == Ty::Unit && lt != Ty::Unit {
                    result_ty = if lt == Ty::IntLit {
                        Ty::I64
                    } else if lt == Ty::FloatLit {
                        Ty::F64
                    } else {
                        lt
                    };
                }
            }
        }

        if let Some(ref en) = scrut_enum {
            if !has_wildcard {
                if let Some(edecl) = self.enum_decls.get(en) {
                    let missing: Vec<String> = edecl
                        .variants
                        .iter()
                        .filter(|v| !covered.contains(&v.name))
                        .map(|v| v.name.clone())
                        .collect();
                    if !missing.is_empty() {
                        self.err(
                            fn_name,
                            "E0314",
                            format!("Non-exhaustive match on enum `{}`: missing variant(s): {}", en, missing.join(", ")),
                        );
                    }
                }
            }
        }

        result_ty
    }

    fn err(&mut self, fn_name: &str, code: &'static str, message: String) {
        self.errors.push(TypeError {
            code,
            severity: "error",
            stage: "typeck",
            function: fn_name.into(),
            message,
        });
    }

    fn is_droppable_name(&self, name: &str, depth: usize) -> bool {
        if depth > 8 {
            return false;
        }
        if self.fns.contains_key(&format!("{}__drop", name)) {
            return true;
        }
        if let Some(fields) = self.structs.get(name) {
            return fields.values().any(|ft| match ft {
                Ty::Named(fn_name) => self.is_droppable_name(fn_name, depth + 1),
                _ => false,
            });
        }
        false
    }

    fn is_send_mangled(&self, mangled: &str) -> bool {
        self.is_send_mangled_depth(mangled, 0)
    }

    fn is_send_mangled_depth(&self, mangled: &str, depth: usize) -> bool {
        if depth > 8 {
            return true;
        }
        if matches!(
            mangled,
            "i8" | "i16" | "i32" | "i64" | "i128" | "isize"
                | "u8" | "u16" | "u32" | "u64" | "u128" | "usize"
                | "f32" | "f64" | "bool" | "void"
                | "AtomicI64" | "AtomicBool" | "String" | "MutexI64" | "JoinHandle"
        ) || mangled.starts_with("Box__")
            || mangled.starts_with("Vec__")
            || mangled.starts_with("Mutex__")
            || mangled.starts_with("Channel__")
            || self.send_impls.contains(mangled)
        {
            return true;
        }
        if mangled == "ptr" || mangled.starts_with("ptr_") {
            return false;
        }
        if let Some(flds) = self.structs.get(mangled) {
            return flds.values().all(|t| self.is_send_ty(t, depth + 1));
        }
        true
    }

    fn is_send_ty(&self, ty: &Ty, depth: usize) -> bool {
        if depth > 8 {
            return true;
        }
        match ty {
            Ty::Ptr(_) => false,
            Ty::Named(n) => self.is_send_mangled_depth(n, depth + 1),
            Ty::Array(inner, _) | Ty::Matrix(inner, _, _) => self.is_send_ty(inner, depth + 1),
            _ => true,
        }
    }
}

fn root_ident(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Ident(n) => Some(n.as_str()),
        Expr::Field { base, .. } | Expr::Index { base, .. } | Expr::MultiIndex { base, .. } => root_ident(base),
        _ => None,
    }
}

pub fn lookup_struct<'a>(structs: &'a [StructDecl], name: &str) -> Option<&'a StructDecl> {
    structs.iter().find(|s| s.name == name)
}
