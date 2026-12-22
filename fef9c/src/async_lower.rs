use std::collections::{HashMap, HashSet};
use crate::{Expr, FnDecl, ImplDecl, MatchArm, Pattern, Program, Stmt, StructDecl, StructFieldDecl, TypeExpr};

/// Lowers `async fn` declarations (that contain `.await` or are polled via `.poll()` / `block_on(...)`)
/// into zero-heap stackless state-machine structs implementing `poll(&mut self) -> Poll<T>`.
pub fn lower_async_program(program: &mut Program) {
    let mut polled_or_blocked: HashSet<String> = HashSet::new();
    for f in &program.functions {
        collect_async_consumers(&f.stmts, &mut polled_or_blocked);
    }
    for imp in &program.impls {
        for m in &imp.methods {
            collect_async_consumers(&m.stmts, &mut polled_or_blocked);
        }
    }

    // Determine which async functions should be lowered into state machines.
    let mut async_targets: HashMap<String, TypeExpr> = HashMap::new();
    for f in &program.functions {
        if f.is_async && (stmts_have_await(&f.stmts) || polled_or_blocked.contains(&f.name)) {
            async_targets.insert(f.name.clone(), f.ret_type.clone());
        }
    }

    if async_targets.is_empty() && !program_has_block_on(program) {
        return;
    }

    // Build lookup of known struct default fields for zero-initializing sub-future fields.
    let mut struct_fields_map: HashMap<String, Vec<StructFieldDecl>> = HashMap::new();
    for s in &program.structs {
        struct_fields_map.insert(s.name.clone(), s.fields.clone());
    }
    // Pre-register future struct names so nested `async fn` references resolve cleanly.
    let mut future_fields_order: Vec<(String, Vec<StructFieldDecl>)> = Vec::new();
    let mut new_structs: Vec<StructDecl> = Vec::new();
    let mut new_impls: Vec<ImplDecl> = Vec::new();

    // First pass: synthesize state-machine structs and poll impls, replace constructor bodies.
    let fn_snapshot = program.functions.clone();
    let mut lower_map: HashMap<String, (StructDecl, ImplDecl, FnDecl)> = HashMap::new();
    for f in &fn_snapshot {
        if !async_targets.contains_key(&f.name) {
            continue;
        }
        let (fstruct, fimpl, ctor) = lower_single_async_fn(f, &async_targets, &struct_fields_map);
        struct_fields_map.insert(fstruct.name.clone(), fstruct.fields.clone());
        future_fields_order.push((fstruct.name.clone(), fstruct.fields.clone()));
        lower_map.insert(f.name.clone(), (fstruct, fimpl, ctor));
    }

    // Rebuild constructors using finalized zero defaults for nested future structs.
    for (fname, (fstruct, fimpl, mut ctor)) in lower_map {
        // Refresh sub-future field initializers in constructor in case a sibling future was added after.
        if let Some(Stmt::Return(Some(Expr::StructLit { fields, .. }))) = ctor.stmts.last_mut() {
            for (fld_name, init_expr) in fields.iter_mut() {
                if let Some(fdecl) = fstruct.fields.iter().find(|sf| sf.name == *fld_name) {
                    if !ctor.params.iter().any(|(pn, _)| pn == fld_name) && fld_name != "state" {
                        *init_expr = default_expr_for_type(&fdecl.ty, &struct_fields_map, 0);
                    }
                }
            }
        }
        new_structs.push(fstruct);
        new_impls.push(fimpl);
        if let Some(slot) = program.functions.iter_mut().find(|pf| pf.name == fname) {
            *slot = ctor;
        }
    }

    program.structs.extend(new_structs);
    program.impls.extend(new_impls);

    // Lower `block_on(fut_expr)` calls in all remaining functions and impl methods.
    let mut block_on_counter = 0usize;
    for f in &mut program.functions {
        let can_yield = f.effects.iter().any(|e| e == "concurrent");
        f.stmts = rewrite_block_on_stmts(&f.stmts, &async_targets, can_yield, &mut block_on_counter);
    }
    for imp in &mut program.impls {
        for m in &mut imp.methods {
            let can_yield = m.effects.iter().any(|e| e == "concurrent");
            m.stmts = rewrite_block_on_stmts(&m.stmts, &async_targets, can_yield, &mut block_on_counter);
        }
    }
}

enum AwaitKind {
    Let { name: String, sub: Expr },
    Assign { target: Expr, sub: Expr },
    Expr { sub: Expr },
    Return { sub: Expr },
}

