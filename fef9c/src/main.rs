use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, exit};

use fef9c::borrowck::BorrowChecker;
use fef9c::c_abi::{AbiType, CAbiEmitter, ExportedFn, ExternFn};
use fef9c::codegen::{CompileMode, LlvmEmitter};
use fef9c::comptime::{ComptimeEvaluator, ComptimeExpr, ComptimeFn, ComptimeStmt, ConstValue};
use fef9c::debuginfo::{DebugFormat, DebugInfoBuilder};
use fef9c::diag::{byte_range_to_span, enrich_diagnostics, render_json_diag};
use fef9c::driver::{BuildConfig, build_native_timed, build_native_with_cpu};
use fef9c::effects::{EffectChecker, load_fef9_toml_ceiling};
use fef9c::ffi_audit::{Lockfile, audit_boundaries, audit_program};
use fef9c::fmt_lint::{FmtExpr, FmtFn, FmtProgram, FmtStmt, Formatter, Linter};
use fef9c::frontend::{parse_file, parse_file_timed, parse_source};
use fef9c::modules::build_incremental;
use fef9c::monomorph::monomorphize_program;
use fef9c::layout::{FieldType, StructField, StructRepr, compute_struct_layout, emit_llvm_struct, emit_packed_getter};
use fef9c::lsp::LspServer;
use fef9c::pkg::{self, DepSpec};
use fef9c::reflection::{FieldInfo, TypeInfo, TypeRegistry};
use fef9c::tensor_pass::{Layout, TensorOp, TensorSimdLowerer, TensorType};
use fef9c::test_runner::TestRunner;
use fef9c::typeck::TypeChecker;
use fef9c::ub_verifier::{BorrowKind, Provenance, UbVerifier, UbVerifierV2};
use fef9c::{Expr, FnDecl, Program, Stmt, TypeExpr};

fn main() {
    let args: Vec<String> = env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("help");
    let rest = if args.len() > 2 { &args[2..] } else { &[] };

    let bare = args.iter().any(|a| a == "--mode=bare");
    let ub_mode_bare = args.iter().any(|a| a == "--ub-mode=bare");
    let release = args.iter().any(|a| a == "--release");
    let fp_contract_fast = args.iter().any(|a| a == "--fp-contract=fast");
    let format_opt = find_flag_value(&args, "--format", "--format=");
    let json = match format_opt {
        Some("json") => true,
        Some("human") => false,
        Some(other) => {
            eprintln!("Unknown --format value `{}` (expected `human` or `json`)", other);
            exit(1);
        }
        None => args.iter().any(|a| a == "--json"),
    };
    let check_ub = args.iter().any(|a| a == "--check-ub") || ub_mode_bare;
    let gui = args.iter().any(|a| a == "--gui");
    let debug_info = args.iter().any(|a| a == "--debug" || a == "-g");
    let locked = args.iter().any(|a| a == "--locked");
    let incremental = args.iter().any(|a| a == "--incremental");
    let effect_inlay_hints = args.iter().any(|a| a == "--effect-inlay-hints");
    let fmt_check = args.iter().any(|a| a == "--check");
    let fmt_write = args.iter().any(|a| a == "--write" || a == "-w");
    let lint_strict = args.iter().any(|a| a == "--strict");
    let with_lint = args.iter().any(|a| a == "--with-lint");
    let test_fast = args.iter().any(|a| a == "--fast");
    let test_native = args.iter().any(|a| a == "--native");
    let max_steps: usize = args
        .iter()
        .find_map(|a| a.strip_prefix("--max-steps="))
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(500_000);
    let profile_phases = args.iter().any(|a| a == "--profile-phases");
    let mode = if bare { CompileMode::Bare } else { CompileMode::Managed };

    let ceiling_override: Option<Vec<String>> = args
        .iter()
        .find_map(|a| a.strip_prefix("--effect-ceiling="))
        .map(|s| s.split(',').filter(|x| !x.is_empty()).map(|x| x.trim().to_string()).collect());

    let default_target = if bare {
        "aarch64-unknown-none"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "aarch64-unknown-linux-gnu"
    } else if cfg!(target_os = "linux") {
        "x86_64-unknown-linux-gnu"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "aarch64-apple-darwin"
    } else if cfg!(target_os = "macos") {
        "x86_64-apple-darwin"
    } else {
        "x86_64-pc-windows-msvc"
    };
    let target = args
        .iter()
        .find_map(|a| a.strip_prefix("--target="))
        .unwrap_or(default_target);
    let target_cpu = args
        .iter()
        .find_map(|a| a.strip_prefix("--target-cpu="));

    match cmd {
        "--version" | "-V" | "version" => {
            println!("fef9c {}", env!("CARGO_PKG_VERSION"));
        }
        "check"       => cmd_check(rest, mode, json, locked, ceiling_override.as_deref(), profile_phases, with_lint, lint_strict),
        "audit"       => cmd_audit(rest, mode, json, lint_strict),
        "emit-ir"     => cmd_emit_ir(rest, target, mode, release, fp_contract_fast, debug_info, check_ub, locked, ceiling_override.as_deref(), profile_phases),
        "build"       => cmd_build(rest, target, target_cpu, mode, release, fp_contract_fast, gui, debug_info, check_ub, locked, incremental, ceiling_override.as_deref(), profile_phases),
        "run"         => cmd_run(rest, target, target_cpu, release, fp_contract_fast, gui, debug_info, check_ub, locked, ceiling_override.as_deref()),
        "test"        => cmd_test(check_ub, json, locked, test_fast && !test_native, with_lint, lint_strict, max_steps, rest),
        "init"        => cmd_pkg_init(rest),
        "new"         => cmd_pkg_new(rest),
        "add"         => cmd_pkg_add(rest),
        "remove"      => cmd_pkg_remove(rest),
        "update"      => cmd_pkg_update(rest),
        "fetch"       => cmd_pkg_fetch(rest),
        "vendor"      => cmd_pkg_vendor(rest),
        "doc"         => cmd_pkg_doc(rest),
        "publish"     => cmd_pkg_publish(rest),
        "lock"        => cmd_lock(rest),
        "fmt"         => cmd_fmt(rest, json, fmt_check, fmt_write),
        "lint"        => cmd_lint(rest, json, lint_strict),
        "lsp"         => {
            let mut srv = LspServer::new(effect_inlay_hints);
            if let Err(e) = srv.run_stdio() {
                eprintln!("[lsp] IO error: {}", e);
                exit(1);
            }
        }
        "simd-matmul" => cmd_simd_matmul(target),
        "c-abi"       => cmd_c_abi(target),
        "layout"      => cmd_layout(),
        "comptime"    => cmd_comptime(),
        "reflect"     => cmd_reflect(),
        "check-ub"    => cmd_check_ub(),
        "debuginfo"   => cmd_debuginfo(mode),
        "run-all" => {
            cmd_emit_ir(&[], target, mode, false, false, debug_info, false, false, None, false);
            cmd_simd_matmul(target);
            cmd_c_abi(target);
            cmd_layout();
            cmd_comptime();
            cmd_reflect();
            cmd_check_ub();
            cmd_debuginfo(mode);
            cmd_fmt(&[], false, false, false);
            cmd_lint(&[], false, false);
        }
        _ => print_usage(),
    }
}

