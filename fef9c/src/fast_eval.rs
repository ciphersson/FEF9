use std::collections::{HashMap, HashSet};
use crate::ub_verifier::UbDiagnostic;
use crate::{
    EnumDecl, Expr, FnDecl, Pattern, Program, Stmt, StructDecl, TypeExpr, VariantPayload,
};

#[derive(Debug, Clone)]
pub enum EvalValue {
    Int {
        v: i128,
        bits: u8,
        signed: bool,
    },
    Float(f64),
    Bool(bool),
    Str(String),
    Unit,
    Array {
        elems: Vec<EvalValue>,
        cols: usize,
    },
    Struct {
        name: String,
        fields: HashMap<String, EvalValue>,
    },
    Enum {
        enum_name: String,
        variant: String,
        tuple_vals: Vec<EvalValue>,
        struct_vals: HashMap<String, EvalValue>,
    },
    Closure {
        params: Vec<String>,
        body: Vec<Stmt>,
        captures: HashMap<String, EvalValue>,
    },
}

impl EvalValue {
    pub fn i64_val(v: i64) -> Self {
        EvalValue::Int { v: v as i128, bits: 64, signed: true }
    }

    pub fn as_i128(&self) -> Option<i128> {
        match self {
            EvalValue::Int { v, .. } => Some(*v),
            EvalValue::Bool(b) => Some(if *b { 1 } else { 0 }),
            _ => None,
        }
    }