fn lower_single_async_fn(
    f: &FnDecl,
    async_targets: &HashMap<String, TypeExpr>,
    struct_fields_map: &HashMap<String, Vec<StructFieldDecl>>,
) -> (StructDecl, ImplDecl, FnDecl) {
    let fut_name = format!("__Future_{}", f.name);
    let mut fields: Vec<StructFieldDecl> = vec![StructFieldDecl {
        is_pub: true,
        name: "state".into(),
        ty: TypeExpr::I64,
    }];
    let mut hoisted: HashSet<String> = HashSet::new();
    let mut local_types: HashMap<String, TypeExpr> = HashMap::new();
    for (pn, pt) in &f.params {
        fields.push(StructFieldDecl { is_pub: true, name: pn.clone(), ty: pt.clone() });
        hoisted.insert(pn.clone());
        local_types.insert(pn.clone(), pt.clone());
    }

    // Split top-level body into chunks separated by `.await` statements.
    let mut chunks: Vec<Vec<Stmt>> = vec![Vec::new()];
    let mut awaits: Vec<AwaitKind> = Vec::new();
    for s in &f.stmts {
        match s {
            Stmt::Let { name, ty, value: Expr::Await(sub), .. } => {
                let inf_ty = ty.clone().unwrap_or_else(|| infer_await_result_type(sub, async_targets));
                if hoisted.insert(name.clone()) {
                    fields.push(StructFieldDecl { is_pub: true, name: name.clone(), ty: inf_ty.clone() });
                    local_types.insert(name.clone(), inf_ty);
                }
                awaits.push(AwaitKind::Let { name: name.clone(), sub: (*sub.clone()) });
                chunks.push(Vec::new());
            }
            Stmt::Assign { target, value: Expr::Await(sub), .. } => {
                awaits.push(AwaitKind::Assign { target: target.clone(), sub: (*sub.clone()) });
                chunks.push(Vec::new());
            }
            Stmt::Expr(Expr::Await(sub)) => {
                awaits.push(AwaitKind::Expr { sub: (*sub.clone()) });
                chunks.push(Vec::new());
            }
            Stmt::Return(Some(Expr::Await(sub))) => {
                awaits.push(AwaitKind::Return { sub: (*sub.clone()) });
                chunks.push(Vec::new());
            }
            Stmt::Let { name, ty, value, .. } => {
                let inf_ty = ty.clone().unwrap_or_else(|| infer_simple_expr_type(value, &local_types, async_targets));
                if hoisted.insert(name.clone()) {
                    fields.push(StructFieldDecl { is_pub: true, name: name.clone(), ty: inf_ty.clone() });
                    local_types.insert(name.clone(), inf_ty);
                }
                chunks.last_mut().unwrap().push(Stmt::Assign {
                    target: Expr::Ident(name.clone()),
                    op: "=",
                    value: value.clone(),
                });
            }
            other => {
                chunks.last_mut().unwrap().push(other.clone());
            }
        }
    }

    // Add sub-future fields for each await suspension point.
    let mut sub_names: Vec<String> = Vec::new();
    for (i, aw) in awaits.iter().enumerate() {
        let sub_expr = match aw {
            AwaitKind::Let { sub, .. }
            | AwaitKind::Assign { sub, .. }
            | AwaitKind::Expr { sub }
            | AwaitKind::Return { sub } => sub,
        };
        let sub_ty = infer_future_struct_type(sub_expr, async_targets, &local_types);
        let sname = format!("__sub_{}", i);
        fields.push(StructFieldDecl { is_pub: true, name: sname.clone(), ty: sub_ty });
        sub_names.push(sname);
    }

    let fstruct = StructDecl {
        is_pub: f.is_pub,
        is_packed: false,
        is_repr_c: false,
        is_json: false,
        name: fut_name.clone(),
        generics: Vec::new(),
        fields: fields.clone(),
    };

    // Build constructor function replacing `async fn f(...)` with lazy future builder.
    let mut ctor_fields: Vec<(String, Expr)> = Vec::new();
    for fld in &fields {
        let init = if fld.name == "state" {
            Expr::Int(0)
        } else if f.params.iter().any(|(pn, _)| pn == &fld.name) {
            Expr::Ident(fld.name.clone())
        } else {
            default_expr_for_type(&fld.ty, struct_fields_map, 0)
        };
        ctor_fields.push((fld.name.clone(), init));
    }
    let ctor = FnDecl {
        is_pub: f.is_pub,
        is_pure: false,
        is_async: false,
        is_no_mangle: false,
        is_export_c: false,
        is_test: false,
        name: f.name.clone(),
        generics: Vec::new(),
        params: f.params.clone(),
        ret_type: TypeExpr::Named(fut_name.clone()),
        effects: f.effects.clone(),
        pre_conds: Vec::new(),
        post_conds: Vec::new(),
        stmts: vec![Stmt::Return(Some(Expr::StructLit {
            name: fut_name.clone(),
            type_args: Vec::new(),
            fields: ctor_fields,
        }))],
    };

    // Build state-dispatch loop inside `impl __Future_<f> { pub fn poll(&mut self) -> Poll<R> }`.
    let poll_inner = if f.ret_type == TypeExpr::Void {
        TypeExpr::I64
    } else {
        f.ret_type.clone()
    };
    let mut loop_body: Vec<Stmt> = Vec::new();
    let total_awaits = awaits.len();
    for k in 0..=total_awaits {
        let state_val = (k * 2) as i64;
        let mut arm_body = rewrite_self_stmts(&chunks[k], &hoisted, k == total_awaits, &poll_inner);
        if k < total_awaits {
            let sub_expr = match &awaits[k] {
                AwaitKind::Let { sub, .. }
                | AwaitKind::Assign { sub, .. }
                | AwaitKind::Expr { sub }
                | AwaitKind::Return { sub } => sub,
            };
            let rw_sub = rewrite_self_expr(sub_expr, &hoisted);
            arm_body.push(Stmt::Assign {
                target: Expr::Field { base: Box::new(Expr::Ident("self".into())), field: sub_names[k].clone() },
                op: "=",
                value: rw_sub,
            });
            arm_body.push(Stmt::Assign {
                target: Expr::Field { base: Box::new(Expr::Ident("self".into())), field: "state".into() },
                op: "=",
                value: Expr::Int(state_val + 1),
            });
            loop_body.push(Stmt::If {
                cond: Expr::Binary {
                    op: "==",
                    lhs: Box::new(Expr::Field { base: Box::new(Expr::Ident("self".into())), field: "state".into() }),
                    rhs: Box::new(Expr::Int(state_val)),
                },
                then_body: arm_body,
                else_body: Vec::new(),
            });

            // Poll state `state_val + 1`
            let mut ready_body: Vec<Stmt> = Vec::new();
            match &awaits[k] {
                AwaitKind::Let { name, .. } => {
                    ready_body.push(Stmt::Assign {
                        target: Expr::Field { base: Box::new(Expr::Ident("self".into())), field: name.clone() },
                        op: "=",
                        value: Expr::Ident("__aw_val".into()),
                    });
                    ready_body.push(Stmt::Assign {
                        target: Expr::Field { base: Box::new(Expr::Ident("self".into())), field: "state".into() },
                        op: "=",
                        value: Expr::Int(state_val + 2),
                    });
                }
                AwaitKind::Assign { target, .. } => {
                    ready_body.push(Stmt::Assign {
                        target: rewrite_self_expr(target, &hoisted),
                        op: "=",
                        value: Expr::Ident("__aw_val".into()),
                    });
                    ready_body.push(Stmt::Assign {
                        target: Expr::Field { base: Box::new(Expr::Ident("self".into())), field: "state".into() },
                        op: "=",
                        value: Expr::Int(state_val + 2),
                    });
                }
                AwaitKind::Expr { .. } => {
                    ready_body.push(Stmt::Assign {
                        target: Expr::Field { base: Box::new(Expr::Ident("self".into())), field: "state".into() },
                        op: "=",
                        value: Expr::Int(state_val + 2),
                    });
                }
                AwaitKind::Return { .. } => {
                    ready_body.push(Stmt::Assign {
                        target: Expr::Field { base: Box::new(Expr::Ident("self".into())), field: "state".into() },
                        op: "=",
                        value: Expr::Int(-1),
                    });
                    ready_body.push(Stmt::Return(Some(Expr::EnumLit {
                        enum_name: Some("Poll".into()),
                        variant: "Ready".into(),
                        type_args: vec![poll_inner.clone()],
                        tuple_args: vec![Expr::Ident("__aw_val".into())],
                        struct_fields: Vec::new(),
                    })));
                }
            }
            let poll_call = Expr::MethodCall {
                receiver: Box::new(Expr::Field { base: Box::new(Expr::Ident("self".into())), field: sub_names[k].clone() }),
                method: "poll".into(),
                args: Vec::new(),
            };
            loop_body.push(Stmt::If {
                cond: Expr::Binary {
                    op: "==",
                    lhs: Box::new(Expr::Field { base: Box::new(Expr::Ident("self".into())), field: "state".into() }),
                    rhs: Box::new(Expr::Int(state_val + 1)),
                },
                then_body: vec![Stmt::Match {
                    expr: poll_call,
                    arms: vec![
                        MatchArm {
                            pat: Pattern::Variant {
                                enum_name: Some("Poll".into()),
                                variant: "Ready".into(),
                                bindings: vec!["__aw_val".into()],
                                field_bindings: Vec::new(),
                            },
                            guard: None,
                            body: ready_body,
                        },
                        MatchArm {
                            pat: Pattern::Variant {
                                enum_name: Some("Poll".into()),
                                variant: "Pending".into(),
                                bindings: Vec::new(),
                                field_bindings: Vec::new(),
                            },
                            guard: None,
                            body: vec![Stmt::Return(Some(Expr::EnumLit {
                                enum_name: Some("Poll".into()),
                                variant: "Pending".into(),
                                type_args: vec![poll_inner.clone()],
                                tuple_args: Vec::new(),
                                struct_fields: Vec::new(),
                            }))],
                        },
                    ],
                }],
                else_body: Vec::new(),
            });
        } else {
            // Final state: wrap return values as `Poll::Ready(...)` and handle implicit void return.
            if !matches!(arm_body.last(), Some(Stmt::Return(_))) {
                arm_body.push(Stmt::Assign {
                    target: Expr::Field { base: Box::new(Expr::Ident("self".into())), field: "state".into() },
                    op: "=",
                    value: Expr::Int(-1),
                });
                let rv = if f.ret_type == TypeExpr::Void {
                    Expr::Int(0)
                } else {
                    default_expr_for_type(&f.ret_type, struct_fields_map, 0)
                };
                arm_body.push(Stmt::Return(Some(Expr::EnumLit {
                    enum_name: Some("Poll".into()),
                    variant: "Ready".into(),
                    type_args: vec![poll_inner.clone()],
                    tuple_args: vec![rv],
                    struct_fields: Vec::new(),
                })));
            }
            loop_body.push(Stmt::If {
                cond: Expr::Binary {
                    op: "==",
                    lhs: Box::new(Expr::Field { base: Box::new(Expr::Ident("self".into())), field: "state".into() }),
                    rhs: Box::new(Expr::Int(state_val)),
                },
                then_body: arm_body,
                else_body: Vec::new(),
            });
        }
    }
    loop_body.push(Stmt::Return(Some(Expr::EnumLit {
        enum_name: Some("Poll".into()),
        variant: "Pending".into(),
        type_args: vec![poll_inner.clone()],
        tuple_args: Vec::new(),
        struct_fields: Vec::new(),
    })));

    let poll_ret = if f.ret_type == TypeExpr::Void {
        TypeExpr::Generic { name: "Poll".into(), args: vec![TypeExpr::I64] }
    } else {
        TypeExpr::Generic { name: "Poll".into(), args: vec![f.ret_type.clone()] }
    };

    let poll_fn = FnDecl {
        is_pub: true,
        is_pure: false,
        is_async: false,
        is_no_mangle: false,
        is_export_c: false,
        is_test: false,
        name: format!("{}__poll", fut_name),
        generics: Vec::new(),
        params: vec![("self".into(), TypeExpr::Ptr(Box::new(TypeExpr::Named(fut_name.clone()))))],
        ret_type: poll_ret,
        effects: f.effects.clone(),
        pre_conds: Vec::new(),
        post_conds: Vec::new(),
        stmts: vec![Stmt::Loop { body: loop_body }],
    };

    let fimpl = ImplDecl {
        generics: Vec::new(),
        trait_name: None,
        target: fut_name,
        target_args: Vec::new(),
        methods: vec![poll_fn],
    };
    (fstruct, fimpl, ctor)
}