fn find_positional_file(args: &[String]) -> Option<&str> {
    let mut skip_next = false;
    for a in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if a == "-o" || a == "--out" || a == "--linker-script" || a == "--raw-bin" || a == "--format" {
            skip_next = true;
            continue;
        }
        if a.starts_with('-') {
            continue;
        }
        return Some(a.as_str());
    }
    None
}

fn find_flag_value<'a>(args: &'a [String], short: &str, prefix: &str) -> Option<&'a str> {
    for i in 0..args.len() {
        if args[i] == short && i + 1 < args.len() {
            return Some(args[i + 1].as_str());
        }
        if let Some(v) = args[i].strip_prefix(prefix) {
            return Some(v);
        }
    }
    None
}

fn collect_libs(args: &[String]) -> Vec<String> {
    args.iter()
        .filter_map(|a| a.strip_prefix("-l").map(String::from))
        .collect()
}

fn print_usage() {
    println!(
        "fef9c {} - FEF9 (Frank Edward Forrester 9000) Compiler & Tooling CLI

USAGE:
    fef9c <SUBCOMMAND> [FILE.fef9] [OPTIONS]

SUBCOMMANDS:
    check [file]  Parse, type-check, effect-check, borrow-check & FFI-audit (or fef9.toml)
    audit [file]  Explicit boundary audit (unsafe, raw ptr, MMIO, extern \"C\") with --strict/--json
    emit-ir [f]   Emit LLVM 20 IR (.ll) for a .fef9 file (or sample program)
    build [file]  Compile a .fef9 file or fef9.toml package to native EXE/ELF/img
    run [file]    Compile & execute a managed .fef9 program or fef9.toml package
    test [file]   Run UB suite, @test functions in <file.fef9>, or fef9.toml package
    init          Initialize a fef9.toml package in the current directory (--lib optional)
    new <name>    Create a new FEF9 package directory (--lib optional)
    add <dep>     Add a dependency to fef9.toml (--path, --git, --rev, --version, --max-effects)
    remove <dep>  Remove a dependency from fef9.toml
    update        Resolve dependencies and write reproducible fef9.lock.json
    fetch         Fetch/resolve all dependencies declared in fef9.toml
    vendor        Copy resolved dependencies into vendor/ for offline builds
    doc           Generate Markdown API docs in target/doc/
    publish       Publish package to a local registry (--registry=<dir>)
    lock <file>   Generate reproducible SHA-256 lockfile (fef9.lock.json)
    fmt [file]    Format a .fef9 file (--check, --write/-w, --format=json)
    lint [file]   Lint a .fef9 file with JSON diagnostics (L0101..L0108, --strict)
    lsp           Run JSON-RPC 2.0 Language Server over stdio
    simd-matmul   Emit AVX2/FMA SIMD matmul IR to gemm.ll
    c-abi         Emit extern \"C\" import & dllexport header
    layout        Compute @packed struct layout & bit getter
    comptime      Run sandboxed pure/no_alloc comptime evaluator
    reflect       Generate @json serializer via type_info<T>()
    check-ub      Run Miri-style provenance, aliasing & MMIO checks
    debuginfo     Emit DWARF/CodeView !DI* metadata trailer
    run-all       Execute all phase demos in sequence

OPTIONS:
    -o <PATH>                   Output path (.ll, .exe, .elf, or .lock.json)
    --mode=bare                 Target freestanding bare-metal
    --target=<TRIPLE>           Override LLVM target triple
    --target-cpu=<CPU>          Target CPU for baseline codegen (default: x86-64 portable)
    --profile-phases            Emit per-phase JSON timing breakdown to stderr
    --linker-script=<PATH>      Linker script for --mode=bare
    --raw-bin=<PATH>            Emit raw binary image via rust-objcopy (e.g. kernel8.img)
    --release                   Compile with -O3 (portable x86-64 by default; add --target-cpu=native for host AVX2/FMA) or -O2 (bare)
    --fp-contract=fast          Allow LLVM IR FMA contraction (`fadd/fsub/fmul contract`; off by default for strict IEEE-754)
    -g, --debug                 Emit DWARF v5 / CodeView PDB debug info metadata
    --check-ub                  Instrument runtime bounds/null/MMIO UB guards
    --with-lint                 Run strict/canonical linter in `check` or `test --fast`
    --fast                      Execute pure @test functions in sandboxed AST interpreter (no link)
    --native                    Force native LLVM compile+link for `fef9c test <file>`
    --max-steps=<N>             Step limit for `fef9c test --fast` (default: 500000)
    --locked                    Verify SHA-256 digests against fef9.lock.json (E0903)
    --effect-ceiling=a,b,c      Override fef9.toml effect ceiling
    --effect-inlay-hints        Emit inferred effect inlay hints in `fef9c lsp`
    -l<LIB>                     Link extra system library (e.g. -luser32 -lgdi32)
    --gui                       Link Windows GUI subsystem (no console window)
    --format=<human|json>       Output format (alias: --json for --format=json)
    --json                      Emit machine-readable JSON diagnostics",
        env!("CARGO_PKG_VERSION")
    );
}

fn find_lockfile(start_path: &Path) -> Option<PathBuf> {
    let mut dir = if start_path.is_file() { start_path.parent()?.to_path_buf() } else { start_path.to_path_buf() };
    for _ in 0..4 {
        let cand = dir.join("fef9.lock.json");
        if cand.exists() {
            return Some(cand);
        }
        if !dir.pop() { break; }
    }
    None
}

#[derive(Default)]
struct PhaseTimings {
    lex_ms: f64,
    parse_ms: f64,
    monomorph_ms: f64,
    typeck_ms: f64,
    effects_ms: f64,
    borrowck_ms: f64,
    ffi_audit_ms: f64,
    codegen_ms: f64,
    llvm_opt_ms: f64,
    link_ms: f64,
    ir_bytes: usize,
    fns_total: usize,
    fns_emitted: usize,
}

impl PhaseTimings {
    fn emit_stderr(&self, total_ms: f64) {
        let j = serde_json::json!({
            "lex_ms": (self.lex_ms * 1000.0).round() / 1000.0,
            "parse_ms": (self.parse_ms * 1000.0).round() / 1000.0,
            "monomorph_ms": (self.monomorph_ms * 1000.0).round() / 1000.0,
            "typeck_ms": (self.typeck_ms * 1000.0).round() / 1000.0,
            "effects_ms": (self.effects_ms * 1000.0).round() / 1000.0,
            "borrowck_ms": (self.borrowck_ms * 1000.0).round() / 1000.0,
            "ffi_audit_ms": (self.ffi_audit_ms * 1000.0).round() / 1000.0,
            "codegen_ms": (self.codegen_ms * 1000.0).round() / 1000.0,
            "llvm_opt_ms": (self.llvm_opt_ms * 1000.0).round() / 1000.0,
            "link_ms": (self.link_ms * 1000.0).round() / 1000.0,
            "total_ms": (total_ms * 1000.0).round() / 1000.0,
            "ir_bytes": self.ir_bytes,
            "fns_total": self.fns_total,
            "fns_emitted": self.fns_emitted,
        });
        eprintln!("[profile-phases] {}", j);
    }
}

fn check_pipeline(
    path: &Path,
    mode: CompileMode,
    locked: bool,
    ceiling_override: Option<&[String]>,
) -> Result<Program, Vec<serde_json::Value>> {
    let mut pt = PhaseTimings::default();
    check_pipeline_timed(path, mode, locked, ceiling_override, &mut pt)
}

fn check_pipeline_timed(
    path: &Path,
    mode: CompileMode,
    locked: bool,
    ceiling_override: Option<&[String]>,
    pt: &mut PhaseTimings,
) -> Result<Program, Vec<serde_json::Value>> {
    let raw_src = fs::read_to_string(path).unwrap_or_default();
    let (prog, parse_diags, ptm) = match parse_file_timed(path) {
        Ok(r) => r,
        Err(e) => {
            return Err(vec![serde_json::json!({
                "code": "E0001", "severity": "error", "stage": "io", "message": e
            })]);
        }
    };
    pt.lex_ms = ptm.lex_ms;
    pt.parse_ms = ptm.parse_ms;

    let mut errors = Vec::new();
    for d in parse_diags {
        if d.severity == "error" {
            errors.push(serde_json::to_value(d).unwrap());
        }
    }
    let t_mono = std::time::Instant::now();
    let concrete_prog = match monomorphize_program(&prog) {
        Ok(cp) => cp,
        Err(merrs) => {
            pt.monomorph_ms = t_mono.elapsed().as_secs_f64() * 1000.0;
            for me in merrs {
                errors.push(serde_json::to_value(me).unwrap());
            }
            return Err(errors);
        }
    };
    pt.monomorph_ms = t_mono.elapsed().as_secs_f64() * 1000.0;
    let prog = concrete_prog;
    pt.fns_total = prog.all_functions().len();

    let t_tc = std::time::Instant::now();
    for e in TypeChecker::new().check_program(&prog) {
        errors.push(serde_json::to_value(e).unwrap());
    }
    pt.typeck_ms = t_tc.elapsed().as_secs_f64() * 1000.0;

    // Load fef9.toml effect_ceiling unless explicitly overridden
    let ceiling_owned: Vec<String> = if let Some(ov) = ceiling_override {
        ov.to_vec()
    } else {
        load_fef9_toml_ceiling(path).map(|(_, c)| c).unwrap_or_default()
    };
    let ceiling_refs: Vec<&str> = ceiling_owned.iter().map(String::as_str).collect();
    let t_eff = std::time::Instant::now();
    for e in EffectChecker::new(mode, &ceiling_refs).check_program(&prog) {
        errors.push(serde_json::to_value(e).unwrap());
    }
    pt.effects_ms = t_eff.elapsed().as_secs_f64() * 1000.0;

    let t_bc = std::time::Instant::now();
    let mut bc = BorrowChecker::new();
    bc.check_no_manual_lifetimes(&raw_src);
    bc.check_program(&prog);
    for e in bc.finish() {
        errors.push(serde_json::to_value(e).unwrap());
    }
    pt.borrowck_ms = t_bc.elapsed().as_secs_f64() * 1000.0;

    let t_ffi = std::time::Instant::now();
    for e in audit_program(&prog) {
        errors.push(serde_json::to_value(e).unwrap());
    }
    pt.ffi_audit_ms = t_ffi.elapsed().as_secs_f64() * 1000.0;

    if locked {
        match find_lockfile(path) {
            Some(lf_path) => match fs::read_to_string(&lf_path).map_err(|e| e.to_string()).and_then(|s| Lockfile::from_json(&s)) {
                Ok(lf) => {
                    for e in lf.verify_files(&prog.source_files) {
                        errors.push(serde_json::to_value(e).unwrap());
                    }
                }
                Err(e) => errors.push(serde_json::json!({
                    "code": "E0903", "severity": "error", "stage": "lockfile", "message": e
                })),
            },
            None => errors.push(serde_json::json!({
                "code": "E0903", "severity": "error", "stage": "lockfile", "message": "Missing fef9.lock.json for --locked build"
            })),
        }
    }

    if errors.is_empty() {
        Ok(prog)
    } else {
        Err(errors)
    }
}

fn resolve_manifest_arg(args: &[String]) -> Option<PathBuf> {
    if let Some(p) = args.iter().find_map(|a| a.strip_prefix("--manifest-path=")) {
        return Some(PathBuf::from(p));
    }
    let cwd = PathBuf::from("fef9.toml");
    if cwd.exists() { Some(cwd) } else { None }
}

fn cmd_check(
    args: &[String],
    mode: CompileMode,
    json: bool,
    locked: bool,
    ceiling_override: Option<&[String]>,
    profile_phases: bool,
    with_lint: bool,
    lint_strict: bool,
) {
    let t_total = std::time::Instant::now();
    let mut pt = PhaseTimings::default();
    let Some(file) = find_positional_file(args) else {
        if let Some(manifest) = resolve_manifest_arg(args) {
            match pkg::check_package(&manifest, locked, ceiling_override) {
                Ok((prog, ws)) => {
                    if json {
                        println!("{}", serde_json::json!({
                            "schema_version": "1.0",
                            "ok": true, "manifest": manifest.display().to_string(),
                            "packages": ws.packages.len(), "functions": prog.all_functions().len(), "errors": []
                        }));
                    } else {
                        println!("[check] OK: {} ({} pkgs, {} fns)", manifest.display(), ws.packages.len(), prog.all_functions().len());
                    }
                }
                Err(errs) => {
                    let fallback_file = manifest.parent().unwrap_or(Path::new(".")).join("src").join("main.fef9");
                    let fallback_str = fallback_file.display().to_string();
                    let src = fs::read_to_string(&fallback_file).unwrap_or_default();
                    let enriched = enrich_diagnostics(errs, &fallback_str, &src);
                    if json {
                        println!("{}", serde_json::json!({
                            "schema_version": "1.0",
                            "ok": false,
                            "manifest": manifest.display().to_string(),
                            "error_count": enriched.len(),
                            "errors": enriched
                        }));
                    } else {
                        eprintln!("[check] FAILED:\n{}", serde_json::to_string_pretty(&enriched).unwrap());
                    }
                    exit(1);
                }
            }
            return;
        }
        eprintln!("Usage: fef9c check <file.fef9> [--with-lint] [--strict] [--mode=bare] [--format=json] [--json] [--locked] [--effect-ceiling=...]");
        exit(1);
    };
    let src_for_lint = if with_lint { fs::read_to_string(file).unwrap_or_default() } else { String::new() };
    let (lint_ok, lint_findings) = if with_lint {
        let (raw_prog, _) = parse_source(&src_for_lint);
        let rep = Linter::lint_file_full(&raw_prog, &src_for_lint, lint_strict);
        let raw_f: Vec<serde_json::Value> = rep.findings.iter().map(|f| serde_json::to_value(f).unwrap()).collect();
        let enriched_f = enrich_diagnostics(raw_f, file, &src_for_lint);
        (rep.ok, enriched_f)
    } else {
        (true, Vec::new())
    };
    match check_pipeline_timed(Path::new(file), mode, locked, ceiling_override, &mut pt) {
        Ok(prog) => {
            if profile_phases {
                pt.emit_stderr(t_total.elapsed().as_secs_f64() * 1000.0);
            }
            let overall_ok = !with_lint || lint_ok;
            if json {
                let mut obj = serde_json::json!({
                    "schema_version": "1.0",
                    "ok": overall_ok,
                    "file": file,
                    "functions": prog.all_functions().len(),
                    "structs": prog.structs.len(),
                    "impls": prog.impls.len(),
                    "error_count": 0,
                    "errors": []
                });
                if with_lint {
                    let map = obj.as_object_mut().unwrap();
                    map.insert("lint_ok".into(), serde_json::json!(lint_ok));
                    map.insert("lint_count".into(), serde_json::json!(lint_findings.len()));
                    map.insert("lint_findings".into(), serde_json::Value::Array(lint_findings.clone()));
                }
                println!("{}", obj);
            } else if overall_ok {
                println!(
                    "[check] OK: {} ({} structs, {} enums, {} statics, {} impls, {} fns{})",
                    file,
                    prog.structs.len(),
                    prog.enums.len(),
                    prog.statics.len(),
                    prog.impls.len(),
                    prog.all_functions().len(),
                    if with_lint { format!(", lint={} finding(s)", lint_findings.len()) } else { String::new() }
                );
            } else {
                eprintln!("[check] LINT FAILED with {} finding(s):", lint_findings.len());
                for f in &lint_findings {
                    eprint!("{}", render_json_diag(f, file, Some(&src_for_lint)));
                }
            }
            if !overall_ok {
                exit(1);
            }
        }
        Err(errs) => {
            let src = if with_lint {
                src_for_lint.clone()
            } else {
                fs::read_to_string(file).unwrap_or_default()
            };
            let enriched = enrich_diagnostics(errs, file, &src);
            if json {
                let mut obj = serde_json::json!({
                    "schema_version": "1.0",
                    "ok": false,
                    "file": file,
                    "error_count": enriched.len(),
                    "errors": enriched
                });
                if with_lint {
                    let map = obj.as_object_mut().unwrap();
                    map.insert("lint_ok".into(), serde_json::json!(lint_ok));
                    map.insert("lint_count".into(), serde_json::json!(lint_findings.len()));
                    map.insert("lint_findings".into(), serde_json::Value::Array(lint_findings));
                }
                println!("{}", obj);
            } else {
                eprintln!("[check] FAILED with {} error(s):", enriched.len());
                for e in &enriched {
                    eprint!("{}", render_json_diag(e, file, Some(&src)));
                }
            }
            exit(1);
        }
    }
}

fn cmd_audit(args: &[String], mode: CompileMode, json: bool, strict: bool) {
    let Some(file) = find_positional_file(args) else {
        eprintln!("Usage: fef9c audit <file.fef9|.f9> [--strict] [--mode=bare] [--format=json]");
        exit(1);
    };
    let path = Path::new(file);
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            if json {
                println!("{}", serde_json::json!({
                    "schema_version": "1.0",
                    "ok": false,
                    "file": file,
                    "errors": [{ "code": "E0001", "severity": "error", "stage": "io", "message": e.to_string() }]
                }));
            } else {
                eprintln!("[audit] Failed to read `{}`: {}", file, e);
            }
            exit(1);
        }
    };
    let (raw_prog, parse_diags) = match parse_file(path) {
        Ok(r) => r,
        Err(e) => {
            if json {
                println!("{}", serde_json::json!({
                    "schema_version": "1.0",
                    "ok": false,
                    "file": file,
                    "errors": [{ "code": "E0001", "severity": "error", "stage": "parser", "message": e }]
                }));
            } else {
                eprintln!("[audit] Parse failed: {}", e);
            }
            exit(1);
        }
    };
    if let Some(d) = parse_diags.iter().find(|d| d.severity == "error") {
        let errs = enrich_diagnostics(vec![serde_json::to_value(d).unwrap()], file, &src);
        if json {
            println!("{}", serde_json::json!({
                "schema_version": "1.0",
                "ok": false,
                "file": file,
                "errors": errs
            }));
        } else {
            eprintln!("[audit] Parse error: [{}] {}", d.code, d.message);
        }
        exit(1);
    }
    let prog = monomorphize_program(&raw_prog).unwrap_or(raw_prog);
    let report = audit_boundaries(&prog, file, &src, mode, strict);
    if json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
    } else {
        let cs = &report.capability_summary;
        println!(
            "[audit] {} {}: fns={} (safe={}, unsafe={}), unsafe_blocks={}, externs={}, raw_ops={}, undoc_unsafe={}, undoc_extern={}, effects=[{}]",
            if report.ok { "OK" } else { "FAILED" },
            file,
            cs.total_fns,
            cs.safe_fns,
            cs.unsafe_fns,
            cs.unsafe_block_count,
            cs.extern_count,
            cs.raw_op_count,
            cs.undocumented_unsafe_count,
            cs.undocumented_extern_count,
            cs.effects_used.join(", ")
        );
        for e in &report.errors {
            eprint!("{}", render_json_diag(e, file, Some(&src)));
        }
    }
    if !report.ok {
        exit(1);
    }
}

