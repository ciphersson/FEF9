use std::collections::{HashMap, HashSet};
use serde::Serialize;
use crate::{Expr, Pattern, Program, Stmt, TypeExpr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum RefMode {
    Shared,
    Exclusive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaceRange {
    Whole,
    Slice { start: usize, end: usize },
}

impl PlaceRange {
    fn overlaps(&self, other: &PlaceRange) -> bool {
        match (self, other) {
            (PlaceRange::Whole, _) | (_, PlaceRange::Whole) => true,
            (PlaceRange::Slice { start: s1, end: e1 }, PlaceRange::Slice { start: s2, end: e2 }) => {
                s1 < e2 && s2 < e1
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PlaceSeg<'a> {
    Field(&'a str),
    ConstIdx(i64),
    DynIdx,
}

fn root_var(place: &str) -> &str {
    place
        .find(|c| c == '.' || c == '[')
        .map(|i| &place[..i])
        .unwrap_or(place)
}

fn split_place_segments(place: &str) -> (&str, Vec<PlaceSeg<'_>>) {
    let root = root_var(place);
    let mut rest = &place[root.len()..];
    let mut segs = Vec::new();
    while !rest.is_empty() {
        if let Some(after_dot) = rest.strip_prefix('.') {
            let end = after_dot.find(|c| c == '.' || c == '[').unwrap_or(after_dot.len());
            segs.push(PlaceSeg::Field(&after_dot[..end]));
            rest = &after_dot[end..];
        } else if let Some(after_lb) = rest.strip_prefix('[') {
            if let Some(rb) = after_lb.find(']') {
                let inner = &after_lb[..rb];
                if inner == "*" {
                    segs.push(PlaceSeg::DynIdx);
                } else if let Ok(idx) = inner.parse::<i64>() {
                    segs.push(PlaceSeg::ConstIdx(idx));
                } else {
                    segs.push(PlaceSeg::DynIdx);
                }
                rest = &after_lb[rb + 1..];
            } else {
                segs.push(PlaceSeg::DynIdx);
                break;
            }
        } else {
            break;
        }
    }
    (root, segs)
}

fn places_conflict(p1: &str, p2: &str) -> bool {
    let (r1, s1) = split_place_segments(p1);
    let (r2, s2) = split_place_segments(p2);
    if r1 != r2 {
        return false;
    }
    for (a, b) in s1.iter().zip(s2.iter()) {
        match (a, b) {
            (PlaceSeg::DynIdx, _) | (_, PlaceSeg::DynIdx) => return true,
            (PlaceSeg::Field(fa), PlaceSeg::Field(fb)) if fa != fb => return false,
            (PlaceSeg::ConstIdx(ia), PlaceSeg::ConstIdx(ib)) if ia != ib => return false,
            (PlaceSeg::Field(_), PlaceSeg::ConstIdx(_))
            | (PlaceSeg::ConstIdx(_), PlaceSeg::Field(_)) => return false,
            _ => {}
        }
    }
    true
}

fn place_has_dyn_idx(place: &str) -> bool {
    place.contains("[*]")
}

struct Loan {
    place: String,
    range: PlaceRange,
    mode: RefMode,
    scope_depth: usize,
    holder: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BorrowError {
    pub code: &'static str,
    pub severity: &'static str,
    pub stage: &'static str,
    pub symbol: String,
    pub message: String,
}

pub struct BorrowChecker {
    moved: HashMap<String, bool>,
    maybe_moved: HashSet<String>,
    owned_structs: HashSet<String>,
    struct_names: HashSet<String>,
    static_names: HashSet<String>,
    param_names: HashSet<String>,
    fn_locals: HashSet<String>,
    local_arrays: HashSet<String>,
    active_arenas: HashSet<String>,
    ref_enums: HashSet<String>,
    ref_holding_vars: HashSet<String>,
    var_decl_depth: HashMap<String, usize>,
    local_borrows: HashMap<String, Vec<String>>,
    loop_outer_owned: Vec<HashSet<String>>,
    fn_ret_types: HashMap<String, TypeExpr>,
    loans: Vec<Loan>,
    scope_depth: usize,
    errors: Vec<BorrowError>,
}

impl Default for BorrowChecker {
    fn default() -> Self {
        Self::new()
    }
}

impl BorrowChecker {
    pub fn new() -> Self {
        Self {
            moved: HashMap::new(),
            maybe_moved: HashSet::new(),
            owned_structs: HashSet::new(),
            struct_names: HashSet::new(),
            static_names: HashSet::new(),
            param_names: HashSet::new(),
            fn_locals: HashSet::new(),
            local_arrays: HashSet::new(),
            active_arenas: HashSet::new(),
            ref_enums: HashSet::new(),
            ref_holding_vars: HashSet::new(),
            var_decl_depth: HashMap::new(),
            local_borrows: HashMap::new(),
            loop_outer_owned: Vec::new(),
            fn_ret_types: HashMap::new(),
            loans: Vec::new(),
            scope_depth: 0,
            errors: Vec::new(),
        }
    }

    pub fn enter_scope(&mut self) {
        self.scope_depth += 1;
    }

    pub fn leave_scope(&mut self) {
        let depth = self.scope_depth;
        self.loans.retain(|l| l.scope_depth < depth);
        self.scope_depth = self.scope_depth.saturating_sub(1);
    }

    /// Scans source for forbidden manual lifetime annotations (`<'a>`), ignoring strings & comments.
    pub fn check_no_manual_lifetimes(&mut self, source: &str) {
        let b = source.as_bytes();
        let mut i = 0;
        let mut in_str = false;
        let mut in_line_comment = false;
        while i < b.len() {
            let c = b[i];
            if in_line_comment {
                if c == b'\n' {
                    in_line_comment = false;
                }
                i += 1;
                continue;
            }
            if in_str {
                if c == b'\\' {
                    i += 2;
                    continue;
                }
                if c == b'"' {
                    in_str = false;
                }
                i += 1;
                continue;
            }
            if c == b'/' && i + 1 < b.len() && b[i + 1] == b'/' {
                in_line_comment = true;
                i += 2;
                continue;
            }
            if c == b'"' {
                in_str = true;
                i += 1;
                continue;
            }
            if c == b'<' && i + 1 < b.len() && b[i + 1] == b'\'' {
                self.errors.push(BorrowError {
                    code: "E0401",
                    severity: "error",
                    stage: "borrowck",
                    symbol: "<source>".into(),
                    message: "Manual lifetimes forbidden in FEF9".into(),
                });
                break;
            }
            i += 1;
        }
    }

    pub fn bind_owned(&mut self, name: &str) {
        self.moved.insert(name.into(), false);
        self.maybe_moved.remove(name);
    }

    pub fn borrow(&mut self, place: &str, range: PlaceRange, mode: RefMode) -> Result<(), BorrowError> {
        self.borrow_with_holder(place, range, mode, None)
    }

    fn borrow_with_holder(
        &mut self,
        place: &str,
        range: PlaceRange,
        mode: RefMode,
        holder: Option<String>,
    ) -> Result<(), BorrowError> {
        let root = root_var(place);
        if self.moved.get(root).copied().unwrap_or(false) {
            let e = BorrowError {
                code: "E0403",
                severity: "error",
                stage: "borrowck",
                symbol: place.into(),
                message: format!("Cannot borrow moved value `{}`", place),
            };
            self.errors.push(e.clone());
            return Err(e);
        }
        if self.maybe_moved.contains(root) {
            let e = BorrowError {
                code: "E0407",
                severity: "error",
                stage: "borrowck",
                symbol: place.into(),
                message: format!(
                    "Cannot borrow possibly-moved value `{}` (moved on a conditional branch without reinitialization)",
                    place
                ),
            };
            self.errors.push(e.clone());
            return Err(e);
        }
        for a in &self.loans {
            if places_conflict(&a.place, place)
                && a.range.overlaps(&range)
                && (a.mode == RefMode::Exclusive || mode == RefMode::Exclusive)
            {
                let is_dyn = place_has_dyn_idx(&a.place) || place_has_dyn_idx(place);
                let (code, msg) = if is_dyn {
                    (
                        "E0406",
                        format!(
                            "Overlapping dynamic-index borrow on `{}`; use `split_at_mut` for disjoint mutable slices",
                            place
                        ),
                    )
                } else {
                    let msg = if let Some(ref h) = a.holder {
                        format!(
                            "Overlapping {:?} borrow on `{}` (conflicts with active {:?} borrow held by `{}`)",
                            mode, place, a.mode, h
                        )
                    } else {
                        format!("Overlapping {:?} borrow on `{}`", mode, place)
                    };
                    ("E0402", msg)
                };
                let e = BorrowError {
                    code,
                    severity: "error",
                    stage: "borrowck",
                    symbol: place.into(),
                    message: msg,
                };
                self.errors.push(e.clone());
                return Err(e);
            }
        }
        self.loans.push(Loan {
            place: place.into(),
            range,
            mode,
            scope_depth: self.scope_depth,
            holder,
        });
        Ok(())
    }

    pub fn split_at_mut(&mut self, place: &str, mid: usize, len: usize) -> Result<(), BorrowError> {
        self.borrow(place, PlaceRange::Slice { start: 0, end: mid }, RefMode::Exclusive)?;
        self.borrow(place, PlaceRange::Slice { start: mid, end: len }, RefMode::Exclusive)
    }

    fn is_owned_struct_ty(&self, ty: &TypeExpr) -> bool {
        match ty {
            TypeExpr::Named(sn) => {
                if sn == "ArenaBytes" || sn == "ArenaRef" || sn.starts_with("ArenaRef__") {
                    return false;
                }
                self.struct_names.contains(sn)
                    || sn == "String"
                    || sn.starts_with("Vec__")
                    || sn.starts_with("HashMap__")
                    || sn.starts_with("Box__")
                    || sn.starts_with("Arena__")
                    || sn == "ByteArena"
            }
            TypeExpr::Generic { name, .. } => {
                if matches!(name.as_str(), "ArenaRef" | "ArenaBytes") {
                    return false;
                }
                self.struct_names.contains(name)
                    || matches!(name.as_str(), "Vec" | "HashMap" | "Box" | "Arena")
            }
            _ => false,
        }
    }

    fn ty_contains_borrow(&self, ty: &TypeExpr) -> bool {
        match ty {
            TypeExpr::Slice { .. } | TypeExpr::StrSlice => true,
            // Raw untyped `ptr`/`str` parses as `Ptr(U8)`; typed `&T` / `&mut T` (T != u8) are borrows.
            TypeExpr::Ptr(inner) => !matches!(inner.as_ref(), TypeExpr::U8),
            TypeExpr::Array { elem, .. } | TypeExpr::Matrix { elem, .. } => {
                self.ty_contains_borrow(elem)
            }
            TypeExpr::Named(n) => self.ref_enums.contains(n),
            TypeExpr::Generic { args, .. } => args.iter().any(|a| self.ty_contains_borrow(a)),
            _ => false,
        }
    }

    fn check_closure_no_mut_capture(&mut self, fn_name: &str, stmts: &[Stmt]) {
        for s in stmts {
            match s {
                Stmt::Assign { target, .. } => {
                    if let Expr::Field { base, field } = target {
                        if matches!(base.as_ref(), Expr::Ident(n) if n == "self") {
                            self.errors.push(BorrowError {
                                code: "E0411",
                                severity: "error",
                                stage: "borrowck",
                                symbol: field.clone(),
                                message: format!(
                                    "Closures capture by value and cannot mutate outer binding `{}` in `{}`",
                                    field, fn_name
                                ),
                            });
                        }
                    }
                }
                Stmt::If { then_body, else_body, .. } => {
                    self.check_closure_no_mut_capture(fn_name, then_body);
                    self.check_closure_no_mut_capture(fn_name, else_body);
                }
                Stmt::While { body, .. }
                | Stmt::Loop { body }
                | Stmt::For { body, .. }
                | Stmt::Unsafe(body)
                | Stmt::Arena { body, .. } => {
                    self.check_closure_no_mut_capture(fn_name, body);
                }
                Stmt::Match { arms, .. } => {
                    for a in arms {
                        self.check_closure_no_mut_capture(fn_name, &a.body);
                    }
                }
                Stmt::Expr(Expr::MethodCall { receiver, method, .. }) => {
                    if is_mutating_method(method) {
                        if let Expr::Field { base, field } = receiver.as_ref() {
                            if matches!(base.as_ref(), Expr::Ident(n) if n == "self") {
                                self.errors.push(BorrowError {
                                    code: "E0411",
                                    severity: "error",
                                    stage: "borrowck",
                                    symbol: field.clone(),
                                    message: format!(
                                        "Closures capture by value and cannot mutate outer binding `{}` via `.{}()`",
                                        field, method
                                    ),
                                });
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub fn check_program(&mut self, program: &Program) {
        self.struct_names = program.structs.iter().map(|s| s.name.clone()).collect();
        self.static_names = program.statics.iter().map(|s| s.name.clone()).collect();
        self.ref_enums.clear();
        for e in &program.enums {
            let has_ref = e.variants.iter().any(|v| match &v.payload {
                crate::VariantPayload::Tuple(ts) => ts.iter().any(|t| self.ty_contains_borrow(t)),
                crate::VariantPayload::Struct(fs) => fs.iter().any(|f| self.ty_contains_borrow(&f.ty)),
                crate::VariantPayload::Unit => false,
            });
            if has_ref {
                self.ref_enums.insert(e.name.clone());
            }
        }

        // E0409: Ban borrowed reference/slice fields in user structs (raw `ptr` stays allowed).
        // E0410: Ban borrowed references held across `.await` in lowered `__Future_*` structs.
        for s in &program.structs {
            if s.name.starts_with("__Future_") {
                for sf in &s.fields {
                    if self.ty_contains_borrow(&sf.ty) {
                        let fn_disp = s.name.strip_prefix("__Future_").unwrap_or(&s.name);
                        self.errors.push(BorrowError {
                            code: "E0410",
                            severity: "error",
                            stage: "borrowck",
                            symbol: sf.name.clone(),
                            message: format!(
                                "`async fn {}` cannot hold borrowed reference `{}` across `.await`; pass owned values or `ArenaRef<T>`",
                                fn_disp, sf.name
                            ),
                        });
                    }
                }
                continue;
            }
            if s.name.starts_with("__Closure_") {
                continue;
            }
            for sf in &s.fields {
                if self.ty_contains_borrow(&sf.ty) {
                    self.errors.push(BorrowError {
                        code: "E0409",
                        severity: "error",
                        stage: "borrowck",
                        symbol: sf.name.clone(),
                        message: format!(
                            "Struct `{}` cannot store borrowed reference field `{}`; store owned data, an `i64` index, or an `ArenaRef<T>`",
                            s.name, sf.name
                        ),
                    });
                }
            }
        }

        self.fn_ret_types.clear();
        for f in program.all_functions() {
            self.fn_ret_types.insert(f.name.clone(), f.ret_type.clone());
        }
        for f in program.all_functions() {
            // E0411: Closures capture by value and cannot mutate outer bindings.
            if f.name.starts_with("__Closure_") && f.name.ends_with("__call") {
                self.check_closure_no_mut_capture(&f.name, &f.stmts);
            }
            self.loans.clear();
            self.moved.clear();
            self.maybe_moved.clear();
            self.owned_structs.clear();
            self.param_names.clear();
            self.fn_locals.clear();
            self.local_arrays.clear();
            self.active_arenas.clear();
            self.ref_holding_vars.clear();
            self.var_decl_depth.clear();
            self.local_borrows.clear();
            self.loop_outer_owned.clear();
            self.scope_depth = 0;
            self.enter_scope();
            for (p, ty) in &f.params {
                self.bind_owned(p);
                self.param_names.insert(p.clone());
                self.var_decl_depth.insert(p.clone(), 0);
                if self.is_owned_struct_ty(ty) {
                    self.owned_structs.insert(p.clone());
                }
                if self.ty_contains_borrow(ty) {
                    self.ref_holding_vars.insert(p.clone());
                }
            }
            self.check_block(&f.stmts);
            self.leave_scope();
        }
    }

    fn check_not_moved(&mut self, name: &str) {
        let root = root_var(name);
        if self.moved.get(root).copied().unwrap_or(false) {
            self.errors.push(BorrowError {
                code: "E0403",
                severity: "error",
                stage: "borrowck",
                symbol: name.into(),
                message: format!("Use of moved value `{}`", name),
            });
        } else if self.maybe_moved.contains(root) {
            self.errors.push(BorrowError {
                code: "E0407",
                severity: "error",
                stage: "borrowck",
                symbol: name.into(),
                message: format!(
                    "Use of possibly-moved value `{}` (moved on a conditional branch without reinitialization)",
                    name
                ),
            });
        }
    }

    fn maybe_move(&mut self, expr: &Expr) {
        if let Expr::Ident(n) = expr {
            if self.owned_structs.contains(n) {
                self.check_not_moved(n);
                if self.loans.iter().any(|l| places_conflict(&l.place, n)) {
                    self.errors.push(BorrowError {
                        code: "E0402",
                        severity: "error",
                        stage: "borrowck",
                        symbol: n.clone(),
                        message: format!("Cannot move `{}` while actively borrowed", n),
                    });
                }
                self.moved.insert(n.clone(), true);
                self.maybe_moved.remove(n);
            }
        }
    }

    fn extract_local_borrows(&self, expr: &Expr) -> Vec<String> {
        let mut out = Vec::new();
        self.collect_local_borrows(expr, &mut out);
        out.sort();
        out.dedup();
        out
    }

    fn collect_local_borrows(&self, expr: &Expr, out: &mut Vec<String>) {
        match expr {
            Expr::Unary { op, operand } if *op == "&" || *op == "&mut" => {
                if let Expr::Slice { .. } = operand.as_ref() {
                    self.collect_local_borrows(operand, out);
                    return;
                }
                if let Some(place) = borrow_place(operand) {
                    let root = root_var(&place);
                    if self.fn_locals.contains(root) {
                        out.push(root.to_string());
                    }
                }
            }
            Expr::Slice { base, .. } => {
                if let Some(place) = borrow_place(base) {
                    let root = root_var(&place);
                    // Slicing an owned local borrows `root`; slicing a reference/slice view
                    // reborrows its underlying origin(s) via `collect_local_borrows(base, out)`.
                    if self.local_arrays.contains(root)
                        || (self.fn_locals.contains(root) && !self.ref_holding_vars.contains(root))
                    {
                        out.push(root.to_string());
                    }
                }
                self.collect_local_borrows(base, out);
            }
            Expr::Ident(v) => {
                if let Some(list) = self.local_borrows.get(v) {
                    out.extend(list.iter().cloned());
                }
            }
            Expr::MethodCall { receiver, method, args } => {
                if matches!(method.as_str(), "as_str" | "as_slice" | "slice" | "as_cstr") {
                    if let Some(place) = borrow_place(receiver) {
                        let root = root_var(&place);
                        if self.fn_locals.contains(root) {
                            out.push(root.to_string());
                        }
                    }
                    self.collect_local_borrows(receiver, out);
                } else if method == "alloc" {
                    if let Some(place) = borrow_place(receiver) {
                        let root = root_var(&place);
                        if self.active_arenas.contains(root) {
                            out.push(root.to_string());
                        }
                    }
                } else if self
                    .fn_ret_types
                    .get(method)
                    .is_some_and(|rt| self.ty_contains_borrow(rt))
                {
                    if let Some(place) = borrow_place(receiver) {
                        let root = root_var(&place);
                        if self.fn_locals.contains(root) {
                            out.push(root.to_string());
                        }
                    }
                    self.collect_local_borrows(receiver, out);
                    for (_, a) in args {
                        self.collect_local_borrows(a, out);
                    }
                }
            }
            Expr::Call { callee, args, .. } => {
                let returns_borrow = self
                    .fn_ret_types
                    .get(callee)
                    .is_some_and(|rt| self.ty_contains_borrow(rt));
                if returns_borrow {
                    for (_, a) in args {
                        self.collect_local_borrows(a, out);
                    }
                }
            }
            Expr::Cast { expr: inner, .. } | Expr::Try(inner) | Expr::Await(inner) => {
                self.collect_local_borrows(inner, out);
            }
            Expr::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.collect_local_borrows(v, out);
                }
            }
            Expr::EnumLit { tuple_args, struct_fields, .. } => {
                for a in tuple_args {
                    self.collect_local_borrows(a, out);
                }
                for (_, v) in struct_fields {
                    self.collect_local_borrows(v, out);
                }
            }
            _ => {}
        }
    }

    fn is_escape_target(&self, target: &Expr) -> bool {
        match target {
            Expr::Ident(n) => self.static_names.contains(n),
            Expr::Field { base, .. } => {
                if let Some(place) = borrow_place(base) {
                    let root = root_var(&place);
                    self.static_names.contains(root) || self.param_names.contains(root)
                } else {
                    self.is_escape_target(base)
                }
            }
            Expr::Index { base, .. } => {
                if let Some(place) = borrow_place(base) {
                    let root = root_var(&place);
                    self.static_names.contains(root) || self.param_names.contains(root)
                } else {
                    self.is_escape_target(base)
                }
            }
            Expr::Unary { op: "*", operand } => {
                if let Some(place) = borrow_place(operand) {
                    let root = root_var(&place);
                    self.param_names.contains(root) || self.static_names.contains(root)
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn live_owned_snapshot(&self) -> HashSet<String> {
        self.owned_structs
            .iter()
            .filter(|name| {
                !self.moved.get(*name).copied().unwrap_or(false) && !self.maybe_moved.contains(*name)
            })
            .cloned()
            .collect()
    }

    fn check_loop_body(&mut self, body: &[Stmt]) {
        let outer_live = self.live_owned_snapshot();
        self.loop_outer_owned.push(outer_live.clone());
        self.check_block(body);
        self.loop_outer_owned.pop();
        if !block_diverges(body) {
            for v in outer_live {
                if self.moved.get(&v).copied().unwrap_or(false) || self.maybe_moved.contains(&v) {
                    self.errors.push(BorrowError {
                        code: "E0407",
                        severity: "error",
                        stage: "borrowck",
                        symbol: v.clone(),
                        message: format!(
                            "Value `{}` moved inside loop without reinitialization on every iteration",
                            v
                        ),
                    });
                }
            }
        }
    }

    fn expire_dead_loans(&mut self, remaining: &[Stmt]) {
        if self.loans.is_empty() {
            return;
        }
        let cur_depth = self.scope_depth;
        let in_loop = !self.loop_outer_owned.is_empty();
        self.loans.retain(|l| match &l.holder {
            None => true,
            Some(h) => {
                if in_loop && l.scope_depth < cur_depth {
                    true
                } else {
                    stmts_mention_ident(remaining, h)
                }
            }
        });
    }

    fn check_block(&mut self, stmts: &[Stmt]) {
        self.enter_scope();
        for (idx, s) in stmts.iter().enumerate() {
            // Non-lexical loan expiration: drop named borrows no longer referenced in remaining statements.
            self.expire_dead_loans(&stmts[idx..]);
            match s {
                Stmt::Let { name, ty, value, .. } => {
                    self.check_expr_borrows(value);
                    let is_struct_val = match (ty, value) {
                        (Some(t), _) => self.is_owned_struct_ty(t),
                        (None, Expr::StructLit { name: sn, .. }) => {
                            !matches!(sn.as_str(), "ArenaRef" | "ArenaBytes")
                                && !sn.starts_with("ArenaRef__")
                                && self.struct_names.contains(sn)
                        }
                        (None, Expr::Ident(src)) => self.owned_structs.contains(src),
                        (None, Expr::Call { callee, .. }) => self
                            .fn_ret_types
                            .get(callee)
                            .map(|rt| self.is_owned_struct_ty(rt))
                            .unwrap_or_else(|| {
                                callee.starts_with("String__")
                                    || callee.starts_with("Vec__")
                                    || callee.starts_with("HashMap__")
                                    || callee.starts_with("Box__")
                                    || callee.starts_with("Arena__")
                                    || callee.starts_with("ByteArena__")
                            }),
                        (None, Expr::MethodCall { method, .. }) => {
                            matches!(method.as_str(), "to_json" | "clone_handle")
                        }
                        _ => false,
                    };
                    let is_array_val = matches!(
                        ty,
                        Some(TypeExpr::Array { .. } | TypeExpr::Matrix { .. })
                    ) || matches!(value, Expr::ArrayLit(_) | Expr::ArrayRepeat { .. });
                    let is_ref_val = ty.as_ref().is_some_and(|t| self.ty_contains_borrow(t))
                        || matches!(value, Expr::Unary { op: "&" | "&mut", .. } | Expr::Slice { .. })
                        || match value {
                            Expr::Call { callee, .. } => self
                                .fn_ret_types
                                .get(callee)
                                .is_some_and(|rt| self.ty_contains_borrow(rt)),
                            Expr::MethodCall { method, .. } => {
                                matches!(method.as_str(), "as_str" | "as_slice" | "slice" | "as_cstr")
                                    || self
                                        .fn_ret_types
                                        .get(method)
                                        .is_some_and(|rt| self.ty_contains_borrow(rt))
                            }
                            Expr::Ident(src) => self.ref_holding_vars.contains(src),
                            _ => false,
                        };
                    let borrowed_from = self.extract_local_borrows(value);
                    self.maybe_move(value);
                    self.bind_owned(name);
                    self.fn_locals.insert(name.clone());
                    self.var_decl_depth.insert(name.clone(), self.scope_depth);
                    if is_ref_val {
                        self.ref_holding_vars.insert(name.clone());
                    } else {
                        self.ref_holding_vars.remove(name);
                    }
                    if is_array_val {
                        self.local_arrays.insert(name.clone());
                    } else {
                        self.local_arrays.remove(name);
                    }
                    if is_struct_val {
                        self.owned_structs.insert(name.clone());
                    } else {
                        self.owned_structs.remove(name);
                    }
                    if !borrowed_from.is_empty() {
                        self.local_borrows.insert(name.clone(), borrowed_from.clone());
                    } else {
                        self.local_borrows.remove(name);
                    }
                    let slice_spec = match value {
                        Expr::Slice { base, start, end } => {
                            let is_mut = matches!(ty, Some(TypeExpr::Slice { is_mut: true, .. }));
                            Some((base.as_ref(), start.as_deref(), end.as_deref(), is_mut))
                        }
                        Expr::Unary { op, operand } if *op == "&" || *op == "&mut" => {
                            if let Expr::Slice { base, start, end } = operand.as_ref() {
                                let is_mut = *op == "&mut"
                                    || matches!(ty, Some(TypeExpr::Slice { is_mut: true, .. }));
                                Some((base.as_ref(), start.as_deref(), end.as_deref(), is_mut))
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if let Some((base, start, end, is_mut)) = slice_spec {
                        if let Some(place) = borrow_place(base) {
                            let mode = if is_mut { RefMode::Exclusive } else { RefMode::Shared };
                            let range = const_slice_range(start, end);
                            let _ = self.borrow_with_holder(&place, range, mode, Some(name.clone()));
                        }
                    } else if let Expr::Unary { op, operand } = value {
                        if let Some(place) = borrow_place(operand) {
                            let mode = if *op == "&mut" {
                                Some(RefMode::Exclusive)
                            } else if *op == "&" {
                                Some(RefMode::Shared)
                            } else {
                                None
                            };
                            if let Some(m) = mode {
                                let _ = self.borrow_with_holder(
                                    &place,
                                    PlaceRange::Whole,
                                    m,
                                    Some(name.clone()),
                                );
                            }
                        }
                    } else if let Expr::MethodCall { receiver, method, .. } = value {
                        if matches!(method.as_str(), "as_str" | "as_slice" | "as_cstr" | "as_ptr" | "slice") {
                            if let Some(place) = borrow_place(receiver) {
                                let _ = self.borrow_with_holder(
                                    &place,
                                    PlaceRange::Whole,
                                    RefMode::Shared,
                                    Some(name.clone()),
                                );
                            }
                        }
                    } else if !borrowed_from.is_empty() {
                        for orig in &borrowed_from {
                            let _ = self.borrow_with_holder(
                                orig,
                                PlaceRange::Whole,
                                RefMode::Shared,
                                Some(name.clone()),
                            );
                        }
                    }
                }
                Stmt::Assign { target, value, .. } => {
                    self.check_expr_borrows(value);
                    let origins = self.extract_local_borrows(value);
                    if !origins.is_empty() {
                        if self.is_escape_target(target) {
                            let tlabel = borrow_place(target).unwrap_or_else(|| "<target>".into());
                            let loc = &origins[0];
                            self.errors.push(BorrowError {
                                code: "E0405",
                                severity: "error",
                                stage: "borrowck",
                                symbol: loc.clone(),
                                message: format!(
                                    "Cannot store borrow of local `{}` into `{}` which outlives the local scope",
                                    loc, tlabel
                                ),
                            });
                        } else if let Expr::Ident(tname) = target {
                            if let Some(&tdepth) = self.var_decl_depth.get(tname) {
                                for loc in &origins {
                                    if let Some(&odepth) = self.var_decl_depth.get(loc) {
                                        if odepth > tdepth {
                                            self.errors.push(BorrowError {
                                                code: "E0404",
                                                severity: "error",
                                                stage: "borrowck",
                                                symbol: loc.clone(),
                                                message: format!(
                                                    "Cannot assign borrow of `{}` (inner scope) into longer-lived binding `{}`",
                                                    loc, tname
                                                ),
                                            });
                                        }
                                    }
                                }
                            }
                            self.local_borrows.insert(tname.clone(), origins.clone());
                        }
                    } else if let Expr::Ident(n) = target {
                        self.local_borrows.remove(n);
                    }
                    self.maybe_move(value);
                    if let Some(place) = borrow_place(target) {
                        if self.loans.iter().any(|l| places_conflict(&l.place, &place)) {
                            let code = if place_has_dyn_idx(&place) { "E0406" } else { "E0402" };
                            self.errors.push(BorrowError {
                                code,
                                severity: "error",
                                stage: "borrowck",
                                symbol: place.clone(),
                                message: format!("Cannot mutate `{}` while actively borrowed", place),
                            });
                        }
                        if matches!(target, Expr::Ident(_)) {
                            self.moved.insert(place.clone(), false);
                            self.maybe_moved.remove(&place);
                        }
                    }
                }
                Stmt::Expr(e) => self.check_expr_borrows(e),
                Stmt::If { cond, then_body, else_body } => {
                    self.check_expr_borrows(cond);
                    let saved_moved = self.moved.clone();
                    let saved_maybe = self.maybe_moved.clone();

                    self.check_block(then_body);
                    let then_moved = self.moved.clone();
                    let then_maybe = self.maybe_moved.clone();
                    let then_div = block_diverges(then_body);

                    self.moved = saved_moved;
                    self.maybe_moved = saved_maybe;
                    self.check_block(else_body);
                    let else_moved = self.moved.clone();
                    let else_maybe = self.maybe_moved.clone();
                    let else_div = block_diverges(else_body);

                    self.merge_branches(&[(then_moved, then_maybe, then_div), (else_moved, else_maybe, else_div)]);
                }
                Stmt::While { cond, body } => {
                    self.check_expr_borrows(cond);
                    self.check_loop_body(body);
                }
                Stmt::Loop { body } => {
                    self.check_loop_body(body);
                }
                Stmt::Unsafe(body) => {
                    self.check_block(body);
                }
                Stmt::Arena { name, body, .. } => {
                    let had = self.active_arenas.contains(name);
                    let had_local = self.fn_locals.contains(name);
                    self.active_arenas.insert(name.clone());
                    self.fn_locals.insert(name.clone());
                    self.check_block(body);
                    if !had {
                        self.active_arenas.remove(name);
                    }
                    if !had_local {
                        self.fn_locals.remove(name);
                    }
                }
                Stmt::For { var, start, end, body } => {
                    self.check_expr_borrows(start);
                    self.check_expr_borrows(end);
                    self.bind_owned(var);
                    self.fn_locals.insert(var.clone());
                    self.check_loop_body(body);
                }
                Stmt::Match { expr, arms } => {
                    self.check_expr_borrows(expr);
                    let saved_moved = self.moved.clone();
                    let saved_maybe = self.maybe_moved.clone();
                    let mut branch_states = Vec::with_capacity(arms.len());
                    for a in arms {
                        self.moved = saved_moved.clone();
                        self.maybe_moved = saved_maybe.clone();
                        if let Pattern::Literal(ref p) = a.pat {
                            self.check_expr_borrows(p);
                        }
                        if let Some(ref g) = a.guard {
                            self.check_expr_borrows(g);
                        }
                        self.check_block(&a.body);
                        branch_states.push((
                            self.moved.clone(),
                            self.maybe_moved.clone(),
                            block_diverges(&a.body),
                        ));
                    }
                    if !branch_states.is_empty() {
                        self.merge_branches(&branch_states);
                    }
                }
                Stmt::Return(Some(e)) => {
                    self.check_expr_borrows(e);
                    for loc in self.extract_local_borrows(e) {
                        self.errors.push(BorrowError {
                            code: "E0404",
                            severity: "error",
                            stage: "borrowck",
                            symbol: loc.clone(),
                            message: format!(
                                "Cannot return borrow of local `{}` which does not outlive this function",
                                loc
                            ),
                        });
                    }
                }
                Stmt::Continue => {
                    if let Some(outer_live) = self.loop_outer_owned.last().cloned() {
                        for v in outer_live {
                            if self.moved.get(&v).copied().unwrap_or(false)
                                || self.maybe_moved.contains(&v)
                            {
                                self.errors.push(BorrowError {
                                    code: "E0407",
                                    severity: "error",
                                    stage: "borrowck",
                                    symbol: v.clone(),
                                    message: format!(
                                        "Value `{}` moved before `continue` in loop without reinitialization",
                                        v
                                    ),
                                });
                            }
                        }
                    }
                }
                Stmt::Return(None) | Stmt::Break => {}
            }
        }
        self.leave_scope();
    }

    fn merge_branches(&mut self, states: &[(HashMap<String, bool>, HashSet<String>, bool)]) {
        let live_branches: Vec<&(HashMap<String, bool>, HashSet<String>, bool)> =
            states.iter().filter(|(_, _, div)| !*div).collect();
        if live_branches.is_empty() {
            // All branches diverge; leave state from last branch.
            return;
        }
        let mut keys: HashSet<String> = self.owned_structs.clone();
        for (m, mm, _) in &live_branches {
            keys.extend(m.keys().cloned());
            keys.extend(mm.iter().cloned());
        }
        let mut out_moved = HashMap::new();
        let mut out_maybe = HashSet::new();
        for k in keys {
            let mut moved_all = true;
            let mut moved_any = false;
            for (m, mm, _) in &live_branches {
                let def_m = m.get(&k).copied().unwrap_or(false);
                let may_m = mm.contains(&k);
                if def_m || may_m {
                    moved_any = true;
                }
                if !def_m {
                    moved_all = false;
                }
            }
            if moved_all {
                out_moved.insert(k, true);
            } else if moved_any {
                out_moved.insert(k.clone(), false);
                out_maybe.insert(k);
            } else {
                out_moved.insert(k, false);
            }
        }
        self.moved = out_moved;
        self.maybe_moved = out_maybe;
    }

    fn check_expr_borrows(&mut self, expr: &Expr) {
        match expr {
            Expr::Ident(n) => self.check_not_moved(n),
            Expr::Call { args, .. } => {
                // E0408: Invariance check for calls passing `&mut <ref_slot>` alongside another borrow.
                for (i, (_, a_slot)) in args.iter().enumerate() {
                    if let Expr::Unary { op: "&mut", operand } = a_slot {
                        if let Some(place) = borrow_place(operand) {
                            let slot_root = root_var(&place);
                            if self.ref_holding_vars.contains(slot_root) {
                                let slot_depth = self.var_decl_depth.get(slot_root).copied().unwrap_or(0);
                                for (j, (_, other)) in args.iter().enumerate() {
                                    if i == j {
                                        continue;
                                    }
                                    for orig in self.extract_local_borrows(other) {
                                        let odepth = self.var_decl_depth.get(&orig).copied().unwrap_or(0);
                                        if odepth > slot_depth {
                                            self.errors.push(BorrowError {
                                                code: "E0408",
                                                severity: "error",
                                                stage: "borrowck",
                                                symbol: orig.clone(),
                                                message: format!(
                                                    "Cannot pass shorter-lived borrow of `{}` into call with mutable reference slot `{}` (invariance violation)",
                                                    orig, slot_root
                                                ),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                self.enter_scope();
                for (_, a) in args {
                    self.check_call_arg_borrow(a);
                }
                self.leave_scope();
            }
            Expr::MethodCall { receiver, method, args } => {
                self.check_expr_borrows(receiver);
                if is_mutating_method(method) {
                    if let Some(place) = borrow_place(receiver) {
                        if self.loans.iter().any(|l| places_conflict(&l.place, &place)) {
                            let code = if place_has_dyn_idx(&place) { "E0406" } else { "E0402" };
                            self.errors.push(BorrowError {
                                code,
                                severity: "error",
                                stage: "borrowck",
                                symbol: place.clone(),
                                message: format!("Cannot mutate `{}` while actively borrowed", place),
                            });
                        }
                    }
                }
                self.enter_scope();
                for (_, a) in args {
                    self.check_call_arg_borrow(a);
                }
                self.leave_scope();
            }
            Expr::Binary { lhs, rhs, .. } => {
                self.check_expr_borrows(lhs);
                self.check_expr_borrows(rhs);
            }
            Expr::Unary { op, operand } => {
                if *op == "&" || *op == "&mut" {
                    if let Some(place) = borrow_place(operand) {
                        self.check_not_moved(&place);
                    }
                }
                self.check_expr_borrows(operand);
            }
            Expr::Cast { expr, .. } | Expr::Try(expr) | Expr::Await(expr) => {
                self.check_expr_borrows(expr)
            }
            Expr::Field { base, .. } => self.check_expr_borrows(base),
            Expr::Index { base, index } => {
                self.check_expr_borrows(base);
                self.check_expr_borrows(index);
            }
            Expr::Slice { base, start, end } => {
                self.check_expr_borrows(base);
                if let Some(s) = start {
                    self.check_expr_borrows(s);
                }
                if let Some(e) = end {
                    self.check_expr_borrows(e);
                }
            }
            Expr::MultiIndex { base, row, col } => {
                self.check_expr_borrows(base);
                self.check_expr_borrows(row);
                self.check_expr_borrows(col);
            }
            Expr::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.check_expr_borrows(v);
                    self.maybe_move(v);
                }
            }
            Expr::EnumLit { tuple_args, struct_fields, .. } => {
                for a in tuple_args {
                    self.check_expr_borrows(a);
                    self.maybe_move(a);
                }
                for (_, v) in struct_fields {
                    self.check_expr_borrows(v);
                    self.maybe_move(v);
                }
            }
            Expr::Match { expr, arms } => {
                self.check_expr_borrows(expr);
                let saved_moved = self.moved.clone();
                let saved_maybe = self.maybe_moved.clone();
                let mut branch_states = Vec::with_capacity(arms.len());
                for a in arms {
                    self.moved = saved_moved.clone();
                    self.maybe_moved = saved_maybe.clone();
                    if let Pattern::Literal(ref p) = a.pat {
                        self.check_expr_borrows(p);
                    }
                    if let Some(ref g) = a.guard {
                        self.check_expr_borrows(g);
                    }
                    self.check_block(&a.body);
                    branch_states.push((
                        self.moved.clone(),
                        self.maybe_moved.clone(),
                        block_diverges(&a.body),
                    ));
                }
                if !branch_states.is_empty() {
                    self.merge_branches(&branch_states);
                }
            }
            Expr::Closure { body, .. } => {
                self.check_block(body);
            }
            Expr::ArrayLit(items) => {
                for it in items {
                    self.check_expr_borrows(it);
                }
            }
            Expr::ArrayRepeat { value, .. } => self.check_expr_borrows(value),
            _ => {}
        }
    }

    fn check_call_arg_borrow(&mut self, arg: &Expr) {
        if let Expr::Unary { op, operand } = arg {
            if let Some(place) = borrow_place(operand) {
                match *op {
                    "&mut" => {
                        let _ = self.borrow_with_holder(&place, PlaceRange::Whole, RefMode::Exclusive, None);
                        return;
                    }
                    "&" => {
                        let _ = self.borrow_with_holder(&place, PlaceRange::Whole, RefMode::Shared, None);
                        return;
                    }
                    _ => {}
                }
            }
        }
        self.check_expr_borrows(arg);
        self.maybe_move(arg);
    }

    pub fn finish(self) -> Vec<BorrowError> {
        self.errors
    }
}

fn is_mutating_method(method: &str) -> bool {
    matches!(
        method,
        "push"
            | "push_str"
            | "push_byte"
            | "push_i64"
            | "push_bool"
            | "reserve"
            | "clear"
            | "pop"
            | "set"
            | "set_checked"
            | "insert"
            | "remove"
            | "grow"
            | "drop"
            | "reset"
            | "alloc"
            | "try_alloc"
            | "alloc_bytes"
            | "write_u8"
            | "write_u8_checked"
    )
}

fn const_slice_range(start: Option<&Expr>, end: Option<&Expr>) -> PlaceRange {
    let s = match start {
        None => Some(0usize),
        Some(Expr::Int(n)) if *n >= 0 => Some(*n as usize),
        _ => None,
    };
    let e = match end {
        Some(Expr::Int(n)) if *n >= 0 => Some(*n as usize),
        _ => None,
    };
    match (s, e) {
        (Some(sv), Some(ev)) if ev >= sv => PlaceRange::Slice { start: sv, end: ev },
        _ => PlaceRange::Whole,
    }
}

fn borrow_place(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Ident(n) => Some(n.clone()),
        Expr::Field { base, field } => Some(format!("{}.{}", borrow_place(base)?, field)),
        Expr::Index { base, index } => match index.as_ref() {
            Expr::Int(i) => Some(format!("{}[{}]", borrow_place(base)?, i)),
            _ => Some(format!("{}[*]", borrow_place(base)?)),
        },
        _ => None,
    }
}

fn block_diverges(stmts: &[Stmt]) -> bool {
    match stmts.last() {
        Some(Stmt::Return(_) | Stmt::Break | Stmt::Continue) => true,
        Some(Stmt::If { then_body, else_body, .. }) => {
            !else_body.is_empty() && block_diverges(then_body) && block_diverges(else_body)
        }
        Some(Stmt::Unsafe(b) | Stmt::Arena { body: b, .. }) => block_diverges(b),
        Some(Stmt::Match { arms, .. }) => !arms.is_empty() && arms.iter().all(|a| block_diverges(&a.body)),
        _ => false,
    }
}

fn stmts_mention_ident(stmts: &[Stmt], name: &str) -> bool {
    stmts.iter().any(|s| stmt_mentions_ident(s, name))
}

fn stmt_mentions_ident(stmt: &Stmt, name: &str) -> bool {
    match stmt {
        Stmt::Let { value, .. } | Stmt::Expr(value) => expr_mentions_ident(value, name),
        Stmt::Assign { target, value, .. } => {
            expr_mentions_ident(target, name) || expr_mentions_ident(value, name)
        }
        Stmt::If { cond, then_body, else_body } => {
            expr_mentions_ident(cond, name)
                || stmts_mention_ident(then_body, name)
                || stmts_mention_ident(else_body, name)
        }
        Stmt::While { cond, body } => {
            expr_mentions_ident(cond, name) || stmts_mention_ident(body, name)
        }
        Stmt::Loop { body } | Stmt::Unsafe(body) | Stmt::Arena { body, .. } => {
            stmts_mention_ident(body, name)
        }
        Stmt::For { start, end, body, .. } => {
            expr_mentions_ident(start, name)
                || expr_mentions_ident(end, name)
                || stmts_mention_ident(body, name)
        }
        Stmt::Match { expr, arms } => {
            expr_mentions_ident(expr, name)
                || arms.iter().any(|a| {
                    a.guard.as_ref().is_some_and(|g| expr_mentions_ident(g, name))
                        || stmts_mention_ident(&a.body, name)
                })
        }
        Stmt::Return(Some(e)) => expr_mentions_ident(e, name),
        Stmt::Return(None) | Stmt::Break | Stmt::Continue => false,
    }
}

fn expr_mentions_ident(expr: &Expr, name: &str) -> bool {
    match expr {
        Expr::Ident(n) => n == name,
        Expr::Unary { operand, .. }
        | Expr::Cast { expr: operand, .. }
        | Expr::Try(operand)
        | Expr::Await(operand)
        | Expr::Field { base: operand, .. } => expr_mentions_ident(operand, name),
        Expr::Binary { lhs, rhs, .. } => {
            expr_mentions_ident(lhs, name) || expr_mentions_ident(rhs, name)
        }
        Expr::Index { base, index } => {
            expr_mentions_ident(base, name) || expr_mentions_ident(index, name)
        }
        Expr::Slice { base, start, end } => {
            expr_mentions_ident(base, name)
                || start.as_ref().is_some_and(|s| expr_mentions_ident(s, name))
                || end.as_ref().is_some_and(|e| expr_mentions_ident(e, name))
        }
        Expr::MultiIndex { base, row, col } => {
            expr_mentions_ident(base, name)
                || expr_mentions_ident(row, name)
                || expr_mentions_ident(col, name)
        }
        Expr::Call { callee, args, .. } => {
            callee == name || args.iter().any(|(_, a)| expr_mentions_ident(a, name))
        }
        Expr::MethodCall { receiver, args, .. } => {
            expr_mentions_ident(receiver, name)
                || args.iter().any(|(_, a)| expr_mentions_ident(a, name))
        }
        Expr::StructLit { fields, .. } => fields.iter().any(|(_, v)| expr_mentions_ident(v, name)),
        Expr::EnumLit { tuple_args, struct_fields, .. } => {
            tuple_args.iter().any(|a| expr_mentions_ident(a, name))
                || struct_fields.iter().any(|(_, v)| expr_mentions_ident(v, name))
        }
        Expr::Match { expr, arms } => {
            expr_mentions_ident(expr, name)
                || arms.iter().any(|a| {
                    a.guard.as_ref().is_some_and(|g| expr_mentions_ident(g, name))
                        || stmts_mention_ident(&a.body, name)
                })
        }
        Expr::Closure { body, .. } => stmts_mention_ident(body, name),
        Expr::ArrayLit(items) => items.iter().any(|it| expr_mentions_ident(it, name)),
        Expr::ArrayRepeat { value, .. } => expr_mentions_ident(value, name),
        _ => false,
    }
}