fn rewrite_block_on_stmts(
    stmts: &[Stmt],
    async_targets: &HashMap<String, TypeExpr>,
    can_yield: bool,
    counter: &mut usize,
) -> Vec<Stmt> {
    let mut out = Vec::new();
    for s in stmts {
        match s {
            Stmt::Let { name, is_mut: _, ty, value: Expr::Call { callee, args, .. } }
                if callee == "block_on" && args.len() == 1 =>
            {
                let id = *counter;
                *counter += 1;
                let fut_var = format!("__bfut_{}", id);
                let fut_expr = args[0].1.clone();
                let res_ty = ty.clone().unwrap_or_else(|| infer_await_result_type(&fut_expr, async_targets));
                out.push(Stmt::Let { name: fut_var.clone(), is_mut: true, ty: None, value: fut_expr });
                out.push(Stmt::Let {
                    name: name.clone(),
                    is_mut: true,
                    ty: Some(res_ty.clone()),
                    value: default_expr_for_type(&res_ty, &HashMap::new(), 0),
                });
                let pending_body = if can_yield {
                    vec![Stmt::Expr(Expr::Call { callee: "thread_yield".into(), type_args: Vec::new(), args: Vec::new() })]
                } else {
                    Vec::new()
                };
                out.push(Stmt::Loop {
                    body: vec![Stmt::Match {
                        expr: Expr::MethodCall {
                            receiver: Box::new(Expr::Ident(fut_var)),
                            method: "poll".into(),
                            args: Vec::new(),
                        },
                        arms: vec![
                            MatchArm {
                                pat: Pattern::Variant {
                                    enum_name: Some("Poll".into()),
                                    variant: "Ready".into(),
                                    bindings: vec!["__bval".into()],
                                    field_bindings: Vec::new(),
                                },
                                guard: None,
                                body: vec![
                                    Stmt::Assign { target: Expr::Ident(name.clone()), op: "=", value: Expr::Ident("__bval".into()) },
                                    Stmt::Break,
                                ],
                            },
                            MatchArm {
                                pat: Pattern::Variant {
                                    enum_name: Some("Poll".into()),
                                    variant: "Pending".into(),
                                    bindings: Vec::new(),
                                    field_bindings: Vec::new(),
                                },
                                guard: None,
                                body: pending_body,
                            },
                        ],
                    }],
                });
            }
            Stmt::Return(Some(Expr::Call { callee, args, .. })) if callee == "block_on" && args.len() == 1 => {
                let id = *counter;
                *counter += 1;
                let fut_var = format!("__bfut_{}", id);
                let fut_expr = args[0].1.clone();
                let pending_body = if can_yield {
                    vec![Stmt::Expr(Expr::Call { callee: "thread_yield".into(), type_args: Vec::new(), args: Vec::new() })]
                } else {
                    Vec::new()
                };
                out.push(Stmt::Let { name: fut_var.clone(), is_mut: true, ty: None, value: fut_expr });
                out.push(Stmt::Loop {
                    body: vec![Stmt::Match {
                        expr: Expr::MethodCall {
                            receiver: Box::new(Expr::Ident(fut_var)),
                            method: "poll".into(),
                            args: Vec::new(),
                        },
                        arms: vec![
                            MatchArm {
                                pat: Pattern::Variant {
                                    enum_name: Some("Poll".into()),
                                    variant: "Ready".into(),
                                    bindings: vec!["__bval".into()],
                                    field_bindings: Vec::new(),
                                },
                                guard: None,
                                body: vec![Stmt::Return(Some(Expr::Ident("__bval".into())))],
                            },
                            MatchArm {
                                pat: Pattern::Variant {
                                    enum_name: Some("Poll".into()),
                                    variant: "Pending".into(),
                                    bindings: Vec::new(),
                                    field_bindings: Vec::new(),
                                },
                                guard: None,
                                body: pending_body,
                            },
                        ],
                    }],
                });
            }
            Stmt::Expr(Expr::Call { callee, args, .. }) if callee == "block_on" && args.len() == 1 => {
                let id = *counter;
                *counter += 1;
                let fut_var = format!("__bfut_{}", id);
                let fut_expr = args[0].1.clone();
                let pending_body = if can_yield {
                    vec![Stmt::Expr(Expr::Call { callee: "thread_yield".into(), type_args: Vec::new(), args: Vec::new() })]
                } else {
                    Vec::new()
                };
                out.push(Stmt::Let { name: fut_var.clone(), is_mut: true, ty: None, value: fut_expr });
                out.push(Stmt::Loop {
                    body: vec![Stmt::Match {
                        expr: Expr::MethodCall {
                            receiver: Box::new(Expr::Ident(fut_var)),
                            method: "poll".into(),
                            args: Vec::new(),
                        },
                        arms: vec![
                            MatchArm {
                                pat: Pattern::Variant {
                                    enum_name: Some("Poll".into()),
                                    variant: "Ready".into(),
                                    bindings: vec!["_".into()],
                                    field_bindings: Vec::new(),
                                },
                                guard: None,
                                body: vec![Stmt::Break],
                            },
                            MatchArm {
                                pat: Pattern::Variant {
                                    enum_name: Some("Poll".into()),
                                    variant: "Pending".into(),
                                    bindings: Vec::new(),
                                    field_bindings: Vec::new(),
                                },
                                guard: None,
                                body: pending_body,
                            },
                        ],
                    }],
                });
            }
            Stmt::If { cond, then_body, else_body } => {
                out.push(Stmt::If {
                    cond: cond.clone(),
                    then_body: rewrite_block_on_stmts(then_body, async_targets, can_yield, counter),
                    else_body: rewrite_block_on_stmts(else_body, async_targets, can_yield, counter),
                });
            }
            Stmt::While { cond, body } => {
                out.push(Stmt::While {
                    cond: cond.clone(),
                    body: rewrite_block_on_stmts(body, async_targets, can_yield, counter),
                });
            }
            Stmt::Loop { body } => {
                out.push(Stmt::Loop { body: rewrite_block_on_stmts(body, async_targets, can_yield, counter) });
            }
            Stmt::For { var, start, end, body } => {
                out.push(Stmt::For {
                    var: var.clone(),
                    start: start.clone(),
                    end: end.clone(),
                    body: rewrite_block_on_stmts(body, async_targets, can_yield, counter),
                });
            }
            Stmt::Unsafe(body) => {
                out.push(Stmt::Unsafe(rewrite_block_on_stmts(body, async_targets, can_yield, counter)));
            }
            other => out.push(other.clone()),
        }
    }
    out
}