fn cmd_emit_ir(args: &[String], target: &str, mode: CompileMode, release: bool, fp_contract_fast: bool, debug_info: bool, check_ub: bool, locked: bool, ceiling_override: Option<&[String]>, profile_phases: bool) {
    let t_total = std::time::Instant::now();
    let mut pt = PhaseTimings::default();
    let out_path = find_flag_value(args, "-o", "--out=").unwrap_or("out.ll");
    let prog = if let Some(file) = find_positional_file(args) {
        match check_pipeline_timed(Path::new(file), mode, locked, ceiling_override, &mut pt) {
            Ok(p) => p,
            Err(errs) => {
                eprintln!("[emit-ir] Check failed:\n{}", serde_json::to_string_pretty(&errs).unwrap());
                exit(1);
            }
        }
    } else {
        let name = if mode == CompileMode::Bare { "kernel_main" } else { "compute" };
        Program {
            functions: vec![FnDecl {
                is_pub: true,
                is_pure: false,
                is_async: false,
                is_no_mangle: mode == CompileMode::Bare,
                is_export_c: false,
                is_test: false,
                name: name.into(),
                generics: vec![],
                params: vec![],
                ret_type: TypeExpr::I64,
                effects: vec![],
                pre_conds: vec![],
                post_conds: vec![],
                stmts: vec![
                    Stmt::Let { name: "x".into(), is_mut: false, ty: Some(TypeExpr::I64), value: Expr::Int(42) },
                    Stmt::Return(Some(Expr::Binary {
                        op: "+",
                        lhs: Box::new(Expr::Ident("x".into())),
                        rhs: Box::new(Expr::Int(10)),
                    })),
                ],
            }],
            ..Program::default()
        }
    };
    let mut emitter = LlvmEmitter::new(target, mode)
        .with_debug(debug_info)
        .with_ub_checks(check_ub)
        .with_release(release)
        .with_fp_contract_fast(fp_contract_fast);
    if let Some(file) = find_positional_file(args) {
        emitter = emitter.with_source_file(Path::new(file));
    }
    let t_cg = std::time::Instant::now();
    let ir = match emitter.emit_program_checked(&prog)
    {
        Ok(ir) => ir,
        Err(errs) => {
            for e in errs {
                eprintln!("error[E0099] (codegen): {}", e);
            }
            exit(1);
        }
    };
    pt.codegen_ms = t_cg.elapsed().as_secs_f64() * 1000.0;
    pt.ir_bytes = ir.len();
    pt.fns_emitted = ir.matches("\ndefine ").count() + usize::from(ir.starts_with("define "));
    fs::write(out_path, &ir).expect("failed to write LLVM IR");
    if profile_phases {
        pt.emit_stderr(t_total.elapsed().as_secs_f64() * 1000.0);
    }
    println!("[emit-ir] Wrote {} ({} bytes, target={})", out_path, ir.len(), target);
}

