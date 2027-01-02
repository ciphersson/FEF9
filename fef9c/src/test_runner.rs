use std::fs;
use std::path::Path;
use std::process::Command;
use serde::Serialize;
use crate::borrowck::BorrowChecker;
use crate::codegen::{CompileMode, LlvmEmitter};
use crate::driver::{BuildConfig, build_native};
use crate::effects::{EffectChecker, load_fef9_toml_ceiling};
use crate::fast_eval::{EvalValue, FastAstInterpreter, FastEvalFailure};
use crate::ffi_audit::audit_program;
use crate::frontend::parse_file;
use crate::monomorph::monomorphize_program;
use crate::typeck::TypeChecker;
use crate::ub_verifier::{BorrowKind, Provenance, UbDiagnostic, UbVerifier, UbVerifierV2};
use crate::{Expr, FnDecl, Stmt, TypeExpr};

#[derive(Debug, Clone, Serialize)]
pub struct TestCaseResult {
    pub name: String,
    pub passed: bool,
    pub duration_us: u128,
    pub ub_diagnostics: Vec<UbDiagnostic>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TestReport {
    pub schema_version: &'static str,
    pub tool: &'static str,
    pub execution_mode: &'static str,
    pub linker_invoked: bool,
    pub check_ub: bool,
    pub ok: bool,
    pub passed_count: usize,
    pub failed_count: usize,
    pub results: Vec<TestCaseResult>,
}

pub struct TestRunner {
    check_ub: bool,
}

fn parse_ub_diagnostics(stdout: &str) -> Vec<UbDiagnostic> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("[UB ") {
            let code: &'static str = if rest.starts_with("E0701") {
                "E0701"
            } else if rest.starts_with("E0702") {
                "E0702"
            } else if rest.starts_with("E0703") {
                "E0703"
            } else if rest.starts_with("E0704") {
                "E0704"
            } else if rest.starts_with("E0705") {
                "E0705"
            } else if rest.starts_with("E0706") {
                "E0706"
            } else {
                "E0700"
            };
            let msg = rest.split_once("] ").map(|(_, m)| m.to_string()).unwrap_or_else(|| line.to_string());
            out.push(UbDiagnostic {
                code,
                stage: "ub_verifier",
                severity: "error",
                message: msg,
                alloc_id: 0,
                offset: 0,
                access_len: 0,
            });
        }
    }
    out
}

impl TestRunner {
    pub fn new(check_ub: bool) -> Self {
        Self { check_ub }
    }