fn rewrite_self_stmts(stmts: &[Stmt], hoisted: &HashSet<String>, wrap_return: bool, poll_inner: &TypeExpr) -> Vec<Stmt> {
    let mut out = Vec::new();
    for s in stmts {
        match s {
            Stmt::Return(Some(e)) if wrap_return => {
                let re = rewrite_self_expr(e, hoisted);
                out.push(Stmt::Assign {
                    target: Expr::Field { base: Box::new(Expr::Ident("self".into())), field: "state".into() },
                    op: "=",
                    value: Expr::Int(-1),
                });
                out.push(Stmt::Return(Some(Expr::EnumLit {
                    enum_name: Some("Poll".into()),
                    variant: "Ready".into(),
                    type_args: vec![poll_inner.clone()],
                    tuple_args: vec![re],
                    struct_fields: Vec::new(),
                })));
            }
            Stmt::Return(None) if wrap_return => {
                out.push(Stmt::Assign {
                    target: Expr::Field { base: Box::new(Expr::Ident("self".into())), field: "state".into() },
                    op: "=",
                    value: Expr::Int(-1),
                });
                out.push(Stmt::Return(Some(Expr::EnumLit {
                    enum_name: Some("Poll".into()),
                    variant: "Ready".into(),
                    type_args: vec![poll_inner.clone()],
                    tuple_args: vec![Expr::Int(0)],
                    struct_fields: Vec::new(),
                })));
            }
            Stmt::Assign { target, op, value } => out.push(Stmt::Assign {
                target: rewrite_self_expr(target, hoisted),
                op,
                value: rewrite_self_expr(value, hoisted),
            }),
            Stmt::Let { name, is_mut, ty, value } => {
                let mut inner_h = hoisted.clone();
                inner_h.remove(name);
                out.push(Stmt::Let {
                    name: name.clone(),
                    is_mut: *is_mut,
                    ty: ty.clone(),
                    value: rewrite_self_expr(value, hoisted),
                });
            }
            Stmt::Expr(e) => out.push(Stmt::Expr(rewrite_self_expr(e, hoisted))),
            Stmt::If { cond, then_body, else_body } => out.push(Stmt::If {
                cond: rewrite_self_expr(cond, hoisted),
                then_body: rewrite_self_stmts(then_body, hoisted, wrap_return, poll_inner),
                else_body: rewrite_self_stmts(else_body, hoisted, wrap_return, poll_inner),
            }),
            Stmt::While { cond, body } => out.push(Stmt::While {
                cond: rewrite_self_expr(cond, hoisted),
                body: rewrite_self_stmts(body, hoisted, wrap_return, poll_inner),
            }),
            Stmt::Loop { body } => out.push(Stmt::Loop { body: rewrite_self_stmts(body, hoisted, wrap_return, poll_inner) }),
            Stmt::For { var, start, end, body } => {
                let mut inner_h = hoisted.clone();
                inner_h.remove(var);
                out.push(Stmt::For {
                    var: var.clone(),
                    start: rewrite_self_expr(start, hoisted),
                    end: rewrite_self_expr(end, hoisted),
                    body: rewrite_self_stmts(body, &inner_h, wrap_return, poll_inner),
                });
            }
            Stmt::Unsafe(b) => out.push(Stmt::Unsafe(rewrite_self_stmts(b, hoisted, wrap_return, poll_inner))),
            other => out.push(other.clone()),
        }
    }
    out
}