fn cmd_build(
    args: &[String],
    target: &str,
    target_cpu: Option<&str>,
    mode: CompileMode,
    release: bool,
    fp_contract_fast: bool,
    gui: bool,
    debug_info: bool,
    check_ub: bool,
    locked: bool,
    incremental: bool,
    ceiling_override: Option<&[String]>,
    profile_phases: bool,
) {
    let t_total = std::time::Instant::now();
    let mut pt = PhaseTimings::default();
    let Some(file) = find_positional_file(args) else {
        if let Some(manifest) = resolve_manifest_arg(args) {
            let out_ov = find_flag_value(args, "-o", "--out=").map(PathBuf::from);
            match pkg::build_package(&manifest, Some(target), release, debug_info, check_ub, locked, gui, out_ov.as_deref()) {
                Ok(bin) => println!("[build] OK: {}", bin.display()),
                Err(errs) => {
                    eprintln!("[build] FAILED:\n{}", serde_json::to_string_pretty(&errs).unwrap());
                    exit(1);
                }
            }
            return;
        }
        eprintln!("Usage: fef9c build <file.fef9> [-o <out>] [--mode=bare] [--target=<triple>] [--linker-script=<ld>] [--raw-bin=<img>] [--release] [--gui] [--debug] [--check-ub] [--locked]");
        exit(1);
    };
    let src_path = Path::new(file);
    let prog = match check_pipeline_timed(src_path, mode, locked, ceiling_override, &mut pt) {
        Ok(p) => p,
        Err(errs) => {
            eprintln!("[build] Check failed:\n{}", serde_json::to_string_pretty(&errs).unwrap());
            exit(1);
        }
    };
    let stem = src_path.file_stem().and_then(|s| s.to_str()).unwrap_or("out");
    let default_out = if mode == CompileMode::Bare {
        format!("{}.elf", stem)
    } else if target.contains("windows") {
        format!("{}.exe", stem)
    } else {
        stem.to_string()
    };
    let output_bin = PathBuf::from(find_flag_value(args, "-o", "--out=").unwrap_or(&default_out));
    let ir_path = output_bin.with_extension("ll");
    let linker_script = find_flag_value(args, "--linker-script", "--linker-script=").map(PathBuf::from);
    let raw_bin_out = find_flag_value(args, "--raw-bin", "--raw-bin=").map(PathBuf::from);
    let extra_libs = collect_libs(args);

    if incremental && linker_script.is_none() && raw_bin_out.is_none() {
        match build_incremental(&prog, src_path, &output_bin, target, mode, release, debug_info, check_ub, &extra_libs, gui) {
            Ok(rep) => {
                println!(
                    "[build] OK (incremental): {} (compiled={}, cached={})",
                    rep.output_bin.display(),
                    rep.compiled_modules.len(),
                    rep.cached_modules.len()
                );
                return;
            }
            Err(e) => {
                eprintln!("[build] FAILED (incremental): {}", e);
                exit(1);
            }
        }
    }

    let t_cg = std::time::Instant::now();
    let ir = match LlvmEmitter::new(target, mode)
        .with_debug(debug_info)
        .with_source_file(src_path)
        .with_ub_checks(check_ub)
        .with_release(release)
        .with_fp_contract_fast(fp_contract_fast)
        .emit_program_checked(&prog)
    {
        Ok(ir) => ir,
        Err(errs) => {
            for e in errs {
                eprintln!("error[E0099] (codegen): {}", e);
            }
            exit(1);
        }
    };
    pt.codegen_ms = t_cg.elapsed().as_secs_f64() * 1000.0;
    pt.ir_bytes = ir.len();
    pt.fns_emitted = ir.matches("\ndefine ").count() + usize::from(ir.starts_with("define "));
    fs::write(&ir_path, &ir).expect("failed to write intermediate .ll");

    let cfg = BuildConfig {
        ir_path,
        output_bin: output_bin.clone(),
        target_triple: target.into(),
        mode,
        release,
        linker_script,
        raw_bin_out: raw_bin_out.clone(),
        extra_libs,
        gui_subsystem: gui,
        debug_info,
    };
    if profile_phases {
        match build_native_timed(&cfg, target_cpu) {
            Ok(nt) => {
                pt.llvm_opt_ms = nt.llvm_opt_ms;
                pt.link_ms = nt.link_ms;
                pt.emit_stderr(t_total.elapsed().as_secs_f64() * 1000.0);
            }
            Err(e) => {
                eprintln!("[build] FAILED: {}", e);
                exit(1);
            }
        }
    } else if let Err(e) = build_native_with_cpu(&cfg, target_cpu) {
        eprintln!("[build] FAILED: {}", e);
        exit(1);
    }
    println!("[build] OK: {}", output_bin.display());
    if let Some(raw) = raw_bin_out {
        println!("[build] RAW: {}", raw.display());
    }
}

