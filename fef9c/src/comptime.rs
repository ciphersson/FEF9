use std::collections::HashMap;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq)]
pub enum ConstValue { Int(i64), Float(f64), Bool(bool), Unit }

impl ConstValue {
    pub fn to_llvm_literal(&self) -> String {
        match self {
            ConstValue::Int(v) => format!("i64 {}", v),
            ConstValue::Float(v) => format!("double {:e}", v),
            ConstValue::Bool(b) => format!("i1 {}", if *b { 1 } else { 0 }),
            ConstValue::Unit => "void".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ComptimeError {
    pub code: &'static str, pub stage: &'static str, pub message: String,
    pub steps_executed: usize, pub step_limit: usize,
}

#[derive(Debug, Clone)]
pub enum ComptimeStmt {
    Let { name: String, value: ComptimeExpr },
    Assign { name: String, value: ComptimeExpr },
    If { cond: ComptimeExpr, then_body: Vec<ComptimeStmt>, else_body: Vec<ComptimeStmt> },
    While { cond: ComptimeExpr, body: Vec<ComptimeStmt> },
    Return(Option<ComptimeExpr>),
}

#[derive(Debug, Clone)]
pub enum ComptimeExpr {
    Literal(ConstValue),
    Var(String),
    Binary { op: &'static str, lhs: Box<ComptimeExpr>, rhs: Box<ComptimeExpr> },
    Call { callee: String, args: Vec<ComptimeExpr> },
}

#[derive(Debug, Clone)]
pub struct ComptimeFn {
    pub name: String, pub params: Vec<String>, pub effects: Vec<String>, pub body: Vec<ComptimeStmt>,
}

enum Flow { Continue, Return(ConstValue) }

pub struct ComptimeEvaluator { functions: HashMap<String, ComptimeFn>, step_limit: usize, steps: usize }

impl ComptimeEvaluator {
    pub fn new(step_limit: usize) -> Self { Self { functions: HashMap::new(), step_limit, steps: 0 } }
    pub fn register_fn(&mut self, func: ComptimeFn) { self.functions.insert(func.name.clone(), func); }
    fn tick(&mut self, ctx: &str) -> Result<(), ComptimeError> {
        self.steps += 1;
        if self.steps > self.step_limit {
            return Err(ComptimeError { code: "E0802", stage: "comptime", message: format!("Step limit ({}) exceeded in `{}`", self.step_limit, ctx), steps_executed: self.steps, step_limit: self.step_limit });
        }
        Ok(())
    }
    pub fn eval_entry(&mut self, fn_name: &str, args: Vec<ConstValue>) -> Result<ConstValue, ComptimeError> {
        self.steps = 0;
        self.call_fn(fn_name, args)
    }
    fn call_fn(&mut self, fn_name: &str, args: Vec<ConstValue>) -> Result<ConstValue, ComptimeError> {
        let func = self.functions.get(fn_name).cloned().ok_or_else(|| ComptimeError { code: "E0803", stage: "comptime", message: format!("Not found: {}", fn_name), steps_executed: self.steps, step_limit: self.step_limit })?;
        for eff in &func.effects {
            if eff != "pure" && eff != "no_alloc" {
                return Err(ComptimeError { code: "E0801", stage: "comptime", message: format!("Forbidden effect `{}` in `{}`", eff, func.name), steps_executed: self.steps, step_limit: self.step_limit });
            }
        }
        let mut env = HashMap::new();
        for (p, v) in func.params.iter().zip(args.into_iter()) { env.insert(p.clone(), v); }
        match self.eval_block(&func.name, &func.body, &mut env)? {
            Flow::Return(v) => Ok(v),
            Flow::Continue => Ok(ConstValue::Unit),
        }
    }
    fn eval_block(&mut self, ctx: &str, stmts: &[ComptimeStmt], env: &mut HashMap<String, ConstValue>) -> Result<Flow, ComptimeError> {
        for s in stmts {
            self.tick(ctx)?;
            match s {
                ComptimeStmt::Let { name, value } | ComptimeStmt::Assign { name, value } => {
                    let v = self.eval_expr(ctx, value, env)?; env.insert(name.clone(), v);
                }
                ComptimeStmt::If { cond, then_body, else_body } => {
                    let ConstValue::Bool(f) = self.eval_expr(ctx, cond, env)? else { panic!("Expected bool"); };
                    if let Flow::Return(v) = self.eval_block(ctx, if f { then_body } else { else_body }, env)? { return Ok(Flow::Return(v)); }
                }
                ComptimeStmt::While { cond, body } => loop {
                    self.tick(ctx)?;
                    let ConstValue::Bool(f) = self.eval_expr(ctx, cond, env)? else { panic!("Expected bool"); };
                    if !f { break; }
                    if let Flow::Return(v) = self.eval_block(ctx, body, env)? { return Ok(Flow::Return(v)); }
                },
                ComptimeStmt::Return(Some(e)) => return Ok(Flow::Return(self.eval_expr(ctx, e, env)?)),
                ComptimeStmt::Return(None) => return Ok(Flow::Return(ConstValue::Unit)),
            }
        }
        Ok(Flow::Continue)
    }
    fn eval_expr(&mut self, ctx: &str, expr: &ComptimeExpr, env: &HashMap<String, ConstValue>) -> Result<ConstValue, ComptimeError> {
        self.tick(ctx)?;
        match expr {
            ComptimeExpr::Literal(v) => Ok(v.clone()),
            ComptimeExpr::Var(n) => Ok(env.get(n).cloned().unwrap()),
            ComptimeExpr::Binary { op, lhs, rhs } => {
                let (l, r) = (self.eval_expr(ctx, lhs, env)?, self.eval_expr(ctx, rhs, env)?);
                match (l, r, *op) {
                    (ConstValue::Int(a), ConstValue::Int(b), "+") => Ok(ConstValue::Int(a.wrapping_add(b))),
                    (ConstValue::Int(a), ConstValue::Int(b), "-") => Ok(ConstValue::Int(a.wrapping_sub(b))),
                    (ConstValue::Int(a), ConstValue::Int(b), "*") => Ok(ConstValue::Int(a.wrapping_mul(b))),
                    (ConstValue::Int(a), ConstValue::Int(b), "<") => Ok(ConstValue::Bool(a < b)),
                    (ConstValue::Int(a), ConstValue::Int(b), "==") => Ok(ConstValue::Bool(a == b)),
                    _ => Err(ComptimeError { code: "E0807", stage: "comptime", message: format!("Unsupported op `{}`", op), steps_executed: self.steps, step_limit: self.step_limit }),
                }
            }
            ComptimeExpr::Call { callee, args } => {
                let mut ev = Vec::new();
                for a in args { ev.push(self.eval_expr(ctx, a, env)?); }
                self.call_fn(callee, ev)
            }
        }
    }
}