fn rewrite_self_expr(expr: &Expr, hoisted: &HashSet<String>) -> Expr {
    match expr {
        Expr::Ident(n) if hoisted.contains(n) => Expr::Field {
            base: Box::new(Expr::Ident("self".into())),
            field: n.clone(),
        },
        Expr::Binary { op, lhs, rhs } => Expr::Binary {
            op,
            lhs: Box::new(rewrite_self_expr(lhs, hoisted)),
            rhs: Box::new(rewrite_self_expr(rhs, hoisted)),
        },
        Expr::Unary { op, operand } => Expr::Unary {
            op,
            operand: Box::new(rewrite_self_expr(operand, hoisted)),
        },
        Expr::Cast { expr: inner, ty } => Expr::Cast {
            expr: Box::new(rewrite_self_expr(inner, hoisted)),
            ty: ty.clone(),
        },
        Expr::Field { base, field } => Expr::Field {
            base: Box::new(rewrite_self_expr(base, hoisted)),
            field: field.clone(),
        },
        Expr::Index { base, index } => Expr::Index {
            base: Box::new(rewrite_self_expr(base, hoisted)),
            index: Box::new(rewrite_self_expr(index, hoisted)),
        },
        Expr::Call { callee, type_args, args } => Expr::Call {
            callee: callee.clone(),
            type_args: type_args.clone(),
            args: args.iter().map(|(l, a)| (l.clone(), rewrite_self_expr(a, hoisted))).collect(),
        },
        Expr::MethodCall { receiver, method, args } => Expr::MethodCall {
            receiver: Box::new(rewrite_self_expr(receiver, hoisted)),
            method: method.clone(),
            args: args.iter().map(|(l, a)| (l.clone(), rewrite_self_expr(a, hoisted))).collect(),
        },
        Expr::StructLit { name, type_args, fields } => Expr::StructLit {
            name: name.clone(),
            type_args: type_args.clone(),
            fields: fields.iter().map(|(k, v)| (k.clone(), rewrite_self_expr(v, hoisted))).collect(),
        },
        _ => expr.clone(),
    }
}