fn cmd_run(
    args: &[String],
    target: &str,
    target_cpu: Option<&str>,
    release: bool,
    fp_contract_fast: bool,
    gui: bool,
    debug_info: bool,
    check_ub: bool,
    locked: bool,
    ceiling_override: Option<&[String]>,
) {
    let Some(file) = find_positional_file(args) else {
        if let Some(manifest) = resolve_manifest_arg(args) {
            match pkg::build_package(&manifest, Some(target), release, debug_info, check_ub, locked, gui, None) {
                Ok(bin) => {
                    let status = Command::new(&bin).status().expect("failed to execute built package");
                    exit(status.code().unwrap_or(1));
                }
                Err(errs) => {
                    eprintln!("[run] FAILED:\n{}", serde_json::to_string_pretty(&errs).unwrap());
                    exit(1);
                }
            }
        }
        eprintln!("Usage: fef9c run <file.fef9> [--release]");
        exit(1);
    };
    let src_path = Path::new(file);
    let tmp_dir = env::temp_dir().join("fef9c_run");
    let _ = fs::create_dir_all(&tmp_dir);
    let stem = src_path.file_stem().and_then(|s| s.to_str()).unwrap_or("app");
    let out_exe = tmp_dir.join(if cfg!(windows) { format!("{}.exe", stem) } else { stem.to_string() });
    let ir_path = tmp_dir.join(format!("{}.ll", stem));

    let prog = match check_pipeline(src_path, CompileMode::Managed, locked, ceiling_override) {
        Ok(p) => p,
        Err(errs) => {
            eprintln!("[run] Check failed:\n{}", serde_json::to_string_pretty(&errs).unwrap());
            exit(1);
        }
    };
    let ir = match LlvmEmitter::new(target, CompileMode::Managed)
        .with_debug(debug_info)
        .with_source_file(src_path)
        .with_ub_checks(check_ub)
        .with_release(release)
        .with_fp_contract_fast(fp_contract_fast)
        .emit_program_checked(&prog)
    {
        Ok(ir) => ir,
        Err(errs) => {
            for e in errs {
                eprintln!("error[E0099] (codegen): {}", e);
            }
            exit(1);
        }
    };
    fs::write(&ir_path, &ir).expect("failed to write temp .ll");

    let cfg = BuildConfig {
        ir_path,
        output_bin: out_exe.clone(),
        target_triple: target.into(),
        mode: CompileMode::Managed,
        release,
        linker_script: None,
        raw_bin_out: None,
        extra_libs: collect_libs(args),
        gui_subsystem: gui,
        debug_info,
    };
    if let Err(e) = build_native_with_cpu(&cfg, target_cpu) {
        eprintln!("[run] Build failed: {}", e);
        exit(1);
    }
    let status = Command::new(&out_exe).status().expect("failed to run compiled binary");
    exit(status.code().unwrap_or(1));
}