    pub fn run_file_tests(&self, path: &Path) -> Result<TestReport, String> {
        let raw_src = fs::read_to_string(path).map_err(|e| format!("Failed to read `{}`: {}", path.display(), e))?;
        let (raw_prog, parse_diags) = parse_file(path)?;
        if let Some(d) = parse_diags.iter().find(|d| d.severity == "error") {
            return Err(format!("Parse error {}: {}", d.code, d.message));
        }
        let prog = monomorphize_program(&raw_prog)
            .map_err(|merrs| format!("Monomorph error {}: {}", merrs[0].code, merrs[0].message))?;
        let t_errs = TypeChecker::new().check_program(&prog);
        if !t_errs.is_empty() {
            return Err(format!("Type error {}: {}", t_errs[0].code, t_errs[0].message));
        }
        let ceiling_owned = load_fef9_toml_ceiling(path).map(|(_, c)| c).unwrap_or_default();
        let ceiling_refs: Vec<&str> = ceiling_owned.iter().map(String::as_str).collect();
        let e_errs = EffectChecker::new(CompileMode::Managed, &ceiling_refs).check_program(&prog);
        if !e_errs.is_empty() {
            return Err(format!("Effect error {}: {}", e_errs[0].code, e_errs[0].message));
        }
        let mut bc = BorrowChecker::new();
        bc.check_no_manual_lifetimes(&raw_src);
        bc.check_program(&prog);
        let b_errs = bc.finish();
        if !b_errs.is_empty() {
            return Err(format!("Borrow error {}: {}", b_errs[0].code, b_errs[0].message));
        }
        let f_errs = audit_program(&prog);
        if !f_errs.is_empty() {
            return Err(format!("FFI audit error {}: {}", f_errs[0].code, f_errs[0].message));
        }

        let test_names: Vec<String> = prog
            .functions
            .iter()
            .filter(|f| f.is_test)
            .map(|f| f.name.clone())
            .collect();

        if test_names.is_empty() {
            return Ok(TestReport {
                schema_version: "0.3",
                tool: concat!("fef9c-test ", env!("CARGO_PKG_VERSION")),
                execution_mode: "native",
                linker_invoked: false,
                check_ub: self.check_ub,
                ok: true,
                passed_count: 0,
                failed_count: 0,
                results: vec![],
            });
        }

        // Batch ALL @test functions into ONE compiled executable dispatched by `argv[1]`!
        let mut harness_prog = prog.clone();
        harness_prog.functions.retain(|f| f.name != "main");

        let mut dispatch_stmts = vec![
            Stmt::Let { name: "idx".into(), is_mut: true, ty: Some(TypeExpr::I64), value: Expr::Int(0) },
            Stmt::If {
                cond: Expr::Binary { op: ">=", lhs: Box::new(Expr::Ident("argc".into())), rhs: Box::new(Expr::Int(2)) },
                then_body: vec![Stmt::Unsafe(vec![
                    Stmt::Let {
                        name: "arg1".into(),
                        is_mut: false,
                        ty: Some(TypeExpr::Ptr(Box::new(TypeExpr::U8))),
                        value: Expr::Index { base: Box::new(Expr::Ident("argv".into())), index: Box::new(Expr::Int(1)) },
                    },
                    Stmt::Let {
                        name: "pos".into(),
                        is_mut: true,
                        ty: Some(TypeExpr::I64),
                        value: Expr::Int(0),
                    },
                    Stmt::Assign { target: Expr::Ident("idx".into()), op: "=", value: Expr::Int(0) },
                    Stmt::Loop {
                        body: vec![
                            Stmt::Let {
                                name: "ch".into(),
                                is_mut: false,
                                ty: Some(TypeExpr::I64),
                                value: Expr::Cast {
                                    expr: Box::new(Expr::Call {
                                        callee: "ptr_read_u8".into(),
                                        type_args: vec![],
                                        args: vec![(None, Expr::Ident("arg1".into())), (None, Expr::Ident("pos".into()))],
                                    }),
                                    ty: TypeExpr::I64,
                                },
                            },
                            Stmt::If {
                                cond: Expr::Binary { op: "==", lhs: Box::new(Expr::Ident("ch".into())), rhs: Box::new(Expr::Int(0)) },
                                then_body: vec![Stmt::Break],
                                else_body: vec![],
                            },
                            Stmt::Assign {
                                target: Expr::Ident("idx".into()),
                                op: "=",
                                value: Expr::Binary {
                                    op: "+",
                                    lhs: Box::new(Expr::Binary { op: "*", lhs: Box::new(Expr::Ident("idx".into())), rhs: Box::new(Expr::Int(10)) }),
                                    rhs: Box::new(Expr::Binary { op: "-", lhs: Box::new(Expr::Ident("ch".into())), rhs: Box::new(Expr::Int('0' as i64)) }),
                                },
                            },
                            Stmt::Assign { target: Expr::Ident("pos".into()), op: "+=", value: Expr::Int(1) },
                        ],
                    },
                ])],
                else_body: vec![],
            },
        ];

        for (i, tname) in test_names.iter().enumerate() {
            dispatch_stmts.push(Stmt::If {
                cond: Expr::Binary { op: "==", lhs: Box::new(Expr::Ident("idx".into())), rhs: Box::new(Expr::Int(i as i64)) },
                then_body: vec![
                    Stmt::Expr(Expr::Call { callee: tname.clone(), type_args: vec![], args: vec![] }),
                    Stmt::Return(Some(Expr::Int(0))),
                ],
                else_body: vec![],
            });
        }
        dispatch_stmts.push(Stmt::Return(Some(Expr::Int(1))));

        harness_prog.functions.push(FnDecl {
            is_pub: true,
            is_pure: false,
            is_async: false,
            is_no_mangle: false,
            is_export_c: false,
            is_test: false,
            name: "main".into(),
            generics: vec![],
            params: vec![
                ("argc".into(), TypeExpr::I32),
                ("argv".into(), TypeExpr::Ptr(Box::new(TypeExpr::Ptr(Box::new(TypeExpr::U8))))),
            ],
            ret_type: TypeExpr::I32,
            effects: vec!["io".into()],
            pre_conds: vec![],
            post_conds: vec![],
            stmts: dispatch_stmts,
        });

        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("suite");
        let tmp_dir = std::env::temp_dir().join("fef9c_batched_tests");
        let _ = fs::create_dir_all(&tmp_dir);
        let ir_path = tmp_dir.join(format!("{}_harness.ll", stem));
        let exe_path = tmp_dir.join(if cfg!(windows) {
            format!("{}_harness.exe", stem)
        } else {
            format!("{}_harness", stem)
        });
        let host_triple = if cfg!(target_os = "windows") {
            "x86_64-pc-windows-msvc"
        } else if cfg!(target_os = "macos") {
            if cfg!(target_arch = "aarch64") {
                "aarch64-apple-darwin"
            } else {
                "x86_64-apple-darwin"
            }
        } else if cfg!(target_arch = "aarch64") {
            "aarch64-unknown-linux-gnu"
        } else {
            "x86_64-unknown-linux-gnu"
        };

        let ir = LlvmEmitter::new(host_triple, CompileMode::Managed)
            .with_ub_checks(self.check_ub)
            .emit_program(&harness_prog);
        fs::write(&ir_path, &ir).map_err(|e| e.to_string())?;

        let cfg = BuildConfig {
            ir_path,
            output_bin: exe_path.clone(),
            target_triple: host_triple.into(),
            mode: CompileMode::Managed,
            release: false,
            linker_script: None,
            raw_bin_out: None,
            extra_libs: vec![],
            gui_subsystem: false,
            debug_info: false,
        };
        build_native(&cfg)?;

        let mut results = Vec::new();
        for (i, tname) in test_names.iter().enumerate() {
            let t0 = std::time::Instant::now();
            match Command::new(&exe_path).arg(i.to_string()).output() {
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
                    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
                    let combined = if stderr.is_empty() { stdout.clone() } else { format!("{}\n{}", stdout, stderr) };
                    let ub_diags = parse_ub_diagnostics(&combined);
                    let passed = out.status.success() && ub_diags.is_empty();
                    let msg = if passed {
                        None
                    } else {
                        Some(format!("Exited with {:?}: {}", out.status, combined.trim()))
                    };
                    results.push(TestCaseResult {
                        name: tname.clone(),
                        passed,
                        duration_us: t0.elapsed().as_micros(),
                        ub_diagnostics: ub_diags,
                        message: msg,
                    });
                }
                Err(e) => results.push(TestCaseResult {
                    name: tname.clone(),
                    passed: false,
                    duration_us: t0.elapsed().as_micros(),
                    ub_diagnostics: vec![],
                    message: Some(e.to_string()),
                }),
            }
        }