fn infer_future_struct_type(
    sub: &Expr,
    async_targets: &HashMap<String, TypeExpr>,
    _locals: &HashMap<String, TypeExpr>,
) -> TypeExpr {
    if let Expr::Call { callee, .. } = sub {
        if async_targets.contains_key(callee) {
            return TypeExpr::Named(format!("__Future_{}", callee));
        }
        if callee == "YieldOnce__new" || callee == "YieldOnce" {
            return TypeExpr::Named("YieldOnce".into());
        }
    }
    if let Expr::StructLit { name, .. } = sub {
        return TypeExpr::Named(name.clone());
    }
    TypeExpr::Named("YieldOnce".into())
}

fn infer_await_result_type(sub: &Expr, async_targets: &HashMap<String, TypeExpr>) -> TypeExpr {
    if let Expr::Call { callee, .. } = sub {
        if let Some(rt) = async_targets.get(callee) {
            return if *rt == TypeExpr::Void { TypeExpr::I64 } else { rt.clone() };
        }
    }
    TypeExpr::I64
}

fn infer_simple_expr_type(
    expr: &Expr,
    locals: &HashMap<String, TypeExpr>,
    async_targets: &HashMap<String, TypeExpr>,
) -> TypeExpr {
    match expr {
        Expr::Bool(_) => TypeExpr::Bool,
        Expr::Float(_) => TypeExpr::F64,
        Expr::Float32(_) => TypeExpr::F32,
        Expr::Ident(n) => locals.get(n).cloned().unwrap_or(TypeExpr::I64),
        Expr::Call { callee, .. } => {
            if let Some(rt) = async_targets.get(callee) {
                return rt.clone();
            }
            TypeExpr::I64
        }
        Expr::StructLit { name, .. } => TypeExpr::Named(name.clone()),
        Expr::Binary { lhs, rhs, op } => {
            if matches!(*op, "==" | "!=" | "<" | "<=" | ">" | ">=" | "&&" | "||") {
                TypeExpr::Bool
            } else {
                let lt = infer_simple_expr_type(lhs, locals, async_targets);
                if lt != TypeExpr::I64 { lt } else { infer_simple_expr_type(rhs, locals, async_targets) }
            }
        }
        _ => TypeExpr::I64,
    }
}