fn cmd_test(
    check_ub: bool,
    _json: bool,
    locked: bool,
    fast: bool,
    with_lint: bool,
    lint_strict: bool,
    max_steps: usize,
    args: &[String],
) {
    let runner = TestRunner::new(check_ub);
    if let Some(file) = find_positional_file(args) {
        if with_lint {
            let raw_src = fs::read_to_string(file).unwrap_or_default();
            let (raw_prog, _) = parse_source(&raw_src);
            let rep = Linter::lint_file_full(&raw_prog, &raw_src, lint_strict);
            if !rep.ok {
                let raw_f: Vec<serde_json::Value> = rep.findings.iter().map(|f| serde_json::to_value(f).unwrap()).collect();
                let enriched = enrich_diagnostics(raw_f, file, &raw_src);
                println!("{}", serde_json::json!({
                    "schema_version": "1.0",
                    "ok": false,
                    "execution_mode": if fast { "fast_ast" } else { "native" },
                    "linker_invoked": false,
                    "lint_ok": false,
                    "lint_findings": enriched
                }));
                exit(1);
            }
        }
        let res = if fast {
            runner.run_file_tests_fast(Path::new(file), max_steps)
        } else {
            runner.run_file_tests(Path::new(file))
        };
        match res {
            Ok(report) => {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
                if !report.ok {
                    exit(1);
                }
            }
            Err(e) => {
                eprintln!("[test] FAILED: {}", e);
                exit(1);
            }
        }
        return;
    }
    if let Some(manifest) = resolve_manifest_arg(args) {
        match pkg::test_package(&manifest, check_ub, locked) {
            Ok(val) => {
                println!("{}", serde_json::to_string_pretty(&val).unwrap());
                if val.get("ok").and_then(|v| v.as_bool()) == Some(false) {
                    exit(1);
                }
            }
            Err(errs) => {
                eprintln!("[test] FAILED:\n{}", serde_json::to_string_pretty(&errs).unwrap());
                exit(1);
            }
        }
        return;
    }
    let filter = args.iter().find_map(|a| a.strip_prefix("--filter="));
    let report = runner.run_suite(filter);
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    if !report.ok {
        exit(1);
    }
}

fn cmd_pkg_init(args: &[String]) {
    let is_lib = args.iter().any(|a| a == "--lib");
    let dir = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if let Err(e) = pkg::cmd_init(&dir, is_lib) {
        eprintln!("[init] {} ({}): {}", e.code, e.stage, e.message);
        exit(1);
    }
    println!("[init] OK: {}", dir.join("fef9.toml").display());
}

fn cmd_pkg_new(args: &[String]) {
    let is_lib = args.iter().any(|a| a == "--lib");
    let Some(name) = find_positional_file(args) else {
        eprintln!("Usage: fef9c new <name> [--lib]");
        exit(1);
    };
    let parent = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    match pkg::cmd_new(&parent, name, is_lib) {
        Ok(dir) => println!("[new] OK: {}", dir.display()),
        Err(e) => {
            eprintln!("[new] {} ({}): {}", e.code, e.stage, e.message);
            exit(1);
        }
    }
}

fn cmd_pkg_add(args: &[String]) {
    let Some(name) = find_positional_file(args) else {
        eprintln!("Usage: fef9c add <name> [--version=<v>] [--path=<dir>] [--git=<url>] [--rev=<r>] [--max-effects=a,b]");
        exit(1);
    };
    let manifest = resolve_manifest_arg(args).unwrap_or_else(|| PathBuf::from("fef9.toml"));
    let spec = DepSpec {
        version: args.iter().find_map(|a| a.strip_prefix("--version=")).map(String::from),
        path: args.iter().find_map(|a| a.strip_prefix("--path=")).map(String::from),
        git: args.iter().find_map(|a| a.strip_prefix("--git=")).map(String::from),
        rev: args.iter().find_map(|a| a.strip_prefix("--rev=")).map(String::from),
        max_effects: args
            .iter()
            .find_map(|a| a.strip_prefix("--max-effects="))
            .map(|s| s.split(',').filter(|x| !x.is_empty()).map(|x| x.trim().to_string()).collect())
            .unwrap_or_default(),
    };
    if let Err(e) = pkg::cmd_add(&manifest, name, spec) {
        eprintln!("[add] {} ({}): {}", e.code, e.stage, e.message);
        exit(1);
    }
    println!("[add] OK: {} -> {}", name, manifest.display());
}

