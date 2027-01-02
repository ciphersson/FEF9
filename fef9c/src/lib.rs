pub mod arena_codegen;
pub mod async_lower;
pub mod borrowck;
pub mod c_abi;
pub mod codegen;
pub mod comptime;
pub mod debuginfo;
pub mod diag;
pub mod driver;
pub mod effects;
pub mod fast_eval;
pub mod ffi_audit;
pub mod fmt_lint;
pub mod frontend;
pub mod layout;
pub mod lsp;
pub mod modules;
pub mod monomorph;
pub mod pkg;
pub mod reflection;
pub mod tensor_pass;
pub mod test_runner;
pub mod typeck;
pub mod ub_verifier;

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeExpr {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    Usize,
    Isize,
    I128,
    U128,
    BitInt {
        bits: u16,
        signed: bool,
    },
    F32,
    F64,
    Bool,
    Void,
    Ptr(Box<TypeExpr>),
    Slice {
        elem: Box<TypeExpr>,
        is_mut: bool,
    },
    StrSlice,
    FnPtr {
        params: Vec<TypeExpr>,
        ret: Box<TypeExpr>,
    },
    Array {
        elem: Box<TypeExpr>,
        len: usize,
        len_const: Option<String>,
    },
    Matrix {
        elem: Box<TypeExpr>,
        rows: usize,
        cols: usize,
        rows_const: Option<String>,
        cols_const: Option<String>,
        col_major: bool,
    },
    Generic {
        name: String,
        args: Vec<TypeExpr>,
    },
    ConstInt(usize),
    Named(String),
}

impl TypeExpr {
    pub fn is_unsigned(&self) -> bool {
        matches!(
            self,
            TypeExpr::U8
                | TypeExpr::U16
                | TypeExpr::U32
                | TypeExpr::U64
                | TypeExpr::U128
                | TypeExpr::Usize
                | TypeExpr::Bool
                | TypeExpr::BitInt { signed: false, .. }
        )
    }

    pub fn is_signed_int(&self) -> bool {
        matches!(
            self,
            TypeExpr::I8
                | TypeExpr::I16
                | TypeExpr::I32
                | TypeExpr::I64
                | TypeExpr::I128
                | TypeExpr::Isize
                | TypeExpr::BitInt { signed: true, .. }
        )
    }

    pub fn is_int(&self) -> bool {
        self.is_signed_int()
            || matches!(
                self,
                TypeExpr::U8
                    | TypeExpr::U16
                    | TypeExpr::U32
                    | TypeExpr::U64
                    | TypeExpr::U128
                    | TypeExpr::Usize
                    | TypeExpr::BitInt { signed: false, .. }
            )
    }

    pub fn is_ptr(&self) -> bool {
        matches!(self, TypeExpr::Ptr(_))
    }

    pub fn is_float(&self) -> bool {
        matches!(self, TypeExpr::F32 | TypeExpr::F64)
    }

    pub fn is_f32(&self) -> bool {
        matches!(self, TypeExpr::F32)
    }

    pub fn is_slice(&self) -> bool {
        matches!(self, TypeExpr::Slice { .. } | TypeExpr::StrSlice)
    }

    pub fn int_bits(&self) -> u32 {
        match self {
            TypeExpr::I8 | TypeExpr::U8 => 8,
            TypeExpr::I16 | TypeExpr::U16 => 16,
            TypeExpr::I32 | TypeExpr::U32 => 32,
            TypeExpr::I64 | TypeExpr::U64 | TypeExpr::Usize | TypeExpr::Isize => 64,
            TypeExpr::I128 | TypeExpr::U128 => 128,
            TypeExpr::BitInt { bits, .. } => *bits as u32,
            TypeExpr::Bool => 1,
            _ => 64,
        }
    }