        let passed = results.iter().filter(|r| r.passed).count();
        Ok(TestReport {
            schema_version: "0.3",
            tool: concat!("fef9c-test ", env!("CARGO_PKG_VERSION")),
            execution_mode: "native",
            linker_invoked: true,
            check_ub: self.check_ub,
            ok: passed == results.len(),
            passed_count: passed,
            failed_count: results.len() - passed,
            results,
        })
    }

    pub fn run_file_tests_fast(&self, path: &Path, max_steps: usize) -> Result<TestReport, String> {
        let raw_src = fs::read_to_string(path).map_err(|e| format!("Failed to read `{}`: {}", path.display(), e))?;
        let (raw_prog, parse_diags) = parse_file(path)?;
        if let Some(d) = parse_diags.iter().find(|d| d.severity == "error") {
            return Err(format!("Parse error {}: {}", d.code, d.message));
        }
        let prog = monomorphize_program(&raw_prog)
            .map_err(|merrs| format!("Monomorph error {}: {}", merrs[0].code, merrs[0].message))?;
        let t_errs = TypeChecker::new().check_program(&prog);
        if !t_errs.is_empty() {
            return Err(format!("Type error {}: {}", t_errs[0].code, t_errs[0].message));
        }
        let ceiling_owned = load_fef9_toml_ceiling(path).map(|(_, c)| c).unwrap_or_default();
        let ceiling_refs: Vec<&str> = ceiling_owned.iter().map(String::as_str).collect();
        let e_errs = EffectChecker::new(CompileMode::Managed, &ceiling_refs).check_program(&prog);
        if !e_errs.is_empty() {
            return Err(format!("Effect error {}: {}", e_errs[0].code, e_errs[0].message));
        }
        let mut bc = BorrowChecker::new();
        bc.check_no_manual_lifetimes(&raw_src);
        bc.check_program(&prog);
        let b_errs = bc.finish();
        if !b_errs.is_empty() {
            return Err(format!("Borrow error {}: {}", b_errs[0].code, b_errs[0].message));
        }
        let f_errs = audit_program(&prog);
        if !f_errs.is_empty() {
            return Err(format!("FFI audit error {}: {}", f_errs[0].code, f_errs[0].message));
        }

        let test_names: Vec<String> = prog
            .functions
            .iter()
            .filter(|f| f.is_test)
            .map(|f| f.name.clone())
            .collect();

        if test_names.is_empty() {
            return Ok(TestReport {
                schema_version: "0.3",
                tool: concat!("fef9c-test ", env!("CARGO_PKG_VERSION")),
                execution_mode: "fast_ast",
                linker_invoked: false,
                check_ub: self.check_ub,
                ok: true,
                passed_count: 0,
                failed_count: 0,
                results: vec![],
            });
        }

        let mut interp = FastAstInterpreter::new(&prog, self.check_ub, max_steps);
        let mut results = Vec::new();
        for tname in test_names {
            let t0 = std::time::Instant::now();
            match interp.run_test(&tname) {
                Ok(val) => {
                    let nonzero = match val {
                        EvalValue::Int { v, .. } if v != 0 => Some(v),
                        _ => None,
                    };
                    if let Some(code) = nonzero {
                        results.push(TestCaseResult {
                            name: tname,
                            passed: false,
                            duration_us: t0.elapsed().as_micros(),
                            ub_diagnostics: vec![],
                            message: Some(format!("@test returned non-zero status {}", code)),
                        });
                    } else {
                        results.push(TestCaseResult {
                            name: tname,
                            passed: true,
                            duration_us: t0.elapsed().as_micros(),
                            ub_diagnostics: vec![],
                            message: None,
                        });
                    }
                }
                Err(FastEvalFailure::NeedsNative(reason)) => {
                    results.push(TestCaseResult {
                        name: tname,
                        passed: false,
                        duration_us: t0.elapsed().as_micros(),
                        ub_diagnostics: vec![],
                        message: Some(format!("NeedsNative: {}", reason)),
                    });
                }
                Err(FastEvalFailure::RuntimeError { code, message }) => {
                    let ub = if code.starts_with("E07") || code.starts_with("E06") {
                        vec![UbDiagnostic {
                            code,
                            stage: "fast_eval",
                            severity: "error",
                            message: message.clone(),
                            alloc_id: 0,
                            offset: 0,
                            access_len: 0,
                        }]
                    } else {
                        vec![]
                    };
                    results.push(TestCaseResult {
                        name: tname,
                        passed: false,
                        duration_us: t0.elapsed().as_micros(),
                        ub_diagnostics: ub,
                        message: Some(format!("[{}] {}", code, message)),
                    });
                }
                Err(FastEvalFailure::UbTrap(diag)) => {
                    results.push(TestCaseResult {
                        name: tname,
                        passed: false,
                        duration_us: t0.elapsed().as_micros(),
                        ub_diagnostics: vec![diag.clone()],
                        message: Some(format!("[UB {}] {}", diag.code, diag.message)),
                    });
                }
            }
        }

        let passed = results.iter().filter(|r| r.passed).count();
        Ok(TestReport {
            schema_version: "0.3",
            tool: concat!("fef9c-test ", env!("CARGO_PKG_VERSION")),
            execution_mode: "fast_ast",
            linker_invoked: false,
            check_ub: self.check_ub,
            ok: passed == results.len(),
            passed_count: passed,
            failed_count: results.len() - passed,
            results,
        })
    }

    pub fn run_suite(&self, filter: Option<&str>) -> TestReport {
        let cases: Vec<(&str, fn(bool) -> Result<Vec<UbDiagnostic>, (String, Vec<UbDiagnostic>)>)> = vec![
            ("alloc_and_read_initialized", |u| {
                if !u { return Ok(vec![]); }
                let mut m = UbVerifier::new(); let p = m.alloc(8, 8);
                m.write(p, &[1,2,3,4]).map_err(|d| (d.message.clone(), vec![d]))?;
                let b = m.read(p, 4).map_err(|d| (d.message.clone(), vec![d]))?;
                if b == [1,2,3,4] { Ok(vec![]) } else { Err(("Mismatch".into(), vec![])) }
            }),
            ("detect_uninit_read_e0703", |u| {
                if !u { return Ok(vec![]); }
                let mut m = UbVerifier::new(); let p = m.alloc(8, 8);
                m.write(p, &[0xAA, 0xBB]).map_err(|d| (d.message.clone(), vec![d]))?;
                match m.read(p, 4) { Err(d) if d.code == "E0703" => Ok(vec![d]), _ => Err(("Expected E0703".into(), vec![])) }
            }),
            ("detect_aliasing_e0704", |u| {
                if !u { return Ok(vec![]); }
                let mut m = UbVerifierV2::new(); let p = m.alloc(64, 64);
                m.acquire_borrow(p, 32, BorrowKind::Exclusive).map_err(|d| (d.message.clone(), vec![d]))?;
                match m.acquire_borrow(Provenance { alloc_id: p.alloc_id, offset: 16 }, 32, BorrowKind::Exclusive) {
                    Err(d) if d.code == "E0704" => Ok(vec![d]), _ => Err(("Expected E0704".into(), vec![]))
                }
            }),
            ("detect_unaligned_mmio_e0705", |u| {
                if !u { return Ok(vec![]); }
                let mut m = UbVerifierV2::new();
                match m.check_aligned_mmio_read(0xB8002, 4, 4) { Err(d) if d.code == "E0705" => Ok(vec![d]), _ => Err(("Expected E0705".into(), vec![])) }
            }),
        ];
        let mut results = Vec::new();
        for (name, f) in cases {
            if let Some(flt) = filter { if !name.contains(flt) { continue; } }
            let t0 = std::time::Instant::now();
            match f(self.check_ub) {
                Ok(ub) => results.push(TestCaseResult { name: name.into(), passed: true, duration_us: t0.elapsed().as_micros(), ub_diagnostics: ub, message: None }),
                Err((msg, ub)) => results.push(TestCaseResult { name: name.into(), passed: false, duration_us: t0.elapsed().as_micros(), ub_diagnostics: ub, message: Some(msg) }),
            }
        }
        let passed = results.iter().filter(|r| r.passed).count();
        TestReport {
            schema_version: "0.3",
            tool: concat!("fef9c-test ", env!("CARGO_PKG_VERSION")),
            execution_mode: "builtin_ub_suite",
            linker_invoked: false,
            check_ub: self.check_ub,
            ok: passed == results.len(),
            passed_count: passed,
            failed_count: results.len() - passed,
            results,
        }
    }
}