fn default_expr_for_type(
    ty: &TypeExpr,
    struct_fields_map: &HashMap<String, Vec<StructFieldDecl>>,
    depth: usize,
) -> Expr {
    if depth > 6 {
        return Expr::Int(0);
    }
    match ty {
        TypeExpr::Bool => Expr::Bool(false),
        TypeExpr::F32 => Expr::Float32(0.0),
        TypeExpr::F64 => Expr::Float(0.0),
        TypeExpr::Ptr(_) => Expr::Call {
            callee: "u64_to_ptr".into(),
            type_args: Vec::new(),
            args: vec![(None, Expr::Int(0))],
        },
        TypeExpr::Named(n) => {
            if let Some(flds) = struct_fields_map.get(n) {
                let init_fields = flds
                    .iter()
                    .map(|sf| (sf.name.clone(), default_expr_for_type(&sf.ty, struct_fields_map, depth + 1)))
                    .collect();
                Expr::StructLit { name: n.clone(), type_args: Vec::new(), fields: init_fields }
            } else if n == "YieldOnce" {
                Expr::StructLit {
                    name: "YieldOnce".into(),
                    type_args: Vec::new(),
                    fields: vec![("done".into(), Expr::Bool(false))],
                }
            } else {
                Expr::Int(0)
            }
        }
        _ => Expr::Int(0),
    }
}

fn stmts_have_await(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Let { value, .. } | Stmt::Assign { value, .. } | Stmt::Expr(value) | Stmt::Return(Some(value)) => {
            expr_has_await(value)
        }
        Stmt::If { cond, then_body, else_body } => {
            expr_has_await(cond) || stmts_have_await(then_body) || stmts_have_await(else_body)
        }
        Stmt::While { cond, body } => expr_has_await(cond) || stmts_have_await(body),
        Stmt::Loop { body } | Stmt::Unsafe(body) | Stmt::Arena { body, .. } => stmts_have_await(body),
        Stmt::For { start, end, body, .. } => {
            expr_has_await(start) || expr_has_await(end) || stmts_have_await(body)
        }
        Stmt::Match { expr, arms } => expr_has_await(expr) || arms.iter().any(|a| stmts_have_await(&a.body)),
        _ => false,
    })
}