    pub fn as_usize(&self) -> Option<usize> {
        match self {
            EvalValue::Int { v, .. } if *v >= 0 => usize::try_from(*v).ok(),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            EvalValue::Float(f) => Some(*f),
            EvalValue::Int { v, .. } => Some(*v as f64),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            EvalValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn to_display_string(&self) -> String {
        match self {
            EvalValue::Int { v, .. } => v.to_string(),
            EvalValue::Float(f) => format!("{}", f),
            EvalValue::Bool(b) => b.to_string(),
            EvalValue::Str(s) => s.clone(),
            EvalValue::Unit => "()".into(),
            EvalValue::Array { elems, .. } => {
                let parts: Vec<String> = elems.iter().map(EvalValue::to_display_string).collect();
                format!("[{}]", parts.join(", "))
            }
            EvalValue::Struct { name, fields } => {
                let mut keys: Vec<&String> = fields.keys().collect();
                keys.sort();
                let parts: Vec<String> = keys
                    .into_iter()
                    .map(|k| format!("{}: {}", k, fields[k].to_display_string()))
                    .collect();
                format!("{} {{ {} }}", name, parts.join(", "))
            }
            EvalValue::Enum { variant, tuple_vals, .. } => {
                if tuple_vals.is_empty() {
                    variant.clone()
                } else {
                    let parts: Vec<String> = tuple_vals.iter().map(EvalValue::to_display_string).collect();
                    format!("{}({})", variant, parts.join(", "))
                }
            }
            EvalValue::Closure { .. } => "<closure>".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum FastEvalFailure {
    NeedsNative(String),
    RuntimeError {
        code: &'static str,
        message: String,
    },
    UbTrap(UbDiagnostic),
}

enum Flow {
    Continue,
    Break,
    NextIter,
    Return(EvalValue),
    TryShortCircuit(EvalValue),
}

fn type_int_meta(ty: &TypeExpr) -> Option<(u8, bool)> {
    match ty {
        TypeExpr::I8 => Some((8, true)),
        TypeExpr::I16 => Some((16, true)),
        TypeExpr::I32 => Some((32, true)),
        TypeExpr::I64 | TypeExpr::Isize => Some((64, true)),
        TypeExpr::I128 => Some((128, true)),
        TypeExpr::U8 => Some((8, false)),
        TypeExpr::U16 => Some((16, false)),
        TypeExpr::U32 => Some((32, false)),
        TypeExpr::U64 | TypeExpr::Usize => Some((64, false)),
        TypeExpr::U128 => Some((128, false)),
        TypeExpr::BitInt { bits, signed } => Some(((*bits).min(128) as u8, *signed)),
        _ => None,
    }
}

fn wrap_int(v: i128, bits: u8, signed: bool) -> i128 {
    if bits >= 128 {
        return v;
    }
    let mask = (1u128 << bits) - 1;
    let raw = (v as u128) & mask;
    if signed {
        let sign_bit = 1u128 << (bits - 1);
        if (raw & sign_bit) != 0 {
            let ext = raw | !mask;
            ext as i128
        } else {
            raw as i128
        }
    } else {
        raw as i128
    }
}

fn default_value_for_type(ty: &TypeExpr) -> EvalValue {
    if let Some((bits, signed)) = type_int_meta(ty) {
        return EvalValue::Int { v: 0, bits, signed };
    }
    match ty {
        TypeExpr::F32 | TypeExpr::F64 => EvalValue::Float(0.0),
        TypeExpr::Bool => EvalValue::Bool(false),
        TypeExpr::StrSlice => EvalValue::Str(String::new()),
        TypeExpr::Array { elem, len, .. } => EvalValue::Array {
            elems: vec![default_value_for_type(elem); *len],
            cols: 0,
        },
        TypeExpr::Matrix { elem, rows, cols, .. } => EvalValue::Array {
            elems: vec![default_value_for_type(elem); rows * cols],
            cols: *cols,
        },
        _ => EvalValue::Unit,
    }
}

fn cast_value(val: EvalValue, ty: &TypeExpr) -> Result<EvalValue, FastEvalFailure> {
    if let Some((bits, signed)) = type_int_meta(ty) {
        let raw = match val {
            EvalValue::Int { v, .. } => v,
            EvalValue::Float(f) => f as i128,
            EvalValue::Bool(b) => if b { 1 } else { 0 },
            other => {
                return Err(FastEvalFailure::NeedsNative(format!(
                    "Unsupported cast source {:?} -> {:?}",
                    other.to_display_string(),
                    ty.to_fef9()
                )));
            }
        };
        return Ok(EvalValue::Int { v: wrap_int(raw, bits, signed), bits, signed });
    }
    match ty {
        TypeExpr::F32 => match val {
            EvalValue::Float(f) => Ok(EvalValue::Float((f as f32) as f64)),
            EvalValue::Int { v, .. } => Ok(EvalValue::Float((v as f32) as f64)),
            _ => Err(FastEvalFailure::NeedsNative("Unsupported cast to f32".into())),
        },
        TypeExpr::F64 => match val {
            EvalValue::Float(f) => Ok(EvalValue::Float(f)),
            EvalValue::Int { v, .. } => Ok(EvalValue::Float(v as f64)),
            _ => Err(FastEvalFailure::NeedsNative("Unsupported cast to f64".into())),
        },
        TypeExpr::Bool => match val {
            EvalValue::Bool(b) => Ok(EvalValue::Bool(b)),
            EvalValue::Int { v, .. } => Ok(EvalValue::Bool(v != 0)),
            _ => Err(FastEvalFailure::NeedsNative("Unsupported cast to bool".into())),
        },
        _ => Ok(val),
    }
}

fn values_equal(a: &EvalValue, b: &EvalValue) -> bool {
    match (a, b) {
        (EvalValue::Int { v: x, .. }, EvalValue::Int { v: y, .. }) => x == y,
        (EvalValue::Float(x), EvalValue::Float(y)) => x == y,
        (EvalValue::Int { v: x, .. }, EvalValue::Float(y)) => (*x as f64) == *y,
        (EvalValue::Float(x), EvalValue::Int { v: y, .. }) => *x == (*y as f64),
        (EvalValue::Bool(x), EvalValue::Bool(y)) => x == y,
        (EvalValue::Str(x), EvalValue::Str(y)) => x == y,
        (EvalValue::Unit, EvalValue::Unit) => true,
        (EvalValue::Array { elems: x, .. }, EvalValue::Array { elems: y, .. }) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| values_equal(p, q))
        }
        (
            EvalValue::Enum { variant: v1, tuple_vals: t1, .. },
            EvalValue::Enum { variant: v2, tuple_vals: t2, .. },
        ) => v1 == v2 && t1.len() == t2.len() && t1.iter().zip(t2.iter()).all(|(p, q)| values_equal(p, q)),
        _ => false,
    }
}

pub struct FastAstInterpreter<'a> {
    functions: HashMap<String, &'a FnDecl>,
    methods: HashMap<(String, String), &'a FnDecl>,
    structs: HashMap<String, &'a StructDecl>,
    enums: HashMap<String, &'a EnumDecl>,
    externs: HashSet<String>,
    consts: HashMap<String, EvalValue>,
    check_ub: bool,
    step_limit: usize,
    max_depth: usize,
    steps: usize,
    depth: usize,
    pub captured_stdout: Vec<String>,
}

impl<'a> FastAstInterpreter<'a> {
    pub fn new(program: &'a Program, check_ub: bool, step_limit: usize) -> Self {
        let mut functions = HashMap::new();
        for f in &program.functions {
            functions.insert(f.name.clone(), f);
        }
        let mut methods = HashMap::new();
        for imp in &program.impls {
            for m in &imp.methods {
                methods.insert((imp.target.clone(), m.name.clone()), m);
                functions.entry(m.name.clone()).or_insert(m);
            }
        }
        let mut structs = HashMap::new();
        for s in &program.structs {
            structs.insert(s.name.clone(), s);
        }
        let mut enums = HashMap::new();
        for e in &program.enums {
            enums.insert(e.name.clone(), e);
        }
        let externs = program.extern_fns.iter().map(|e| e.name.clone()).collect();
        let mut interp = Self {
            functions,
            methods,
            structs,
            enums,
            externs,
            consts: HashMap::new(),
            check_ub,
            step_limit: step_limit.max(100),
            max_depth: 256,
            steps: 0,
            depth: 0,
            captured_stdout: Vec::new(),
        };
        let empty_scopes: Vec<HashMap<String, EvalValue>> = vec![HashMap::new()];
        for c in &program.consts {
            let mut sc = empty_scopes.clone();
            if let Ok(v) = interp.eval_expr(&c.value, &mut sc) {
                interp.consts.insert(c.name.clone(), v);
            }
        }
        interp
    }

    pub fn run_test(&mut self, fn_name: &str) -> Result<EvalValue, FastEvalFailure> {
        self.steps = 0;
        self.depth = 0;
        self.captured_stdout.clear();
        let decl = self
            .functions
            .get(fn_name)
            .copied()
            .ok_or_else(|| FastEvalFailure::RuntimeError {
                code: "E0803",
                message: format!("Test function `{}` not found", fn_name),
            })?;
        self.call_decl(decl, vec![], None)
    }

    fn tick(&mut self) -> Result<(), FastEvalFailure> {
        self.steps += 1;
        if self.steps > self.step_limit {
            return Err(FastEvalFailure::RuntimeError {
                code: "E0802",
                message: format!("Fast-eval step limit ({}) exceeded", self.step_limit),
            });
        }
        Ok(())
    }

    fn ub_trap(&self, code: &'static str, msg: String, offset: i64, len: u64) -> FastEvalFailure {
        FastEvalFailure::UbTrap(UbDiagnostic {
            code,
            stage: "ub_verifier",
            severity: "error",
            message: msg,
            alloc_id: 0,
            offset: offset.max(0) as usize,
            access_len: len as usize,
        })
    }

    fn lookup_var(&self, name: &str, scopes: &[HashMap<String, EvalValue>]) -> Option<EvalValue> {
        for sc in scopes.iter().rev() {
            if let Some(v) = sc.get(name) {
                return Some(v.clone());
            }
        }
        self.consts.get(name).cloned()
    }

    fn update_var(&self, name: &str, val: EvalValue, scopes: &mut [HashMap<String, EvalValue>]) -> bool {
        for sc in scopes.iter_mut().rev() {
            if sc.contains_key(name) {
                sc.insert(name.to_string(), val);
                return true;
            }
        }
        false
    }

    fn call_decl(
        &mut self,
        decl: &'a FnDecl,
        args: Vec<EvalValue>,
        self_val: Option<EvalValue>,
    ) -> Result<EvalValue, FastEvalFailure> {
        if decl.is_async {
            return Err(FastEvalFailure::NeedsNative(format!(
                "async fn `{}` requires native runtime",
                decl.name
            )));
        }
        if self.depth >= self.max_depth {
            return Err(FastEvalFailure::RuntimeError {
                code: "E0802",
                message: format!("Recursion depth limit ({}) exceeded in `{}`", self.max_depth, decl.name),
            });
        }
        self.depth += 1;
        let result = self.call_decl_inner(decl, args, self_val);
        self.depth -= 1;
        result
    }

    fn call_decl_inner(
        &mut self,
        decl: &'a FnDecl,
        args: Vec<EvalValue>,
        self_val: Option<EvalValue>,
    ) -> Result<EvalValue, FastEvalFailure> {
        let mut frame = HashMap::new();
        let mut arg_iter = args.into_iter();
        for (pname, pty) in &decl.params {
            if pname == "self" {
                if let Some(sv) = self_val.clone() {
                    frame.insert("self".into(), sv);
                    continue;
                }
            }
            let raw = arg_iter.next().unwrap_or_else(|| default_value_for_type(pty));
            let coerced = self.coerce_for_type(raw, Some(pty));
            frame.insert(pname.clone(), coerced);
        }
        let mut scopes = vec![frame];

        for pre in &decl.pre_conds {
            let cond = self.eval_expr(pre, &mut scopes)?;
            if !cond.as_bool().unwrap_or(false) {
                return Err(FastEvalFailure::RuntimeError {
                    code: "E0601",
                    message: format!("Precondition failed in `{}`", decl.name),
                });
            }
        }

        let ret_val = match self.eval_block(&decl.stmts, &mut scopes)? {
            Flow::Return(v) => v,
            Flow::TryShortCircuit(v) => v,
            Flow::Continue | Flow::Break | Flow::NextIter => EvalValue::Unit,
        };
        let ret_val = self.coerce_for_type(ret_val, Some(&decl.ret_type));

        for (res_name, post) in &decl.post_conds {
            let mut post_scope = HashMap::new();
            let bind_name = res_name.clone().unwrap_or_else(|| "res".into());
            post_scope.insert(bind_name, ret_val.clone());
            scopes.push(post_scope);
            let cond = self.eval_expr(post, &mut scopes)?;
            scopes.pop();
            if !cond.as_bool().unwrap_or(false) {
                return Err(FastEvalFailure::RuntimeError {
                    code: "E0602",
                    message: format!("Postcondition failed in `{}`", decl.name),
                });
            }
        }

        Ok(ret_val)
    }

    fn coerce_for_type(&self, val: EvalValue, ty: Option<&TypeExpr>) -> EvalValue {
        let Some(t) = ty else { return val; };
        match (val, t) {
            (EvalValue::Array { elems, .. }, TypeExpr::Matrix { cols, .. }) => {
                EvalValue::Array { elems, cols: *cols }
            }
            (EvalValue::Int { v, .. }, other) => {
                if let Some((bits, signed)) = type_int_meta(other) {
                    EvalValue::Int { v: wrap_int(v, bits, signed), bits, signed }
                } else {
                    EvalValue::Int { v, bits: 64, signed: true }
                }
            }
            (other, _) => other,
        }
    }

    fn eval_block(
        &mut self,
        stmts: &[Stmt],
        scopes: &mut Vec<HashMap<String, EvalValue>>,
    ) -> Result<Flow, FastEvalFailure> {
        scopes.push(HashMap::new());
        let res = (|| -> Result<Flow, FastEvalFailure> {
            for s in stmts {
                match self.eval_stmt(s, scopes)? {
                    Flow::Continue => {}
                    other => return Ok(other),
                }
            }
            Ok(Flow::Continue)
        })();
        scopes.pop();
        res
    }

    fn eval_stmt(
        &mut self,
        stmt: &Stmt,
        scopes: &mut Vec<HashMap<String, EvalValue>>,
    ) -> Result<Flow, FastEvalFailure> {
        self.tick()?;
        match stmt {
            Stmt::Unsafe(_) => Err(FastEvalFailure::NeedsNative(
                "`unsafe { ... }` block requires native execution".into(),
            )),
            Stmt::Let { name, ty, value, .. } => {
                let raw = self.eval_expr_flow(value, scopes)?;
                let val = match raw {
                    Ok(v) => v,
                    Err(sc_flow) => return Ok(sc_flow),
                };
                let coerced = self.coerce_for_type(val, ty.as_ref());
                if let Some(top) = scopes.last_mut() {
                    top.insert(name.clone(), coerced);
                }
                Ok(Flow::Continue)
            }
            Stmt::Assign { target, op, value } => {
                let rhs = match self.eval_expr_flow(value, scopes)? {
                    Ok(v) => v,
                    Err(sc_flow) => return Ok(sc_flow),
                };
                if *op == "=" {
                    self.assign_place(target, rhs, scopes)?;
                } else {
                    let cur = self.eval_expr(target, scopes)?;
                    let bin_op = match *op {
                        "+=" => "+",
                        "-=" => "-",
                        "*=" => "*",
                        "/=" => "/",
                        "%=" => "%",
                        "|=" => "|",
                        "&=" => "&",
                        "^=" => "^",
                        "<<=" => "<<",
                        ">>=" => ">>",
                        _ => "=",
                    };
                    let next = self.eval_binary(bin_op, cur, rhs)?;
                    self.assign_place(target, next, scopes)?;
                }
                Ok(Flow::Continue)
            }
            Stmt::Expr(e) => match self.eval_expr_flow(e, scopes)? {
                Ok(_) => Ok(Flow::Continue),
                Err(sc_flow) => Ok(sc_flow),
            },
            Stmt::If { cond, then_body, else_body } => {
                let c = self.eval_expr(cond, scopes)?;
                if c.as_bool().unwrap_or(false) {
                    self.eval_block(then_body, scopes)
                } else {
                    self.eval_block(else_body, scopes)
                }
            }
            Stmt::While { cond, body } => {
                loop {
                    self.tick()?;
                    let c = self.eval_expr(cond, scopes)?;
                    if !c.as_bool().unwrap_or(false) {
                        break;
                    }
                    match self.eval_block(body, scopes)? {
                        Flow::Continue | Flow::NextIter => {}
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        Flow::TryShortCircuit(v) => return Ok(Flow::TryShortCircuit(v)),
                    }
                }
                Ok(Flow::Continue)
            }
            Stmt::Loop { body } => {
                loop {
                    self.tick()?;
                    match self.eval_block(body, scopes)? {
                        Flow::Continue | Flow::NextIter => {}
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        Flow::TryShortCircuit(v) => return Ok(Flow::TryShortCircuit(v)),
                    }
                }
                Ok(Flow::Continue)
            }
            Stmt::For { var, start, end, body } => {
                let s = self.eval_expr(start, scopes)?.as_i128().unwrap_or(0);
                let e = self.eval_expr(end, scopes)?.as_i128().unwrap_or(0);
                let mut i = s;
                while i < e {
                    self.tick()?;
                    scopes.push(HashMap::new());
                    scopes.last_mut().unwrap().insert(var.clone(), EvalValue::i64_val(i as i64));
                    let fl = (|| -> Result<Flow, FastEvalFailure> {
                        for st in body {
                            match self.eval_stmt(st, scopes)? {
                                Flow::Continue => {}
                                other => return Ok(other),
                            }
                        }
                        Ok(Flow::Continue)
                    })();
                    scopes.pop();
                    match fl? {
                        Flow::Continue | Flow::NextIter => {}
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        Flow::TryShortCircuit(v) => return Ok(Flow::TryShortCircuit(v)),
                    }
                    i += 1;
                }
                Ok(Flow::Continue)
            }
            Stmt::Match { expr, arms } => {
                let val = self.eval_expr(expr, scopes)?;
                for arm in arms {
                    if let Some(bindings) = self.match_pattern(&arm.pat, &val, scopes) {
                        scopes.push(bindings);
                        let guard_ok = match &arm.guard {
                            Some(g) => self.eval_expr(g, scopes)?.as_bool().unwrap_or(false),
                            None => true,
                        };
                        if !guard_ok {
                            scopes.pop();
                            continue;
                        }
                        let fl = (|| -> Result<Flow, FastEvalFailure> {
                            for st in &arm.body {
                                match self.eval_stmt(st, scopes)? {
                                    Flow::Continue => {}
                                    other => return Ok(other),
                                }
                            }
                            Ok(Flow::Continue)
                        })();
                        scopes.pop();
                        return fl;
                    }
                }
                Ok(Flow::Continue)
            }
            Stmt::Arena { body, .. } => self.eval_block(body, scopes),
            Stmt::Break => Ok(Flow::Break),
            Stmt::Continue => Ok(Flow::NextIter),
            Stmt::Return(Some(e)) => match self.eval_expr_flow(e, scopes)? {
                Ok(v) => Ok(Flow::Return(v)),
                Err(sc_flow) => Ok(sc_flow),
            },
            Stmt::Return(None) => Ok(Flow::Return(EvalValue::Unit)),
        }
    }

    fn assign_place(
        &mut self,
        target: &Expr,
        val: EvalValue,
        scopes: &mut Vec<HashMap<String, EvalValue>>,
    ) -> Result<(), FastEvalFailure> {
        match target {
            Expr::Ident(name) => {
                if !self.update_var(name, val, scopes) {
                    return Err(FastEvalFailure::RuntimeError {
                        code: "E0302",
                        message: format!("Undefined variable `{}`", name),
                    });
                }
                Ok(())
            }
            Expr::Field { base, field } => {
                let mut parent = self.eval_expr(base, scopes)?;
                if let EvalValue::Struct { ref mut fields, .. } = parent {
                    fields.insert(field.clone(), val);
                }
                self.assign_place(base, parent, scopes)
            }
            Expr::Index { base, index } => {
                let idx_val = self.eval_expr(index, scopes)?;
                let idx = idx_val.as_i128().unwrap_or(-1);
                let mut arr = self.eval_expr(base, scopes)?;
                if let EvalValue::Array { ref mut elems, .. } = arr {
                    if idx < 0 || (idx as usize) >= elems.len() {
                        return Err(self.ub_trap(
                            "E0702",
                            format!("Array index {} out of bounds for length {}", idx, elems.len()),
                            idx as i64,
                            1,
                        ));
                    }
                    elems[idx as usize] = val;
                }
                self.assign_place(base, arr, scopes)
            }
            Expr::MultiIndex { base, row, col } => {
                let r = self.eval_expr(row, scopes)?.as_i128().unwrap_or(-1);
                let c = self.eval_expr(col, scopes)?.as_i128().unwrap_or(-1);
                let mut mat = self.eval_expr(base, scopes)?;
                if let EvalValue::Array { ref mut elems, cols } = mat {
                    let stride = cols.max(1) as i128;
                    let idx = r * stride + c;
                    if r < 0 || c < 0 || c >= stride || idx < 0 || (idx as usize) >= elems.len() {
                        return Err(self.ub_trap(
                            "E0702",
                            format!("Matrix index [{}, {}] out of bounds", r, c),
                            idx as i64,
                            1,
                        ));
                    }
                    elems[idx as usize] = val;
                }
                self.assign_place(base, mat, scopes)
            }
            _ => Err(FastEvalFailure::NeedsNative("Unsupported assignment target in fast eval".into())),
        }
    }

    fn eval_expr(
        &mut self,
        expr: &Expr,
        scopes: &mut Vec<HashMap<String, EvalValue>>,
    ) -> Result<EvalValue, FastEvalFailure> {
        match self.eval_expr_flow(expr, scopes)? {
            Ok(v) => Ok(v),
            Err(Flow::TryShortCircuit(v)) => Ok(v),
            Err(_) => Ok(EvalValue::Unit),
        }
    }

    fn eval_expr_flow(
        &mut self,
        expr: &Expr,
        scopes: &mut Vec<HashMap<String, EvalValue>>,
    ) -> Result<Result<EvalValue, Flow>, FastEvalFailure> {
        self.tick()?;
        match expr {
            Expr::Int(n) => Ok(Ok(EvalValue::i64_val(*n))),
            Expr::Int128(n) => Ok(Ok(EvalValue::Int { v: *n, bits: 128, signed: true })),
            Expr::Float(f) => Ok(Ok(EvalValue::Float(*f))),
            Expr::Float32(f) => Ok(Ok(EvalValue::Float(*f as f64))),
            Expr::Bool(b) => Ok(Ok(EvalValue::Bool(*b))),
            Expr::Char(c) => Ok(Ok(EvalValue::Int { v: *c as i128, bits: 8, signed: false })),
            Expr::Str(s) => Ok(Ok(EvalValue::Str(s.clone()))),
            Expr::Ident(n) => {
                if let Some(v) = self.lookup_var(n, scopes) {
                    Ok(Ok(v))
                } else if self.functions.contains_key(n) {
                    Ok(Ok(EvalValue::Str(format!("__fn__:{}", n))))
                } else if matches!(n.as_str(), "None" | "Ok" | "Err" | "Some") {
                    Ok(Ok(EvalValue::Enum {
                        enum_name: if matches!(n.as_str(), "None" | "Some") {
                            "Option".into()
                        } else {
                            "Result".into()
                        },
                        variant: n.clone(),
                        tuple_vals: vec![],
                        struct_vals: HashMap::new(),
                    }))
                } else {
                    Err(FastEvalFailure::RuntimeError {
                        code: "E0302",
                        message: format!("Undefined variable `{}`", n),
                    })
                }
            }
            Expr::Path { base, member } => {
                let joined = format!("{}__{}", base, member);
                if let Some(v) = self.consts.get(&joined).cloned() {
                    return Ok(Ok(v));
                }
                if let Some(ed) = self.enums.get(base).copied() {
                    if let Some(var) = ed.variants.iter().find(|v| &v.name == member) {
                        if let Some(code) = var.value {
                            return Ok(Ok(EvalValue::i64_val(code)));
                        }
                        if var.payload == VariantPayload::Unit {
                            return Ok(Ok(EvalValue::Enum {
                                enum_name: base.clone(),
                                variant: member.clone(),
                                tuple_vals: vec![],
                                struct_vals: HashMap::new(),
                            }));
                        }
                    }
                }
                Err(FastEvalFailure::NeedsNative(format!("Path `{}::{}` requires native execution", base, member)))
            }
            Expr::Unary { op, operand } => {
                if *op == "&" || *op == "&mut" {
                    return self.eval_expr_flow(operand, scopes);
                }
                if *op == "*" {
                    return Err(FastEvalFailure::NeedsNative("Raw pointer dereference requires native execution".into()));
                }
                let v = match self.eval_expr_flow(operand, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                match (*op, v) {
                    ("-", EvalValue::Int { v: x, bits, signed }) => {
                        if self.check_ub && bits == 64 && signed && x == (i64::MIN as i128) {
                            return Err(self.ub_trap("E0706", "Signed i64 negation overflow".into(), 0, 8));
                        }
                        Ok(Ok(EvalValue::Int { v: wrap_int(x.wrapping_neg(), bits, signed), bits, signed }))
                    }
                    ("-", EvalValue::Float(f)) => Ok(Ok(EvalValue::Float(-f))),
                    ("!", EvalValue::Bool(b)) => Ok(Ok(EvalValue::Bool(!b))),
                    ("!", EvalValue::Int { v: x, bits, signed }) => {
                        Ok(Ok(EvalValue::Int { v: wrap_int(!x, bits, signed), bits, signed }))
                    }
                    ("~", EvalValue::Int { v: x, bits, signed }) => {
                        Ok(Ok(EvalValue::Int { v: wrap_int(!x, bits, signed), bits, signed }))
                    }
                    _ => Err(FastEvalFailure::NeedsNative(format!("Unsupported unary op `{}`", op))),
                }
            }
            Expr::Binary { op, lhs, rhs } => {
                if *op == "&&" {
                    let lv = match self.eval_expr_flow(lhs, scopes)? {
                        Ok(v) => v,
                        Err(sc) => return Ok(Err(sc)),
                    };
                    if !lv.as_bool().unwrap_or(false) {
                        return Ok(Ok(EvalValue::Bool(false)));
                    }
                    let rv = match self.eval_expr_flow(rhs, scopes)? {
                        Ok(v) => v,
                        Err(sc) => return Ok(Err(sc)),
                    };
                    return Ok(Ok(EvalValue::Bool(rv.as_bool().unwrap_or(false))));
                }
                if *op == "||" {
                    let lv = match self.eval_expr_flow(lhs, scopes)? {
                        Ok(v) => v,
                        Err(sc) => return Ok(Err(sc)),
                    };
                    if lv.as_bool().unwrap_or(false) {
                        return Ok(Ok(EvalValue::Bool(true)));
                    }
                    let rv = match self.eval_expr_flow(rhs, scopes)? {
                        Ok(v) => v,
                        Err(sc) => return Ok(Err(sc)),
                    };
                    return Ok(Ok(EvalValue::Bool(rv.as_bool().unwrap_or(false))));
                }
                let lv = match self.eval_expr_flow(lhs, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                let rv = match self.eval_expr_flow(rhs, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                Ok(Ok(self.eval_binary(op, lv, rv)?))
            }
            Expr::Cast { expr, ty } => {
                let v = match self.eval_expr_flow(expr, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                Ok(Ok(cast_value(v, ty)?))
            }
            Expr::Try(inner) => {
                let v = match self.eval_expr_flow(inner, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                match v {
                    EvalValue::Enum { ref variant, ref tuple_vals, .. } if variant == "Ok" || variant == "Some" => {
                        Ok(Ok(tuple_vals.first().cloned().unwrap_or(EvalValue::Unit)))
                    }
                    EvalValue::Enum { ref variant, .. } if variant == "Err" || variant == "None" => {
                        Ok(Err(Flow::TryShortCircuit(v)))
                    }
                    other => Err(FastEvalFailure::RuntimeError {
                        code: "E0315",
                        message: format!("`?` applied to non-Result/Option value `{}`", other.to_display_string()),
                    }),
                }
            }
            Expr::Await(_) => Err(FastEvalFailure::NeedsNative("`.await` requires native async executor".into())),
            Expr::Field { base, field } => {
                let b = match self.eval_expr_flow(base, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                match b {
                    EvalValue::Struct { fields, name } => {
                        fields.get(field).cloned().map(Ok).ok_or_else(|| FastEvalFailure::RuntimeError {
                            code: "E0306",
                            message: format!("Missing field `{}` on `{}`", field, name),
                        })
                    }
                    EvalValue::Array { elems, .. } if field == "len" => Ok(Ok(EvalValue::i64_val(elems.len() as i64))),
                    EvalValue::Str(s) if field == "len" => Ok(Ok(EvalValue::i64_val(s.len() as i64))),
                    _ => Err(FastEvalFailure::NeedsNative(format!("Unsupported field access `.{}`", field))),
                }
            }
            Expr::Index { base, index } => {
                let b = match self.eval_expr_flow(base, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                let idx_v = match self.eval_expr_flow(index, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                let idx = idx_v.as_i128().unwrap_or(-1);
                match b {
                    EvalValue::Array { elems, .. } => {
                        if idx < 0 || (idx as usize) >= elems.len() {
                            return Err(self.ub_trap(
                                "E0702",
                                format!("Array index {} out of bounds for length {}", idx, elems.len()),
                                idx as i64,
                                1,
                            ));
                        }
                        Ok(Ok(elems[idx as usize].clone()))
                    }
                    EvalValue::Str(s) => {
                        let bytes = s.as_bytes();
                        if idx < 0 || (idx as usize) >= bytes.len() {
                            return Err(self.ub_trap(
                                "E0702",
                                format!("String index {} out of bounds for length {}", idx, bytes.len()),
                                idx as i64,
                                1,
                            ));
                        }
                        Ok(Ok(EvalValue::Int { v: bytes[idx as usize] as i128, bits: 8, signed: false }))
                    }
                    _ => Err(FastEvalFailure::NeedsNative("Indexing non-array value requires native execution".into())),
                }
            }
            Expr::Slice { base, start, end } => {
                let b = match self.eval_expr_flow(base, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                let len = match &b {
                    EvalValue::Array { elems, .. } => elems.len(),
                    EvalValue::Str(s) => s.len(),
                    _ => return Err(FastEvalFailure::NeedsNative("Slicing non-sequence requires native execution".into())),
                };
                let s = match start {
                    Some(e) => self.eval_expr(e, scopes)?.as_i128().unwrap_or(-1),
                    None => 0,
                };
                let e = match end {
                    Some(e) => self.eval_expr(e, scopes)?.as_i128().unwrap_or(-1),
                    None => len as i128,
                };
                if s < 0 || e < s || (e as usize) > len {
                    return Err(self.ub_trap(
                        "E0702",
                        format!("Slice range {}..{} out of bounds for length {}", s, e, len),
                        s as i64,
                        (e - s).max(0) as u64,
                    ));
                }
                match b {
                    EvalValue::Array { elems, .. } => Ok(Ok(EvalValue::Array {
                        elems: elems[s as usize..e as usize].to_vec(),
                        cols: 0,
                    })),
                    EvalValue::Str(st) => {
                        let slice_bytes = &st.as_bytes()[s as usize..e as usize];
                        Ok(Ok(EvalValue::Str(String::from_utf8_lossy(slice_bytes).into_owned())))
                    }
                    _ => unreachable!(),
                }
            }
            Expr::MultiIndex { base, row, col } => {
                let b = match self.eval_expr_flow(base, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                let r = self.eval_expr(row, scopes)?.as_i128().unwrap_or(-1);
                let c = self.eval_expr(col, scopes)?.as_i128().unwrap_or(-1);
                match b {
                    EvalValue::Array { elems, cols } => {
                        let stride = cols.max(1) as i128;
                        let idx = r * stride + c;
                        if r < 0 || c < 0 || c >= stride || idx < 0 || (idx as usize) >= elems.len() {
                            return Err(self.ub_trap(
                                "E0702",
                                format!("Matrix index [{}, {}] out of bounds", r, c),
                                idx as i64,
                                1,
                            ));
                        }
                        Ok(Ok(elems[idx as usize].clone()))
                    }
                    _ => Err(FastEvalFailure::NeedsNative("MultiIndex on non-matrix requires native execution".into())),
                }
            }
            Expr::StructLit { name, fields, .. } => {
                let mut map = HashMap::new();
                for (fname, fexpr) in fields {
                    let fv = match self.eval_expr_flow(fexpr, scopes)? {
                        Ok(v) => v,
                        Err(sc) => return Ok(Err(sc)),
                    };
                    map.insert(fname.clone(), fv);
                }
                if let Some(sd) = self.structs.get(name).copied() {
                    for f in &sd.fields {
                        map.entry(f.name.clone()).or_insert_with(|| default_value_for_type(&f.ty));
                    }
                }
                Ok(Ok(EvalValue::Struct { name: name.clone(), fields: map }))
            }
            Expr::EnumLit { enum_name, variant, tuple_args, struct_fields, .. } => {
                let mut tvals = Vec::with_capacity(tuple_args.len());
                for ta in tuple_args {
                    let tv = match self.eval_expr_flow(ta, scopes)? {
                        Ok(v) => v,
                        Err(sc) => return Ok(Err(sc)),
                    };
                    tvals.push(tv);
                }
                let mut smap = HashMap::new();
                for (fnm, fex) in struct_fields {
                    let fv = match self.eval_expr_flow(fex, scopes)? {
                        Ok(v) => v,
                        Err(sc) => return Ok(Err(sc)),
                    };
                    smap.insert(fnm.clone(), fv);
                }
                let en = enum_name.clone().unwrap_or_else(|| {
                    if matches!(variant.as_str(), "Ok" | "Err") {
                        "Result".into()
                    } else if matches!(variant.as_str(), "Some" | "None") {
                        "Option".into()
                    } else {
                        String::new()
                    }
                });
                Ok(Ok(EvalValue::Enum {
                    enum_name: en,
                    variant: variant.clone(),
                    tuple_vals: tvals,
                    struct_vals: smap,
                }))
            }
            Expr::Match { expr, arms } => {
                let val = match self.eval_expr_flow(expr, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                for arm in arms {
                    if let Some(bindings) = self.match_pattern(&arm.pat, &val, scopes) {
                        scopes.push(bindings);
                        let guard_ok = match &arm.guard {
                            Some(g) => self.eval_expr(g, scopes)?.as_bool().unwrap_or(false),
                            None => true,
                        };
                        if !guard_ok {
                            scopes.pop();
                            continue;
                        }
                        let mut last = EvalValue::Unit;
                        let mut out_flow = None;
                        for (idx, st) in arm.body.iter().enumerate() {
                            if idx + 1 == arm.body.len() {
                                if let Stmt::Expr(e) = st {
                                    match self.eval_expr_flow(e, scopes)? {
                                        Ok(v) => last = v,
                                        Err(fl) => out_flow = Some(fl),
                                    }
                                    continue;
                                }
                            }
                            match self.eval_stmt(st, scopes)? {
                                Flow::Continue => {}
                                fl => {
                                    out_flow = Some(fl);
                                    break;
                                }
                            }
                        }
                        scopes.pop();
                        if let Some(fl) = out_flow {
                            return Ok(Err(fl));
                        }
                        return Ok(Ok(last));
                    }
                }
                Ok(Ok(EvalValue::Unit))
            }
            Expr::ArrayLit(items) => {
                let mut elems = Vec::with_capacity(items.len());
                for it in items {
                    let v = match self.eval_expr_flow(it, scopes)? {
                        Ok(v) => v,
                        Err(sc) => return Ok(Err(sc)),
                    };
                    elems.push(v);
                }
                Ok(Ok(EvalValue::Array { elems, cols: 0 }))
            }
            Expr::ArrayRepeat { value, len } => {
                let v = match self.eval_expr_flow(value, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                Ok(Ok(EvalValue::Array { elems: vec![v; *len], cols: 0 }))
            }
            Expr::SizeOf(ty) => {
                let sz: i64 = match ty {
                    TypeExpr::I8 | TypeExpr::U8 | TypeExpr::Bool => 1,
                    TypeExpr::I16 | TypeExpr::U16 => 2,
                    TypeExpr::I32 | TypeExpr::U32 | TypeExpr::F32 => 4,
                    TypeExpr::I64 | TypeExpr::U64 | TypeExpr::F64 | TypeExpr::Isize | TypeExpr::Usize | TypeExpr::Ptr(_) => 8,
                    TypeExpr::I128 | TypeExpr::U128 | TypeExpr::Slice { .. } | TypeExpr::StrSlice => 16,
                    _ => return Err(FastEvalFailure::NeedsNative(format!("sizeof({}) requires native layout", ty.to_fef9()))),
                };
                Ok(Ok(EvalValue::i64_val(sz)))
            }
            Expr::Closure { params, body, .. } => {
                let mut captures = HashMap::new();
                for sc in scopes.iter() {
                    for (k, v) in sc {
                        captures.insert(k.clone(), v.clone());
                    }
                }
                Ok(Ok(EvalValue::Closure {
                    params: params.iter().map(|(n, _)| n.clone()).collect(),
                    body: body.clone(),
                    captures,
                }))
            }
            Expr::Call { callee, args, .. } => {
                let mut eval_args: Vec<(Option<String>, EvalValue)> = Vec::with_capacity(args.len());
                for (lbl, ex) in args {
                    let v = match self.eval_expr_flow(ex, scopes)? {
                        Ok(v) => v,
                        Err(sc) => return Ok(Err(sc)),
                    };
                    eval_args.push((lbl.clone(), v));
                }
                let res = self.eval_call(callee, eval_args, scopes)?;
                Ok(Ok(res))
            }
            Expr::MethodCall { receiver, method, args } => {
                let recv = match self.eval_expr_flow(receiver, scopes)? {
                    Ok(v) => v,
                    Err(sc) => return Ok(Err(sc)),
                };
                let mut eval_args = Vec::with_capacity(args.len());
                for (lbl, ex) in args {
                    let v = match self.eval_expr_flow(ex, scopes)? {
                        Ok(v) => v,
                        Err(sc) => return Ok(Err(sc)),
                    };
                    eval_args.push((lbl.clone(), v));
                }
                match recv {
                    EvalValue::Array { elems, .. } => {
                        match method.as_str() {
                            "len" => Ok(Ok(EvalValue::i64_val(elems.len() as i64))),
                            "is_empty" => Ok(Ok(EvalValue::Bool(elems.is_empty()))),
                            _ => Err(FastEvalFailure::NeedsNative(format!("Array method `{}` requires native execution", method))),
                        }
                    }
                    EvalValue::Str(s) => {
                        match method.as_str() {
                            "len" => Ok(Ok(EvalValue::i64_val(s.len() as i64))),
                            "is_empty" => Ok(Ok(EvalValue::Bool(s.is_empty()))),
                            _ => Err(FastEvalFailure::NeedsNative(format!("String method `{}` requires native execution", method))),
                        }
                    }
                    EvalValue::Enum { variant, .. } => {
                        match method.as_str() {
                            "is_some" => Ok(Ok(EvalValue::Bool(variant == "Some"))),
                            "is_none" => Ok(Ok(EvalValue::Bool(variant == "None"))),
                            "is_ok" => Ok(Ok(EvalValue::Bool(variant == "Ok"))),
                            "is_err" => Ok(Ok(EvalValue::Bool(variant == "Err"))),
                            _ => Err(FastEvalFailure::NeedsNative(format!("Enum method `{}` requires native execution", method))),
                        }
                    }
                    EvalValue::Struct { name, fields } => {
                        let mangled = format!("{}__{}", name, method);
                        let mdecl = self
                            .methods
                            .get(&(name.clone(), method.clone()))
                            .or_else(|| self.methods.get(&(name.clone(), mangled.clone())))
                            .or_else(|| self.functions.get(&mangled))
                            .copied()
                            .ok_or_else(|| {
                                FastEvalFailure::NeedsNative(format!("Method `{}.{}` not found in fast eval", name, method))
                            })?;
                        let ordered = self.order_args(mdecl, eval_args, true);
                        let self_obj = EvalValue::Struct { name, fields };
                        let ret = self.call_decl(mdecl, ordered, Some(self_obj))?;
                        Ok(Ok(ret))
                    }
                    _ => Err(FastEvalFailure::NeedsNative(format!("Method `.{}()` requires native execution", method))),
                }
            }
        }
    }

    fn order_args(
        &self,
        decl: &FnDecl,
        args: Vec<(Option<String>, EvalValue)>,
        skip_self: bool,
    ) -> Vec<EvalValue> {
        let param_names: Vec<&str> = decl
            .params
            .iter()
            .filter(|(n, _)| !(skip_self && n == "self"))
            .map(|(n, _)| n.as_str())
            .collect();
        let has_named = args.iter().any(|(l, _)| l.is_some());
        if !has_named {
            return args.into_iter().map(|(_, v)| v).collect();
        }
        let mut out = vec![EvalValue::Unit; param_names.len()];
        let mut pos = 0usize;
        for (lbl, v) in args {
            if let Some(name) = lbl {
                if let Some(idx) = param_names.iter().position(|p| *p == name) {
                    out[idx] = v;
                    continue;
                }
            }
            if pos < out.len() {
                out[pos] = v;
                pos += 1;
            }
        }
        out
    }

    fn eval_call(
        &mut self,
        callee: &str,
        args: Vec<(Option<String>, EvalValue)>,
        scopes: &mut Vec<HashMap<String, EvalValue>>,
    ) -> Result<EvalValue, FastEvalFailure> {
        if self.externs.contains(callee) {
            return Err(FastEvalFailure::NeedsNative(format!("extern \"C\" call `{}` requires native execution", callee)));
        }
        // Check closure variable first
        if let Some(EvalValue::Closure { params, body, captures }) = self.lookup_var(callee, scopes) {
            let mut frame = captures;
            for (p, (_, v)) in params.iter().zip(args.into_iter()) {
                frame.insert(p.clone(), v);
            }
            let mut cscopes = vec![frame];
            return match self.eval_block(&body, &mut cscopes)? {
                Flow::Return(v) => Ok(v),
                Flow::TryShortCircuit(v) => Ok(v),
                _ => Ok(EvalValue::Unit),
            };
        }
        // Safe pure builtins
        let vals: Vec<EvalValue> = args.iter().map(|(_, v)| v.clone()).collect();
        match callee {
            "checked_add_i64" => {
                let a = vals.first().and_then(EvalValue::as_i128).unwrap_or(0) as i64;
                let b = vals.get(1).and_then(EvalValue::as_i128).unwrap_or(0) as i64;
                return match a.checked_add(b) {
                    Some(sum) => Ok(EvalValue::i64_val(sum)),
                    None => Err(self.ub_trap("E0706", format!("Signed i64 overflow in checked_add_i64({}, {})", a, b), 0, 8)),
                };
            }
            "sqrt" => {
                let x = vals.first().and_then(EvalValue::as_f64).unwrap_or(0.0);
                return Ok(EvalValue::Float(x.sqrt()));
            }
            "abs" => {
                return match vals.first() {
                    Some(EvalValue::Float(f)) => Ok(EvalValue::Float(f.abs())),
                    Some(EvalValue::Int { v, bits, signed }) => Ok(EvalValue::Int { v: v.abs(), bits: *bits, signed: *signed }),
                    _ => Ok(EvalValue::i64_val(0)),
                };
            }
            "floor" => return Ok(EvalValue::Float(vals.first().and_then(EvalValue::as_f64).unwrap_or(0.0).floor())),
            "ceil" => return Ok(EvalValue::Float(vals.first().and_then(EvalValue::as_f64).unwrap_or(0.0).ceil())),
            "round" => return Ok(EvalValue::Float(vals.first().and_then(EvalValue::as_f64).unwrap_or(0.0).round())),
            "str_len" => {
                let l = match vals.first() {
                    Some(EvalValue::Str(s)) => s.len() as i64,
                    _ => 0,
                };
                return Ok(EvalValue::i64_val(l));
            }
            "print_i64" | "print_u64" | "print_f64" | "print_str" | "println_str" => {
                if let Some(v) = vals.first() {
                    self.captured_stdout.push(v.to_display_string());
                }
                return Ok(EvalValue::Unit);
            }
            "print_f64_fixed" => {
                let f = vals.first().and_then(EvalValue::as_f64).unwrap_or(0.0);
                let prec = vals.get(1).and_then(EvalValue::as_usize).unwrap_or(6).min(15);
                self.captured_stdout.push(format!("{:.1$}", f, prec));
                return Ok(EvalValue::Unit);
            }
            "assert" => {
                let ok = vals.first().and_then(EvalValue::as_bool).unwrap_or(false);
                if !ok {
                    return Err(FastEvalFailure::RuntimeError {
                        code: "E0601",
                        message: "Assertion failed".into(),
                    });
                }
                return Ok(EvalValue::Unit);
            }
            "exit" => {
                let code = vals.first().and_then(EvalValue::as_i128).unwrap_or(1) as i64;
                if code == 0 {
                    return Ok(EvalValue::Unit);
                }
                return Err(FastEvalFailure::RuntimeError {
                    code: "E0601",
                    message: format!("Called exit({})", code),
                });
            }
            _ => {}
        }
        // Explicitly reject raw/OS intrinsics cleanly without spawning a linker
        if matches!(
            callee,
            "alloc_bytes"
                | "free_bytes"
                | "realloc_bytes"
                | "memcpy_bytes"
                | "memcmp_bytes"
                | "u64_to_ptr"
                | "ptr_to_u64"
                | "file_read_all"
                | "file_write_all"
                | "mmio_read32"
                | "mmio_write32"
                | "mmio_read8"
                | "mmio_write8"
                | "ptr_read_u8"
                | "ptr_write_u8"
                | "ptr_read_u32"
                | "ptr_write_u32"
                | "ptr_read_u64"
                | "ptr_write_u64"
                | "ptr_read_f64"
                | "ptr_write_f64"
                | "ptr_read_f32"
                | "ptr_write_f32"
                | "spawn"
                | "block_on"
        ) || callee.starts_with("net_")
            || callee.starts_with("fs_")
            || callee.starts_with("env_")
            || callee.starts_with("proc_")
            || callee.starts_with("rand_")
            || callee.starts_with("time_")
            || callee.starts_with("tls_")
            || callee.starts_with("http_")
            || callee.starts_with("thread_")
            || callee.starts_with("sync_")
            || callee.starts_with("ptr_read__")
            || callee.starts_with("ptr_write__")
            || callee.starts_with("drop_in_place__")
        {
            return Err(FastEvalFailure::NeedsNative(format!(
                "Builtin `{}` requires native runtime",
                callee
            )));
        }

        if let Some(decl) = self.functions.get(callee).copied() {
            let ordered = self.order_args(decl, args, false);
            return self.call_decl(decl, ordered, None);
        }

        Err(FastEvalFailure::NeedsNative(format!(
            "Function `{}` not supported in fast AST eval",
            callee
        )))
    }

    fn eval_binary(&mut self, op: &str, lhs: EvalValue, rhs: EvalValue) -> Result<EvalValue, FastEvalFailure> {
        if op == "@" {
            if let (
                EvalValue::Array { elems: a, cols: k_cols },
                EvalValue::Array { elems: b, cols: n_cols },
            ) = (lhs, rhs)
            {
                let k = k_cols.max(1);
                let n = n_cols.max(1);
                let m = a.len() / k;
                if k * m != a.len() || b.len() / n != k || k * n != b.len() {
                    return Err(FastEvalFailure::RuntimeError {
                        code: "E0310",
                        message: format!("Matrix shape mismatch in fast eval: ({}x{}) @ ({}x{})", m, k, b.len() / n, n),
                    });
                }
                let mut out = vec![EvalValue::Float(0.0); m * n];
                for i in 0..m {
                    for j in 0..n {
                        let mut acc = 0.0f64;
                        for t in 0..k {
                            acc += a[i * k + t].as_f64().unwrap_or(0.0) * b[t * n + j].as_f64().unwrap_or(0.0);
                        }
                        out[i * n + j] = EvalValue::Float(acc);
                    }
                }
                return Ok(EvalValue::Array { elems: out, cols: n });
            }
            return Err(FastEvalFailure::NeedsNative("Matrix `@` requires 2D float matrices".into()));
        }

        if op == "==" {
            return Ok(EvalValue::Bool(values_equal(&lhs, &rhs)));
        }
        if op == "!=" {
            return Ok(EvalValue::Bool(!values_equal(&lhs, &rhs)));
        }

        match (lhs, rhs) {
            (
                EvalValue::Int { v: a, bits: ab, signed: asgn },
                EvalValue::Int { v: b, bits: bb, signed: bsgn },
            ) => {
                let bits = ab.max(bb);
                let signed = asgn && bsgn;
                let check_i64 = self.check_ub && bits == 64 && signed;
                let res = match op {
                    "+" => {
                        if check_i64 && (a as i64).checked_add(b as i64).is_none() {
                            return Err(self.ub_trap("E0706", format!("Signed i64 overflow: {} + {}", a, b), 0, 8));
                        }
                        wrap_int(a.wrapping_add(b), bits, signed)
                    }
                    "-" => {
                        if check_i64 && (a as i64).checked_sub(b as i64).is_none() {
                            return Err(self.ub_trap("E0706", format!("Signed i64 overflow: {} - {}", a, b), 0, 8));
                        }
                        wrap_int(a.wrapping_sub(b), bits, signed)
                    }
                    "*" => {
                        if check_i64 && (a as i64).checked_mul(b as i64).is_none() {
                            return Err(self.ub_trap("E0706", format!("Signed i64 overflow: {} * {}", a, b), 0, 8));
                        }
                        wrap_int(a.wrapping_mul(b), bits, signed)
                    }
                    "/" => {
                        if b == 0 {
                            return Err(FastEvalFailure::RuntimeError {
                                code: "E0706",
                                message: "Division by zero".into(),
                            });
                        }
                        if check_i64 && (a as i64) == i64::MIN && (b as i64) == -1 {
                            return Err(self.ub_trap("E0706", "Signed i64 division overflow".into(), 0, 8));
                        }
                        wrap_int(a.wrapping_div(b), bits, signed)
                    }
                    "%" => {
                        if b == 0 {
                            return Err(FastEvalFailure::RuntimeError {
                                code: "E0706",
                                message: "Remainder by zero".into(),
                            });
                        }
                        wrap_int(a.wrapping_rem(b), bits, signed)
                    }
                    "&" => wrap_int(a & b, bits, signed),
                    "|" => wrap_int(a | b, bits, signed),
                    "^" => wrap_int(a ^ b, bits, signed),
                    "<<" => wrap_int(a.wrapping_shl((b & 127) as u32), bits, signed),
                    ">>" => wrap_int(a.wrapping_shr((b & 127) as u32), bits, signed),
                    "<" => return Ok(EvalValue::Bool(a < b)),
                    "<=" => return Ok(EvalValue::Bool(a <= b)),
                    ">" => return Ok(EvalValue::Bool(a > b)),
                    ">=" => return Ok(EvalValue::Bool(a >= b)),
                    _ => return Err(FastEvalFailure::NeedsNative(format!("Unsupported int op `{}`", op))),
                };
                Ok(EvalValue::Int { v: res, bits, signed })
            }
            (EvalValue::Float(a), EvalValue::Float(b)) => match op {
                "+" => Ok(EvalValue::Float(a + b)),
                "-" => Ok(EvalValue::Float(a - b)),
                "*" => Ok(EvalValue::Float(a * b)),
                "/" => Ok(EvalValue::Float(a / b)),
                "%" => Ok(EvalValue::Float(a % b)),
                "<" => Ok(EvalValue::Bool(a < b)),
                "<=" => Ok(EvalValue::Bool(a <= b)),
                ">" => Ok(EvalValue::Bool(a > b)),
                ">=" => Ok(EvalValue::Bool(a >= b)),
                _ => Err(FastEvalFailure::NeedsNative(format!("Unsupported float op `{}`", op))),
            },
            (EvalValue::Int { v: a, .. }, EvalValue::Float(b)) => {
                self.eval_binary(op, EvalValue::Float(a as f64), EvalValue::Float(b))
            }
            (EvalValue::Float(a), EvalValue::Int { v: b, .. }) => {
                self.eval_binary(op, EvalValue::Float(a), EvalValue::Float(b as f64))
            }
            _ => Err(FastEvalFailure::NeedsNative(format!("Unsupported operand types for `{}`", op))),
        }
    }

    fn match_pattern(
        &mut self,
        pat: &Pattern,
        val: &EvalValue,
        scopes: &mut Vec<HashMap<String, EvalValue>>,
    ) -> Option<HashMap<String, EvalValue>> {
        match pat {
            Pattern::Wildcard => Some(HashMap::new()),
            Pattern::Binding(name) => {
                let mut m = HashMap::new();
                m.insert(name.clone(), val.clone());
                Some(m)
            }
            Pattern::Literal(expr) => {
                let pv = self.eval_expr(expr, scopes).ok()?;
                if values_equal(&pv, val) { Some(HashMap::new()) } else { None }
            }
            Pattern::Variant { variant, bindings, field_bindings, .. } => {
                if let EvalValue::Enum { variant: vname, tuple_vals, struct_vals, .. } = val {
                    if vname != variant {
                        return None;
                    }
                    let mut m = HashMap::new();
                    for (bname, tv) in bindings.iter().zip(tuple_vals.iter()) {
                        if bname != "_" {
                            m.insert(bname.clone(), tv.clone());
                        }
                    }
                    for (fname, bname) in field_bindings {
                        if bname != "_" {
                            if let Some(fv) = struct_vals.get(fname) {
                                m.insert(bname.clone(), fv.clone());
                            }
                        }
                    }
                    return Some(m);
                }
                None
            }
        }
    }
}