fn cmd_pkg_remove(args: &[String]) {
    let Some(name) = find_positional_file(args) else {
        eprintln!("Usage: fef9c remove <name>");
        exit(1);
    };
    let manifest = resolve_manifest_arg(args).unwrap_or_else(|| PathBuf::from("fef9.toml"));
    if let Err(e) = pkg::cmd_remove(&manifest, name) {
        eprintln!("[remove] {} ({}): {}", e.code, e.stage, e.message);
        exit(1);
    }
    println!("[remove] OK: removed {}", name);
}

fn cmd_pkg_update(args: &[String]) {
    let manifest = resolve_manifest_arg(args).unwrap_or_else(|| PathBuf::from("fef9.toml"));
    match pkg::cmd_update(&manifest) {
        Ok(lf) => println!("[update] OK: pinned {} package(s) in fef9.lock.json", lf.packages.len()),
        Err(e) => {
            eprintln!("[update] {} ({}): {}", e.code, e.stage, e.message);
            exit(1);
        }
    }
}

fn cmd_pkg_fetch(args: &[String]) {
    let manifest = resolve_manifest_arg(args).unwrap_or_else(|| PathBuf::from("fef9.toml"));
    match pkg::cmd_fetch(&manifest) {
        Ok(ws) => println!("[fetch] OK: resolved {} package(s)", ws.packages.len()),
        Err(e) => {
            eprintln!("[fetch] {} ({}): {}", e.code, e.stage, e.message);
            exit(1);
        }
    }
}

fn cmd_pkg_vendor(args: &[String]) {
    let manifest = resolve_manifest_arg(args).unwrap_or_else(|| PathBuf::from("fef9.toml"));
    let vdir = args
        .iter()
        .find_map(|a| a.strip_prefix("--vendor-dir="))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("vendor"));
    match pkg::cmd_vendor(&manifest, &vdir) {
        Ok(n) => println!("[vendor] OK: vendored {} package(s) into {}", n, vdir.display()),
        Err(e) => {
            eprintln!("[vendor] {} ({}): {}", e.code, e.stage, e.message);
            exit(1);
        }
    }
}

fn cmd_pkg_doc(args: &[String]) {
    let manifest = resolve_manifest_arg(args).unwrap_or_else(|| PathBuf::from("fef9.toml"));
    match pkg::cmd_doc(&manifest) {
        Ok(dir) => println!("[doc] OK: {}", dir.display()),
        Err(e) => {
            eprintln!("[doc] {} ({}): {}", e.code, e.stage, e.message);
            exit(1);
        }
    }
}

fn cmd_pkg_publish(args: &[String]) {
    let manifest = resolve_manifest_arg(args).unwrap_or_else(|| PathBuf::from("fef9.toml"));
    let reg = args
        .iter()
        .find_map(|a| a.strip_prefix("--registry="))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("registry"));
    match pkg::cmd_publish(&manifest, &reg) {
        Ok(sha) => println!("[publish] OK: sha256={} -> {}", sha, reg.display()),
        Err(e) => {
            eprintln!("[publish] {} ({}): {}", e.code, e.stage, e.message);
            exit(1);
        }
    }
}

fn cmd_lock(args: &[String]) {
    let Some(file) = find_positional_file(args) else {
        eprintln!("Usage: fef9c lock <file.fef9> [-o fef9.lock.json]");
        exit(1);
    };
    let (prog, _) = match parse_file(Path::new(file)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[lock] FAILED: {}", e);
            exit(1);
        }
    };
    let lf = match Lockfile::from_files(&prog.source_files) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[lock] FAILED: {}", e);
            exit(1);
        }
    };
    let out_json = lf.to_json();
    if let Some(out_path) = find_flag_value(args, "-o", "--out=") {
        fs::write(out_path, &out_json).expect("failed to write lockfile");
        println!("[lock] Wrote {}", out_path);
    } else {
        println!("{}", out_json);
    }
}

fn cmd_simd_matmul(target: &str) {
    let mat_ty = TensorType { rows: 64, cols: 64, layout: Layout::ColMajor, align_bytes: 64 };
    let op = TensorOp::MatMul {
        a_name: "a".into(), a_ty: mat_ty,
        b_name: "b".into(), b_ty: mat_ty,
        out_name: "out".into(), out_ty: mat_ty,
    };
    let mut lowerer = TensorSimdLowerer::new(target, 4);
    lowerer.lower_matmul("fef9_gemm_64x64", &op);
    let ir = lowerer.finish();
    fs::write("gemm.ll", &ir).expect("failed to write gemm.ll");
    println!("[simd-matmul] Wrote gemm.ll ({} bytes)", ir.len());
}

fn cmd_c_abi(target: &str) {
    let mut emitter = CAbiEmitter::new(target);
    emitter.emit_extern_import(&ExternFn {
        name: "puts".into(),
        link_name: None,
        params: vec![("s".into(), AbiType::Ptr { is_mut: false, inner: Box::new(AbiType::U8) })],
        ret: AbiType::I32,
        is_variadic: false,
    });
    emitter.emit_export_header(&ExportedFn {
        name: "fef9_add".into(),
        params: vec![("a".into(), AbiType::I64), ("b".into(), AbiType::I64)],
        ret: AbiType::I64,
    });
    println!("[c-abi]\n{}", emitter.finish());
}

fn cmd_layout() {
    let fields = vec![
        StructField { name: "enable".into(), ty: FieldType::parse("u1").unwrap() },
        StructField { name: "mode".into(), ty: FieldType::parse("u3").unwrap() },
        StructField { name: "prescale".into(), ty: FieldType::parse("u4").unwrap() },
        StructField { name: "reserved".into(), ty: FieldType::parse("u8").unwrap() },
    ];
    let layout = compute_struct_layout("ControlReg", StructRepr::Packed, &fields);
    print!("[layout]\n{}", emit_llvm_struct(&layout));
    if let Some(getter) = emit_packed_getter(&layout, "mode") {
        println!("{}", getter);
    }
}

fn cmd_comptime() {
    let mut eval = ComptimeEvaluator::new(10_000);
    eval.register_fn(ComptimeFn {
        name: "square".into(),
        params: vec!["n".into()],
        effects: vec!["pure".into(), "no_alloc".into()],
        body: vec![ComptimeStmt::Return(Some(ComptimeExpr::Binary {
            op: "*",
            lhs: Box::new(ComptimeExpr::Var("n".into())),
            rhs: Box::new(ComptimeExpr::Var("n".into())),
        }))],
    });
    match eval.eval_entry("square", vec![ConstValue::Int(12)]) {
        Ok(val) => println!("[comptime] Folded LLVM constant: {}", val.to_llvm_literal()),
        Err(err) => println!("{}", serde_json::to_string_pretty(&err).unwrap()),
    }
}