fn expr_has_await(e: &Expr) -> bool {
    match e {
        Expr::Await(_) => true,
        Expr::Binary { lhs, rhs, .. } => expr_has_await(lhs) || expr_has_await(rhs),
        Expr::Unary { operand, .. } | Expr::Cast { expr: operand, .. } | Expr::Try(operand) => expr_has_await(operand),
        Expr::Call { args, .. } => args.iter().any(|(_, a)| expr_has_await(a)),
        Expr::MethodCall { receiver, args, .. } => {
            expr_has_await(receiver) || args.iter().any(|(_, a)| expr_has_await(a))
        }
        _ => false,
    }
}

fn collect_async_consumers(stmts: &[Stmt], out: &mut HashSet<String>) {
    for s in stmts {
        match s {
            Stmt::Let { value, .. } | Stmt::Assign { value, .. } | Stmt::Expr(value) | Stmt::Return(Some(value)) => {
                collect_expr_consumers(value, out);
            }
            Stmt::If { cond, then_body, else_body } => {
                collect_expr_consumers(cond, out);
                collect_async_consumers(then_body, out);
                collect_async_consumers(else_body, out);
            }
            Stmt::While { cond, body } => {
                collect_expr_consumers(cond, out);
                collect_async_consumers(body, out);
            }
            Stmt::Loop { body } | Stmt::Unsafe(body) | Stmt::Arena { body, .. } => collect_async_consumers(body, out),
            Stmt::For { start, end, body, .. } => {
                collect_expr_consumers(start, out);
                collect_expr_consumers(end, out);
                collect_async_consumers(body, out);
            }
            Stmt::Match { expr, arms } => {
                collect_expr_consumers(expr, out);
                for a in arms { collect_async_consumers(&a.body, out); }
            }
            _ => {}
        }
    }
}

fn collect_expr_consumers(e: &Expr, out: &mut HashSet<String>) {
    match e {
        Expr::Call { callee, args, .. } if callee == "block_on" => {
            for (_, a) in args {
                if let Expr::Call { callee: inner, .. } = a {
                    out.insert(inner.clone());
                }
                collect_expr_consumers(a, out);
            }
        }
        Expr::MethodCall { receiver, method, args } if method == "poll" => {
            if let Expr::Call { callee, .. } = receiver.as_ref() {
                out.insert(callee.clone());
            }
            for (_, a) in args { collect_expr_consumers(a, out); }
        }
        Expr::Binary { lhs, rhs, .. } => {
            collect_expr_consumers(lhs, out);
            collect_expr_consumers(rhs, out);
        }
        Expr::Unary { operand, .. } | Expr::Cast { expr: operand, .. } | Expr::Try(operand) | Expr::Await(operand) => {
            collect_expr_consumers(operand, out);
        }
        Expr::Call { args, .. } => {
            for (_, a) in args { collect_expr_consumers(a, out); }
        }
        Expr::MethodCall { receiver, args, .. } => {
            collect_expr_consumers(receiver, out);
            for (_, a) in args { collect_expr_consumers(a, out); }
        }
        Expr::Match { expr, arms } => {
            collect_expr_consumers(expr, out);
            for a in arms { collect_async_consumers(&a.body, out); }
        }
        _ => {}
    }
}

fn program_has_block_on(program: &Program) -> bool {
    fn stmts_bo(stmts: &[Stmt]) -> bool {
        stmts.iter().any(|s| match s {
            Stmt::Let { value, .. } | Stmt::Assign { value, .. } | Stmt::Expr(value) | Stmt::Return(Some(value)) => expr_bo(value),
            Stmt::If { cond, then_body, else_body } => expr_bo(cond) || stmts_bo(then_body) || stmts_bo(else_body),
            Stmt::While { cond, body } => expr_bo(cond) || stmts_bo(body),
            Stmt::Loop { body } | Stmt::Unsafe(body) | Stmt::Arena { body, .. } => stmts_bo(body),
            Stmt::For { start, end, body, .. } => expr_bo(start) || expr_bo(end) || stmts_bo(body),
            Stmt::Match { expr, arms } => expr_bo(expr) || arms.iter().any(|a| stmts_bo(&a.body)),
            _ => false,
        })
    }
    fn expr_bo(e: &Expr) -> bool {
        match e {
            Expr::Call { callee, args, .. } => callee == "block_on" || args.iter().any(|(_, a)| expr_bo(a)),
            Expr::MethodCall { receiver, args, .. } => expr_bo(receiver) || args.iter().any(|(_, a)| expr_bo(a)),
            Expr::Binary { lhs, rhs, .. } => expr_bo(lhs) || expr_bo(rhs),
            Expr::Unary { operand, .. } | Expr::Cast { expr: operand, .. } | Expr::Try(operand) | Expr::Await(operand) => expr_bo(operand),
            _ => false,
        }
    }
    program.all_functions().iter().any(|f| stmts_bo(&f.stmts))
}