    pub fn to_llvm(&self) -> String {
        match self {
            TypeExpr::I8 | TypeExpr::U8 => "i8".into(),
            TypeExpr::I16 | TypeExpr::U16 => "i16".into(),
            TypeExpr::I32 | TypeExpr::U32 => "i32".into(),
            TypeExpr::I64 | TypeExpr::U64 | TypeExpr::Usize | TypeExpr::Isize => "i64".into(),
            TypeExpr::I128 | TypeExpr::U128 => "i128".into(),
            TypeExpr::BitInt { bits, .. } => format!("i{}", bits),
            TypeExpr::F32 => "float".into(),
            TypeExpr::F64 => "double".into(),
            TypeExpr::Bool => "i1".into(),
            TypeExpr::Void => "void".into(),
            TypeExpr::Ptr(_) | TypeExpr::FnPtr { .. } => "ptr".into(),
            TypeExpr::Slice { .. } | TypeExpr::StrSlice => "{ ptr, i64 }".into(),
            TypeExpr::Array { elem, len, .. } => format!("[{} x {}]", len, elem.to_llvm()),
            TypeExpr::Matrix { elem, rows, cols, .. } => format!("[{} x {}]", rows * cols, elem.to_llvm()),
            TypeExpr::Generic { .. } => "ptr".into(),
            TypeExpr::ConstInt(_) => "i64".into(),
            TypeExpr::Named(n) => format!("%struct.{}", n),
        }
    }