fn cmd_reflect() {
    let mut registry = TypeRegistry::new();
    registry.register(TypeInfo {
        name: "Note".into(),
        kind: "struct",
        size_bytes: 56,
        align_bytes: 8,
        attrs: vec!["json".into()],
        fields: vec![
            FieldInfo { name: "id".into(), type_name: "u64".into(), is_pub: true, attrs: vec![] },
            FieldInfo { name: "title".into(), type_name: "String".into(), is_pub: true, attrs: vec![] },
            FieldInfo { name: "internal_flag".into(), type_name: "bool".into(), is_pub: false, attrs: vec!["skip_json".into()] },
        ],
    });
    let generated = registry.derive_json_serializer("Note").unwrap();
    println!("[reflect]\n{}", generated);
}

fn cmd_check_ub() {
    let mut miri = UbVerifier::new();
    let buf = miri.alloc(16, 8);
    miri.write(buf, &[0xDE, 0xAD, 0xBE, 0xEF]).unwrap();
    let _ = miri.read(buf, 4).unwrap();
    if let Err(diag) = miri.read(buf, 8) {
        println!("{}", serde_json::to_string_pretty(&diag).unwrap());
    }
    let mut miri2 = UbVerifierV2::new();
    let matrix = miri2.alloc(64, 64);
    let _a = miri2.acquire_borrow(matrix, 32, BorrowKind::Exclusive).unwrap();
    let overlap = Provenance { alloc_id: matrix.alloc_id, offset: 16 };
    if let Err(diag) = miri2.acquire_borrow(overlap, 32, BorrowKind::Exclusive) {
        println!("{}", serde_json::to_string_pretty(&diag).unwrap());
    }
    if let Err(diag) = miri2.check_aligned_mmio_read(0xB8002, 4, 4) {
        println!("{}", serde_json::to_string_pretty(&diag).unwrap());
    }
}

fn cmd_debuginfo(mode: CompileMode) {
    let format = if mode == CompileMode::Bare { DebugFormat::Dwarf } else { DebugFormat::CodeView };
    let mut dbg = DebugInfoBuilder::new("main.fef9", ".", format);
    let sub = dbg.create_subprogram("compute", 3, 0);
    let _loc = dbg.create_location(4, 5, sub);
    let _var = dbg.create_local_var("x", 4, sub);
    println!("[debuginfo]{}", dbg.emit_trailer());
}

fn sample_fmt_program() -> FmtProgram {
    FmtProgram {
        module_path: vec!["kernel".into(), "math".into()],
        functions: vec![FmtFn {
            is_pub: true,
            is_pure: true,
            is_async: false,
            name: "ComputeSum".into(),
            params: vec![("a".into(), "i64".into()), ("b".into(), "i64".into())],
            ret_type: Some("i64".into()),
            effects: vec![],
            stmts: vec![FmtStmt::Return(Some(FmtExpr::Binary {
                op: "+",
                lhs: Box::new(FmtExpr::Ident("a".into())),
                rhs: Box::new(FmtExpr::Ident("b".into())),
            }))],
        }],
    }
}

fn cmd_fmt(args: &[String], json: bool, check: bool, write: bool) {
    let Some(file) = find_positional_file(args) else {
        println!("[fmt]\n{}", Formatter::format_program(&sample_fmt_program()));
        return;
    };
    let raw = match fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            if json {
                println!("{}", serde_json::json!({ "schema_version": "1.0", "ok": false, "file": file, "error": e.to_string() }));
            } else {
                eprintln!("[fmt] Failed to read `{}`: {}", file, e);
            }
            exit(1);
        }
    };
    let (prog, diags) = parse_source(&raw);
    if let Some(err) = diags.iter().find(|d| d.severity == "error") {
        if json {
            let errs = enrich_diagnostics(vec![serde_json::to_value(err).unwrap()], file, &raw);
            println!("{}", serde_json::json!({ "schema_version": "1.0", "ok": false, "file": file, "errors": errs }));
        } else {
            eprintln!("[fmt] Parse error in `{}`: [{}] {}", file, err.code, err.message);
        }
        exit(1);
    }
    let formatted = Formatter::format_ast(&prog);
    let raw_lf = raw.replace("\r\n", "\n");
    let is_formatted = raw_lf == formatted;

    if check {
        if is_formatted {
            if json {
                println!("{}", serde_json::json!({
                    "schema_version": "1.0", "ok": true, "file": file, "formatted": true, "fix": null
                }));
            } else {
                println!("[fmt] OK: {} is canonically formatted", file);
            }
        } else {
            if json {
                let span = byte_range_to_span(file, &raw, 0, raw.len());
                println!("{}", serde_json::json!({
                    "schema_version": "1.0",
                    "ok": false,
                    "file": file,
                    "formatted": false,
                    "fix": {
                        "file": file,
                        "start_byte": 0,
                        "end_byte": raw.len(),
                        "line": span.line,
                        "col": span.col,
                        "end_line": span.end_line,
                        "end_col": span.end_col,
                        "old_text": raw,
                        "replacement": formatted,
                        "applicability": "machine-applicable",
                        "summary": format!("Format `{}` canonically with `fef9c fmt --write`", file)
                    }
                }));
            } else {
                eprintln!("[fmt] DIFF: {} is not canonically formatted (run `fef9c fmt --write {}`)", file, file);
            }
            exit(1);
        }
    } else if write {
        if let Err(e) = fs::write(file, &formatted) {
            eprintln!("[fmt] Failed to write `{}`: {}", file, e);
            exit(1);
        }
        if json {
            println!("{}", serde_json::json!({
                "schema_version": "1.0", "ok": true, "file": file, "changed": !is_formatted
            }));
        } else {
            println!("[fmt] {} {}", if is_formatted { "UNCHANGED:" } else { "FORMATTED:" }, file);
        }
    } else {
        print!("{}", formatted);
    }
}

fn cmd_lint(args: &[String], json: bool, strict: bool) {
    let file_opt = find_positional_file(args);
    let src = file_opt
        .and_then(|f| fs::read_to_string(f).ok())
        .unwrap_or_default();
    let report = if let Some(_file) = file_opt {
        let (prog, _) = parse_source(&src);
        Linter::lint_file_full(&prog, &src, strict)
    } else {
        let mut r = Linter::lint_program(&sample_fmt_program());
        if strict {
            r.ok = r.findings.is_empty();
        }
        r
    };
    if json {
        let file = file_opt.unwrap_or("<sample>");
        let raw_findings: Vec<serde_json::Value> = report
            .findings
            .iter()
            .map(|f| serde_json::to_value(f).unwrap())
            .collect();
        let enriched = enrich_diagnostics(raw_findings, file, &src);
        println!(
            "{}",
            serde_json::json!({
                "schema_version": "1.0",
                "tool": report.tool,
                "strict": strict,
                "ok": report.ok,
                "file": file,
                "findings": enriched
            })
        );
    } else {
        println!("[lint]\n{}", serde_json::to_string_pretty(&report).unwrap());
    }
    if !report.ok {
        exit(1);
    }
}