    pub fn to_fef9(&self) -> String {
        match self {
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
            TypeExpr::Void => "()".into(),
            TypeExpr::StrSlice => "&str".into(),
            TypeExpr::FnPtr { params, ret } => {
                let ps = params.iter().map(TypeExpr::to_fef9).collect::<Vec<_>>().join(", ");
                format!("fn({}) -> {}", ps, ret.to_fef9())
            }
            TypeExpr::Slice { elem, is_mut } => {
                if *is_mut {
                    format!("&mut [{}]", elem.to_fef9())
                } else {
                    format!("&[{}]", elem.to_fef9())
                }
            }
            TypeExpr::Ptr(inner) => match inner.as_ref() {
                TypeExpr::U8 => "ptr".into(),
                other => format!("*mut {}", other.to_fef9()),
            },
            TypeExpr::Array { elem, len, len_const } => {
                let l = len_const.clone().unwrap_or_else(|| len.to_string());
                format!("{}[{}]", elem.to_fef9(), l)
            }
            TypeExpr::Matrix { elem, rows, cols, rows_const, cols_const, .. } => {
                let r = rows_const.clone().unwrap_or_else(|| rows.to_string());
                let c = cols_const.clone().unwrap_or_else(|| cols.to_string());
                format!("{}[{}, {}]", elem.to_fef9(), r, c)
            }
            TypeExpr::Generic { name, args } => {
                let a = args.iter().map(TypeExpr::to_fef9).collect::<Vec<_>>().join(", ");
                format!("{}<{}>", name, a)
            }
            TypeExpr::ConstInt(n) => n.to_string(),
            TypeExpr::Named(n) => n.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenericParam {
    Type { name: String, bounds: Vec<String> },
    Const { name: String, ty: TypeExpr },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariantPayload {
    Unit,
    Tuple(Vec<TypeExpr>),
    Struct(Vec<StructFieldDecl>),
}

#[derive(Debug, Clone)]
pub struct TraitDecl {
    pub is_pub: bool,
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub methods: Vec<FnDecl>,
}

#[derive(Debug, Clone, Default)]
pub struct Program {
    pub module_path: Vec<String>,
    pub imports: Vec<String>,
    pub submodules: Vec<String>,
    pub consts: Vec<ConstDecl>,
    pub statics: Vec<StaticDecl>,
    pub structs: Vec<StructDecl>,
    pub enums: Vec<EnumDecl>,
    pub traits: Vec<TraitDecl>,
    pub extern_fns: Vec<ExternFnDecl>,
    pub impls: Vec<ImplDecl>,
    pub functions: Vec<FnDecl>,
    pub source_files: Vec<String>,
    pub item_origins: HashMap<String, (String, bool)>,
    pub field_origins: HashMap<(String, String), (String, bool)>,
    pub fn_module: HashMap<String, String>,
}

impl Program {
    pub fn all_functions(&self) -> Vec<&FnDecl> {
        let mut out: Vec<&FnDecl> = self.functions.iter().collect();
        for imp in &self.impls {
            for m in &imp.methods {
                out.push(m);
            }
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct ImplDecl {
    pub generics: Vec<GenericParam>,
    pub trait_name: Option<String>,
    pub target: String,
    pub target_args: Vec<TypeExpr>,
    pub methods: Vec<FnDecl>,
}

#[derive(Debug, Clone)]
pub struct ConstDecl {
    pub is_pub: bool,
    pub name: String,
    pub ty: TypeExpr,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub struct StaticDecl {
    pub is_pub: bool,
    pub is_mut: bool,
    pub name: String,
    pub ty: TypeExpr,
    pub value: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructFieldDecl {
    pub is_pub: bool,
    pub name: String,
    pub ty: TypeExpr,
}

#[derive(Debug, Clone)]
pub struct StructDecl {
    pub is_pub: bool,
    pub is_packed: bool,
    pub is_repr_c: bool,
    pub is_json: bool,
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub fields: Vec<StructFieldDecl>,
}

#[derive(Debug, Clone)]
pub struct EnumVariantDecl {
    pub name: String,
    pub payload: VariantPayload,
    pub value: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct EnumDecl {
    pub is_pub: bool,
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub variants: Vec<EnumVariantDecl>,
}

impl EnumDecl {
    pub fn is_tagged_union(&self) -> bool {
        self.variants.iter().any(|v| v.payload != VariantPayload::Unit)
    }
}

#[derive(Debug, Clone)]
pub struct ExternFnDecl {
    pub name: String,
    pub params: Vec<(String, TypeExpr)>,
    pub ret_type: TypeExpr,
    pub is_variadic: bool,
}

#[derive(Debug, Clone)]
pub struct FnDecl {
    pub is_pub: bool,
    pub is_pure: bool,
    pub is_async: bool,
    pub is_no_mangle: bool,
    pub is_export_c: bool,
    pub is_test: bool,
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub params: Vec<(String, TypeExpr)>,
    pub ret_type: TypeExpr,
    pub effects: Vec<String>,
    pub pre_conds: Vec<Expr>,
    pub post_conds: Vec<(Option<String>, Expr)>,
    pub stmts: Vec<Stmt>,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    Wildcard,
    Literal(Expr),
    Binding(String),
    Variant {
        enum_name: Option<String>,
        variant: String,
        bindings: Vec<String>,
        field_bindings: Vec<(String, String)>,
    },
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pat: Pattern,
    pub guard: Option<Expr>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Let {
        name: String,
        is_mut: bool,
        ty: Option<TypeExpr>,
        value: Expr,
    },
    Assign {
        target: Expr,
        op: &'static str,
        value: Expr,
    },
    Expr(Expr),
    If {
        cond: Expr,
        then_body: Vec<Stmt>,
        else_body: Vec<Stmt>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    Loop {
        body: Vec<Stmt>,
    },
    For {
        var: String,
        start: Expr,
        end: Expr,
        body: Vec<Stmt>,
    },
    Match {
        expr: Expr,
        arms: Vec<MatchArm>,
    },
    Arena {
        name: String,
        size_bytes: Expr,
        body: Vec<Stmt>,
    },
    Unsafe(Vec<Stmt>),
    Break,
    Continue,
    Return(Option<Expr>),
}

#[derive(Debug, Clone)]
pub enum Expr {
    Int(i64),
    Int128(i128),
    Float(f64),
    Float32(f32),
    Bool(bool),
    Char(u8),
    Str(String),
    Ident(String),
    Path {
        base: String,
        member: String,
    },
    Unary {
        op: &'static str,
        operand: Box<Expr>,
    },
    Binary {
        op: &'static str,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Cast {
        expr: Box<Expr>,
        ty: TypeExpr,
    },
    Try(Box<Expr>),
    Await(Box<Expr>),
    Call {
        callee: String,
        type_args: Vec<TypeExpr>,
        args: Vec<(Option<String>, Expr)>,
    },
    MethodCall {
        receiver: Box<Expr>,
        method: String,
        args: Vec<(Option<String>, Expr)>,
    },
    Field {
        base: Box<Expr>,
        field: String,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    Slice {
        base: Box<Expr>,
        start: Option<Box<Expr>>,
        end: Option<Box<Expr>>,
    },
    MultiIndex {
        base: Box<Expr>,
        row: Box<Expr>,
        col: Box<Expr>,
    },
    StructLit {
        name: String,
        type_args: Vec<TypeExpr>,
        fields: Vec<(String, Expr)>,
    },
    EnumLit {
        enum_name: Option<String>,
        variant: String,
        type_args: Vec<TypeExpr>,
        tuple_args: Vec<Expr>,
        struct_fields: Vec<(String, Expr)>,
    },
    Match {
        expr: Box<Expr>,
        arms: Vec<MatchArm>,
    },
    Closure {
        params: Vec<(String, Option<TypeExpr>)>,
        ret_type: Option<TypeExpr>,
        body: Vec<Stmt>,
    },
    ArrayLit(Vec<Expr>),
    ArrayRepeat {
        value: Box<Expr>,
        len: usize,
    },
    SizeOf(TypeExpr),
}
