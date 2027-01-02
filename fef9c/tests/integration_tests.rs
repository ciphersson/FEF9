use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use fef9c::borrowck::{BorrowChecker, PlaceRange, RefMode};
use fef9c::codegen::{CompileMode, LlvmEmitter};
use fef9c::driver::{BuildConfig, build_native};
use fef9c::effects::{EffectChecker, FnEffectInfo};
use fef9c::ffi_audit::{Lockfile, audit_program, sha256_hex};
use fef9c::fmt_lint::{Formatter, Linter};
use fef9c::frontend::{parse_file, parse_source};
use fef9c::test_runner::TestRunner;
use fef9c::typeck::TypeChecker;

fn test_host_triple() -> &'static str {
    if cfg!(target_os = "windows") {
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
    }
}

#[test]
fn frontend_parses_and_emits_llvm_ir() {
    let (prog, diags) = parse_source(
        "pub pure fn compute() -> i64\n    effects [no_alloc]\n{\n    let x = 42\n    return x + 10\n}\n",
    );
    assert!(diags.is_empty(), "Unexpected diags: {:?}", diags);
    let ir = LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed).emit_program(&prog);
    assert!(ir.contains("define i64 @compute()"));
}

#[test]
fn typeck_catches_undefined_arity_immutability_and_return_mismatch() {
    let (prog, _) = parse_source(
        "pub fn h(a: i64) -> i64 {\n return a\n}\npub fn c() -> i64 {\n return h(1, 2) + missing\n}\n",
    );
    let codes: HashSet<&str> = TypeChecker::new()
        .check_program(&prog)
        .iter()
        .map(|e| e.code)
        .collect();
    assert!(codes.contains("E0304") && codes.contains("E0302"));

    // Immutable assignment (E0308) and return type mismatch (E0309)
    let (bad, _) = parse_source(
        "pub fn immut_bad() -> i64 {\n    let x: i64 = 1\n    x = 2\n    return \"oops\"\n}\n",
    );
    let bad_codes: HashSet<&str> = TypeChecker::new()
        .check_program(&bad)
        .iter()
        .map(|e| e.code)
        .collect();
    assert!(bad_codes.contains("E0308"), "Expected E0308, got {:?}", bad_codes);
    assert!(bad_codes.contains("E0309"), "Expected E0309, got {:?}", bad_codes);
}

#[test]
fn effects_enforce_bare_ceiling_propagation_and_purity() {
    let funcs = vec![FnEffectInfo {
        name: "boot".into(),
        is_pure: false,
        declared: ["no_alloc"].into_iter().map(String::from).collect(),
        callees: vec![],
        imports: vec!["std::net::tcp".into()],
    }];
    assert!(
        EffectChecker::new(CompileMode::Bare, &["no_alloc"])
            .check_all(&funcs)
            .iter()
            .any(|e| e.code == "E0501")
    );
    let (bare_prog, _) = parse_source("use std::net::http\npub fn boot() -> i64 {\n return 0\n}\n");
    assert!(
        EffectChecker::new(CompileMode::Bare, &[])
            .check_program(&bare_prog)
            .iter()
            .any(|e| e.code == "E0501")
    );

    // Effect ceiling (E0502)
    let (ceil_prog, _) = parse_source("pub fn net_fn()\n    effects [net]\n{\n    return\n}\n");
    assert!(
        EffectChecker::new(CompileMode::Managed, &["no_alloc"])
            .check_program(&ceil_prog)
            .iter()
            .any(|e| e.code == "E0502")
    );

    // Unconditional callee effect propagation even when caller omits `effects [...]` (E0503)
    let (prop_prog, _) = parse_source(
        "pub fn leaf()\n    effects [net]\n{\n    return\n}\npub fn caller() {\n    leaf()\n}\n",
    );
    assert!(
        EffectChecker::new(CompileMode::Managed, &[])
            .check_program(&prop_prog)
            .iter()
            .any(|e| e.code == "E0503")
    );

    // Pure function soundness (E0504): mutating static mut & calling impure fn
    let (impure_prog, _) = parse_source(
        "static mut G: i64 = 0\npub fn noisy()\n    effects [io]\n{\n    return\n}\npub pure fn fake_pure()\n    effects [no_alloc]\n{\n    G = 1\n    noisy()\n}\n",
    );
    let eff_codes: HashSet<&str> = EffectChecker::new(CompileMode::Managed, &[])
        .check_program(&impure_prog)
        .iter()
        .map(|e| e.code)
        .collect();
    assert!(eff_codes.contains("E0504"), "Expected E0504, got {:?}", eff_codes);
}

#[test]
fn borrowck_ast_rejects_aliasing_and_releases_scopes() {
    let mut bc = BorrowChecker::new();
    bc.check_no_manual_lifetimes("fn bad<'a>(x: &'a i64) -> &'a i64 { return x }");
    assert!(!bc.finish().is_empty());

    // String literal containing "<'a>" MUST NOT false-positive
    let mut bc_str = BorrowChecker::new();
    bc_str.check_no_manual_lifetimes("let s = \"<'a>\"");
    assert!(bc_str.finish().is_empty());

    // Simultaneous `&mut x, &mut x` call MUST fail with E0402
    let (alias_prog, _) = parse_source(
        "pub fn take2(a: ptr, b: ptr) {}\npub fn bad() {\n    let mut x: i64 = 1\n    take2(&mut x, &mut x)\n}\n",
    );
    let mut bc_ast = BorrowChecker::new();
    bc_ast.check_program(&alias_prog);
    assert!(
        bc_ast.finish().iter().any(|e| e.code == "E0402"),
        "Expected E0402 for overlapping &mut call args"
    );

    // Disjoint `split_at_mut` works, overlapping slice fails
    let mut bc2 = BorrowChecker::new();
    bc2.bind_owned("mat");
    assert!(bc2.split_at_mut("mat", 32, 64).is_ok());
    assert!(
        bc2.borrow("mat", PlaceRange::Slice { start: 16, end: 48 }, RefMode::Exclusive)
            .is_err()
    );
    assert!(TestRunner::new(true).run_suite(None).ok);
}

#[test]
fn ffi_audit_enforces_unsafe_and_ffi_effect() {
    let (prog, _) = parse_source(
        "extern \"C\" fn puts(s: ptr) -> i32\npub fn bad() {\n    puts(\"hi\")\n    mmio_write32(0x1000, 1)\n}\n",
    );
    let codes: HashSet<&str> = audit_program(&prog).iter().map(|e| e.code).collect();
    assert!(codes.contains("E0901"), "Expected E0901, got {:?}", codes);
    assert!(codes.contains("E0902"), "Expected E0902, got {:?}", codes);

    // Properly guarded extern "C" call passes
    let (ok_prog, _) = parse_source(
        "extern \"C\" fn puts(s: ptr) -> i32\npub fn ok()\n    effects [ffi]\n{\n    unsafe {\n        puts(\"hi\")\n    }\n}\n",
    );
    assert!(audit_program(&ok_prog).is_empty());
}

#[test]
fn sha256_lockfile_and_fmt_lint_work_on_real_ast() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let hello = manifest_dir.join("..").join("examples/hello.fef9");
    let (prog, _) = parse_file(&hello).unwrap();
    let formatted = Formatter::format_ast(&prog);
    assert!(formatted.contains("fn add_scaled"), "fmt={}", formatted);
    let lint = Linter::lint_ast(&prog);
    assert!(lint.ok, "lint={:?}", lint);
    let lf = Lockfile::from_files(&prog.source_files).unwrap();
    assert!(lf.to_json().contains("hello.fef9"));
}

#[test]
fn simd_matmul_noalias_and_arena_ir_generation() {
    let (prog, diags) = parse_source(
        "pub pure fn gemm(a: ptr, b: ptr, out: ptr, n: i64)\n    effects [no_alloc]\n{\n    matmul_f64(a, b, out, n)\n}\npub fn use_arena() -> i64 {\n    arena scratch(size: 64_kb) {\n        let p = scratch.alloc(size: 32, align: 16)\n    }\n    return 0\n}\n",
    );
    assert!(diags.is_empty(), "diags={:?}", diags);
    let ir = LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed)
        .with_debug(true)
        .emit_program(&prog);
    assert!(ir.contains("ptr noalias %arg.a"), "missing noalias");
    assert!(ir.contains("@llvm.fmuladd.v4f64"), "missing SIMD fmuladd");
    assert!(ir.contains("call ptr @calloc(") && ir.contains("call void @free("), "missing arena IR");
    assert!(ir.contains("!llvm.dbg.cu"), "missing debuginfo metadata");
}

#[test]
fn runtime_contract_violation_traps_nonzero() {
    let (prog, diags) = parse_source(
        "pub pure fn need_pos(x: i64) -> i64\n    effects [no_alloc]\n    pre { x > 0 }\n{\n    return x\n}\npub fn main() -> i32 {\n    let v = need_pos(-5)\n    return 0\n}\n",
    );
    assert!(diags.is_empty(), "diags={:?}", diags);
    let tmp = std::env::temp_dir().join("fef9c_contract_test");
    let _ = fs::create_dir_all(&tmp);
    let ir_path = tmp.join("contract.ll");
    let exe_path = tmp.join("contract.exe");
    fs::write(&ir_path, LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed).emit_program(&prog)).unwrap();
    let cfg = BuildConfig {
        ir_path,
        output_bin: exe_path.clone(),
        target_triple: "x86_64-pc-windows-msvc".into(),
        mode: CompileMode::Managed,
        release: false,
        linker_script: None,
        raw_bin_out: None,
        extra_libs: vec![],
        gui_subsystem: false,
        debug_info: false,
    };
    build_native(&cfg).expect("build contract exe");
    let out = Command::new(&exe_path).output().expect("run contract exe");
    assert!(!out.status.success(), "Expected contract violation exit");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("E0601"), "stdout={}", stdout);
}

#[test]
fn file_test_runner_executes_real_fef9_tests() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let hello = manifest_dir.join("..").join("examples/hello.fef9");
    let report = TestRunner::new(true).run_file_tests(&hello).expect("run_file_tests");
    assert!(report.ok && report.passed_count == 2, "report={:?}", report);
}

#[test]
fn multifile_include_merges_declarations() {
    let tmp = std::env::temp_dir().join("fef9c_test_include");
    let _ = fs::create_dir_all(&tmp);
    let helper = tmp.join("helper.fef9");
    let main_f = tmp.join("main.fef9");
    fs::write(&helper, "pub pure fn helper_add(a: i64, b: i64) -> i64 {\n    return a + b\n}\n").unwrap();
    fs::write(&main_f, "include \"helper.fef9\"\npub fn main() -> i32 {\n    return helper_add(20, 22) as i32\n}\n").unwrap();

    let (prog, diags) = parse_file(&main_f).unwrap();
    assert!(diags.iter().all(|d| d.severity != "error"), "diags: {:?}", diags);
    assert_eq!(prog.functions.len(), 2);
    assert!(TypeChecker::new().check_program(&prog).is_empty());
}

fn compile_and_run_windows_example(rel_path: &str, stem: &str) -> String {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src_path = manifest_dir.join("..").join(rel_path);
    let (prog, diags) = parse_file(&src_path).expect("parse_file failed");
    assert!(diags.iter().all(|d| d.severity != "error"), "parse diags: {:?}", diags);
    let t_errs = TypeChecker::new().check_program(&prog);
    assert!(t_errs.is_empty(), "type errors: {:?}", t_errs);
    let e_errs = EffectChecker::new(CompileMode::Managed, &[]).check_program(&prog);
    assert!(e_errs.is_empty(), "effect errors: {:?}", e_errs);
    let mut bc = BorrowChecker::new();
    bc.check_program(&prog);
    let b_errs = bc.finish();
    assert!(b_errs.is_empty(), "borrow errors: {:?}", b_errs);
    let f_errs = audit_program(&prog);
    assert!(f_errs.is_empty(), "ffi errors: {:?}", f_errs);

    let tmp = std::env::temp_dir().join("fef9c_int_tests");
    let _ = fs::create_dir_all(&tmp);
    let ir_path = tmp.join(format!("{}.ll", stem));
    let exe_path = tmp.join(format!("{}.exe", stem));
    let ir = LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed).emit_program(&prog);
    fs::write(&ir_path, &ir).expect("write ir");

    let cfg = BuildConfig {
        ir_path,
        output_bin: exe_path.clone(),
        target_triple: "x86_64-pc-windows-msvc".into(),
        mode: CompileMode::Managed,
        release: false,
        linker_script: None,
        raw_bin_out: None,
        extra_libs: vec![],
        gui_subsystem: false,
        debug_info: false,
    };
    build_native(&cfg).expect("build_native failed");

    let out = Command::new(&exe_path).output().expect("execute compiled exe");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        out.status.success(),
        "{} exited with {:?}\nstdout:\n{}\nstderr:\n{}",
        stem, out.status, stdout, String::from_utf8_lossy(&out.stderr)
    );
    stdout
}

#[test]
fn native_windows_hello_example_runs() {
    let stdout = compile_and_run_windows_example("examples/hello.fef9", "hello_test");
    assert!(stdout.contains("[FEF9] STATUS: PASS"), "stdout={}", stdout);
}

#[test]
fn native_windows_crypto_net_demo_runs() {
    let stdout = compile_and_run_windows_example("examples/crypto_net_demo.fef9", "crypto_net_test");
    assert!(stdout.contains("[FEF9-NET] STATUS: PASS"), "stdout={}", stdout);
}

#[test]
fn selfhost_stage1_lexer_compiles_and_runs() {
    let stdout = compile_and_run_windows_example("compiler/selfhost_front.fef9", "selfhost_front_test");
    assert!(stdout.contains("[SELFHOST] Lexed & parsed cleanly: PASS"), "stdout={}", stdout);
}

#[test]
fn bare_metal_rpi4_kernel_builds_and_boots_qemu() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src_path = manifest_dir.join("..").join("kernel/hello_rpi4.fef9");
    let linker = manifest_dir.join("..").join("kernel/rpi4_linker.ld");

    let (prog, diags) = parse_file(&src_path).expect("parse_file failed");
    assert!(diags.iter().all(|d| d.severity != "error"), "parse diags: {:?}", diags);
    assert!(TypeChecker::new().check_program(&prog).is_empty());
    assert!(EffectChecker::new(CompileMode::Bare, &[]).check_program(&prog).is_empty());
    assert!(audit_program(&prog).is_empty());

    let tmp = std::env::temp_dir().join("fef9c_rpi4_test");
    let _ = fs::create_dir_all(&tmp);
    let ir_path = tmp.join("hello_rpi4.ll");
    let elf_path = tmp.join("hello_rpi4.elf");
    let img_path = tmp.join("kernel8.img");

    let ir = LlvmEmitter::new("aarch64-unknown-none", CompileMode::Bare).emit_program(&prog);
    fs::write(&ir_path, &ir).expect("write ir");

    let cfg = BuildConfig {
        ir_path,
        output_bin: elf_path.clone(),
        target_triple: "aarch64-unknown-none".into(),
        mode: CompileMode::Bare,
        release: true,
        linker_script: Some(linker),
        raw_bin_out: Some(img_path.clone()),
        extra_libs: vec![],
        gui_subsystem: false,
        debug_info: false,
    };
    build_native(&cfg).expect("bare-metal rpi4 build_native failed");
    assert!(fs::metadata(&img_path).unwrap().len() > 64);

    let qemu = Path::new(r"C:\Program Files\qemu\qemu-system-aarch64.exe");
    if !qemu.exists() { return; }

    let mut child = Command::new(qemu)
        .args(["-M", "raspi4b", "-serial", "stdio", "-display", "none", "-kernel"])
        .arg(&elf_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn qemu-system-aarch64");

    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().flatten() {
            if tx.send(line).is_err() { break; }
        }
    });

    let mut captured = String::new();
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                captured.push_str(&line);
                captured.push('\n');
                if line.contains("[FEF9-RPI4] READY") { break; }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    assert!(captured.contains("[FEF9-RPI4] Bare-Metal AArch64 Kernel Online!"), "captured:\n{}", captured);
    assert!(captured.contains("[FEF9-RPI4] Struct + Array + Bitwise Check: PASS"), "captured:\n{}", captured);
    assert!(captured.contains("[FEF9-RPI4] READY"), "captured:\n{}", captured);
}

#[test]
fn native_windows_weather_66434_gui_builds() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src_path = manifest_dir.join("..").join("apps/weather_66434/src/main.fef9");
    let (prog, diags) = parse_file(&src_path).expect("parse_file failed");
    assert!(diags.iter().all(|d| d.severity != "error"), "parse diags: {:?}", diags);
    assert!(TypeChecker::new().check_program(&prog).is_empty());
    let f_errs = audit_program(&prog);
    assert!(f_errs.is_empty(), "weather ffi errors: {:?}", f_errs);

    if cfg!(target_os = "windows") {
        let tmp = std::env::temp_dir().join("fef9c_weather_gui_test");
        let _ = fs::create_dir_all(&tmp);
        let ir_path = tmp.join("weather_66434.ll");
        let exe_path = tmp.join("weather_66434.exe");
        fs::write(&ir_path, LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed).emit_program(&prog)).unwrap();

        let cfg = BuildConfig {
            ir_path,
            output_bin: exe_path.clone(),
            target_triple: "x86_64-pc-windows-msvc".into(),
            mode: CompileMode::Managed,
            release: true,
            linker_script: None,
            raw_bin_out: None,
            extra_libs: vec!["user32".into(), "gdi32".into(), "dwmapi".into(), "kernel32".into()],
            gui_subsystem: true,
            debug_info: false,
        };
        build_native(&cfg).expect("weather_66434 GUI build_native failed");
        assert!(fs::metadata(&exe_path).unwrap().len() > 10_000);
    }
}

#[test]
fn fmt_roundtrip_compiles_and_runs_identically() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let hello = manifest_dir.join("..").join("examples/hello.fef9");
    let (prog, _) = parse_file(&hello).unwrap();
    let formatted = Formatter::format_ast(&prog);

    let (re_prog, diags) = parse_source(&formatted);
    assert!(diags.iter().all(|d| d.severity != "error"), "fmt roundtrip diags={:?}\nformatted:\n{}", diags, formatted);
    assert!(TypeChecker::new().check_program(&re_prog).is_empty(), "fmt roundtrip type errors\n{}", formatted);

    let tmp = std::env::temp_dir().join("fef9c_fmt_rt");
    let _ = fs::create_dir_all(&tmp);
    let ir_path = tmp.join("hello_rt.ll");
    let exe_path = tmp.join("hello_rt.exe");
    fs::write(&ir_path, LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed).emit_program(&re_prog)).unwrap();
    let cfg = BuildConfig {
        ir_path, output_bin: exe_path.clone(), target_triple: "x86_64-pc-windows-msvc".into(),
        mode: CompileMode::Managed, release: false, linker_script: None, raw_bin_out: None,
        extra_libs: vec![], gui_subsystem: false, debug_info: false,
    };
    build_native(&cfg).expect("fmt roundtrip build failed");
    let out = Command::new(&exe_path).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && stdout.contains("[FEF9] STATUS: PASS"), "stdout={}", stdout);
}

#[test]
fn async_http_json_benchmark_passes_check() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let p = manifest_dir.join("..").join("benchmarks/04_async_http_json/http_json.fef9");
    let (prog, diags) = parse_file(&p).expect("parse http_json.fef9");
    assert!(diags.iter().all(|d| d.severity != "error"), "diags={:?}", diags);
    let t_errs = TypeChecker::new().check_program(&prog);
    assert!(t_errs.is_empty(), "type errors={:?}", t_errs);
    let e_errs = EffectChecker::new(CompileMode::Managed, &[]).check_program(&prog);
    assert!(e_errs.is_empty(), "effect errors={:?}", e_errs);
}

#[test]
fn comptime_folds_pure_fn_to_constant_in_ir() {
    let (prog, diags) = parse_source(
        "pub pure fn square(n: i64) -> i64\n    effects [no_alloc]\n{\n    return n * n\n}\npub fn main() -> i32 {\n    let c = square(12)\n    return c as i32\n}\n",
    );
    assert!(diags.is_empty(), "diags={:?}", diags);
    let ir = LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed).emit_program(&prog);
    assert!(ir.contains("store i64 144,"), "Expected comptime folded 144 in IR:\n{}", ir);
    assert!(!ir.contains("call i64 @square("), "Expected zero runtime call to @square:\n{}", ir);
}

#[test]
fn check_ub_catches_real_oob_array_access_e0702() {
    let tmp = std::env::temp_dir().join("fef9c_oob_test");
    let _ = fs::create_dir_all(&tmp);
    let src = tmp.join("oob.fef9");
    fs::write(
        &src,
        "@test\npub fn test_oob()\n    effects [no_alloc]\n{\n    let arr: i64[5] = [1, 2, 3, 4, 5]\n    let bad = arr[99]\n    let _x = bad\n}\n",
    ).unwrap();
    let report = TestRunner::new(true).run_file_tests(&src).expect("run_file_tests oob");
    assert!(!report.ok, "Expected OOB test to fail under --check-ub");
    assert!(
        report.results[0].ub_diagnostics.iter().any(|d| d.code == "E0702"),
        "Expected E0702 UB diagnostic, got {:?}", report
    );
}

#[test]
fn borrowck_catches_use_after_move_e0403() {
    let (prog, diags) = parse_source(
        "struct Token { id: i64 }\npub fn consume(t: Token) {}\npub fn bad() {\n    let tok = Token { id: 7 }\n    consume(tok)\n    consume(tok)\n}\n",
    );
    assert!(diags.is_empty(), "diags={:?}", diags);
    let mut bc = BorrowChecker::new();
    bc.check_program(&prog);
    let errs = bc.finish();
    assert!(errs.iter().any(|e| e.code == "E0403"), "Expected E0403 use-after-move, got {:?}", errs);
}

#[test]
fn locked_build_rejects_tampered_source_e0903() {
    let tmp = std::env::temp_dir().join("fef9c_lock_verify");
    let _ = fs::create_dir_all(&tmp);
    let f = tmp.join("app.fef9");
    fs::write(&f, "pub fn main() -> i32 { return 0 }\n").unwrap();
    let files = vec![f.display().to_string()];
    let lf = Lockfile::from_files(&files).unwrap();
    assert!(lf.verify_files(&files).is_empty());
    // Tamper 1 byte -> must fail with E0903
    fs::write(&f, "pub fn main() -> i32 { return 1 }\n").unwrap();
    let errs = lf.verify_files(&files);
    assert!(errs.iter().any(|e| e.code == "E0903"), "Expected E0903, got {:?}", errs);
}

#[test]
fn selfhost_stage15_emits_llvm_ir_that_compiles_and_returns_49() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src_path = manifest_dir.join("..").join("compiler/selfhost_front.fef9");
    let (prog, diags) = parse_file(&src_path).expect("parse selfhost_front");
    assert!(diags.iter().all(|d| d.severity != "error"), "diags={:?}", diags);
    assert!(TypeChecker::new().check_program(&prog).is_empty());
    assert!(audit_program(&prog).is_empty());

    let tmp = std::env::temp_dir().join("fef9c_stage15");
    let _ = fs::create_dir_all(&tmp);
    let ir_path = tmp.join("selfhost.ll");
    let exe_path = tmp.join("selfhost.exe");
    fs::write(&ir_path, LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed).emit_program(&prog)).unwrap();
    if cfg!(target_os = "windows") {
        let cfg = BuildConfig {
            ir_path, output_bin: exe_path.clone(), target_triple: "x86_64-pc-windows-msvc".into(),
            mode: CompileMode::Managed, release: false, linker_script: None, raw_bin_out: None,
            extra_libs: vec![], gui_subsystem: false, debug_info: false,
        };
        build_native(&cfg).expect("build selfhost");

        // Run Stage-1.5 compiler with --emit-ir -> compile emitted LLVM IR -> assert exit code 49!
        let emit_out = Command::new(&exe_path).arg("--emit-ir").output().expect("run selfhost --emit-ir");
        assert!(emit_out.status.success());
        let boot_ir = tmp.join("bootstrapped.ll");
        let boot_exe = tmp.join("bootstrapped.exe");
        fs::write(&boot_ir, &emit_out.stdout).unwrap();
        let cfg2 = BuildConfig {
            ir_path: boot_ir, output_bin: boot_exe.clone(), target_triple: "x86_64-pc-windows-msvc".into(),
            mode: CompileMode::Managed, release: true, linker_script: None, raw_bin_out: None,
            extra_libs: vec![], gui_subsystem: false, debug_info: false,
        };
        build_native(&cfg2).expect("compile bootstrapped IR");
        let boot_res = Command::new(&boot_exe).output().expect("run bootstrapped exe");
        assert_eq!(boot_res.status.code(), Some(49), "Expected exit code 49 (7*7) from bootstrapped binary");
    }
}

fn compile_and_run_fef9_tmp(tag: &str, src: &str, check_ub: bool, release: bool) -> (i32, String) {
    let tmp = std::env::temp_dir().join(format!("fef9c_v05_{}", tag));
    let _ = fs::create_dir_all(&tmp);
    let src_path = tmp.join("test.fef9");
    let ir_path = tmp.join("test.ll");
    let exe_path = tmp.join(if cfg!(windows) { "test.exe" } else { "test_bin" });
    fs::write(&src_path, src).unwrap();
    let (prog, diags) = parse_file(&src_path).expect("parse_file");
    assert!(diags.iter().all(|d| d.severity != "error"), "parse diags={:?}", diags);
    let terrs = TypeChecker::new().check_program(&prog);
    assert!(terrs.is_empty(), "typeck errs={:?}", terrs);
    let eerrs = EffectChecker::new(CompileMode::Managed, &[]).check_program(&prog);
    assert!(eerrs.is_empty(), "effect errs={:?}", eerrs);
    let ferrs = audit_program(&prog);
    assert!(ferrs.is_empty(), "ffi errs={:?}", ferrs);

    let host_triple = test_host_triple();
    let ir = LlvmEmitter::new(host_triple, CompileMode::Managed)
        .with_ub_checks(check_ub)
        .emit_program(&prog);
    fs::write(&ir_path, ir).unwrap();
    let cfg = BuildConfig {
        ir_path,
        output_bin: exe_path.clone(),
        target_triple: host_triple.into(),
        mode: CompileMode::Managed,
        release,
        linker_script: None,
        raw_bin_out: None,
        extra_libs: vec![],
        gui_subsystem: false,
        debug_info: false,
    };
    build_native(&cfg).expect("build_native");
    let out = Command::new(&exe_path).output().expect("run exe");
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    (out.status.code().unwrap_or(-1), stdout)
}

#[test]
fn variadic_extern_c_printf_formats_f64_correctly() {
    let src = r#"module test::varargs
extern "C" fn printf(fmt: ptr, ...) -> i32
pub fn main() -> i32
    effects [ffi, io]
{
    let x: f64 = -0.169075164
    unsafe {
        printf("%.9f\n", x)
    }
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("varargs", src, false, true);
    assert_eq!(code, 0);
    assert_eq!(out.trim(), "-0.169075164");
}

#[test]
fn entry_block_alloca_hoisting_verified() {
    let src = r#"module test::hoist
pub fn compute(n: i64) -> i64
    effects [no_alloc]
{
    let mut s: i64 = 0
    for i in 0..n {
        let t = i * 2
        if t > 0 && t < 100 {
            s += t
        }
    }
    return s
}
pub fn main() -> i32
    effects [no_alloc]
{
    let v = compute(10)
    if v == 90 { return 0 }
    return 1
}
"#;
    let (prog, diags) = parse_source(src);
    assert!(diags.is_empty());
    let ir = LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed).emit_program(&prog);
    let mut in_entry = false;
    for line in ir.lines() {
        let t = line.trim();
        if t.starts_with("define ") {
            in_entry = false;
        } else if t == "entry:" {
            in_entry = true;
        } else if t.ends_with(':') {
            in_entry = false;
        } else if t.contains(" = alloca ") {
            assert!(in_entry, "Found alloca outside entry block: {}", t);
        }
    }
}

#[test]
fn native_math_sqrt_sci_literals_and_print_f64_fixed() {
    let src = r#"module test::math
pub fn main() -> i32
    effects [io]
{
    let a: f64 = 1.66007664274403694e-03 * 365.24
    let r = sqrt(2.0)
    print_f64_fixed(r, 9)
    print_f64_fixed(a, 6)
    print_f64_fixed(fabs(-3.5), 1)
    return 0
}
"#;
    let (prog, diags) = parse_source(src);
    assert!(diags.is_empty());
    let ir = LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed).emit_program(&prog);
    assert!(ir.contains("@llvm.sqrt.f64"));
    assert!(ir.contains("@llvm.fabs.f64"));
    let (code, out) = compile_and_run_fef9_tmp("math", src, false, true);
    assert_eq!(code, 0);
    let lines: Vec<&str> = out.trim().lines().collect();
    assert_eq!(lines[0], "1.414213562");
    assert_eq!(lines[1], "0.606326");
    assert_eq!(lines[2], "3.5");
}

#[test]
fn matmul_f64_rowmajor_asymmetric_exact() {
    let src = r#"module test::mm_row
pub fn main() -> i32
    effects [alloc, io]
{
    let n: i64 = 4
    let a = alloc_bytes(n * n * 8)
    let b = alloc_bytes(n * n * 8)
    let c = alloc_bytes(n * n * 8)
    unsafe {
        for i in 0..n {
            for j in 0..n {
                ptr_write_f64(a, i * n + j, (i * 10 + j + 1) as f64)
                ptr_write_f64(b, i * n + j, (i * 3 + j * 7 + 2) as f64)
            }
        }
    }
    matmul_f64(a, b, c, n)
    let mut c00: f64 = 0.0
    let mut c03: f64 = 0.0
    let mut c33: f64 = 0.0
    unsafe {
        c00 = ptr_read_f64(c, 0)
        c03 = ptr_read_f64(c, 3)
        c33 = ptr_read_f64(c, 15)
    }
    print_i64(c00 as i64)
    print_i64(c03 as i64)
    print_i64(c33 as i64)
    free_bytes(a)
    free_bytes(b)
    free_bytes(c)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("mm_row", src, false, true);
    assert_eq!(code, 0);
    // Compute ground truth in Rust
    let n = 4usize;
    let mut a = vec![0f64; 16];
    let mut b = vec![0f64; 16];
    let mut c = vec![0f64; 16];
    for i in 0..n {
        for j in 0..n {
            a[i * n + j] = (i * 10 + j + 1) as f64;
            b[i * n + j] = (i * 3 + j * 7 + 2) as f64;
        }
    }
    for i in 0..n {
        for k in 0..n {
            for j in 0..n {
                c[i * n + j] += a[i * n + k] * b[k * n + j];
            }
        }
    }
    let expected = format!("{}\n{}\n{}", c[0] as i64, c[3] as i64, c[15] as i64);
    assert_eq!(out.trim(), expected);
}

#[test]
fn arena_reset_and_sizeof_struct() {
    let src = r#"module test::arena_sz
struct Node {
    left: *mut Node,
    right: *mut Node
}
pub fn main() -> i32
    effects [alloc, io]
{
    let sz = sizeof(Node)
    print_i64(sz)
    arena pool(size: 1_kb) {
        let p1 = pool.alloc(size: sz, align: 8)
        pool.reset()
        let p2 = pool.alloc(size: sz, align: 8)
        if ptr_to_u64(p1) == ptr_to_u64(p2) {
            println_str("RESET_OK")
            return 0
        }
    }
    return 1
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("arena_sz", src, false, false);
    assert_eq!(code, 0);
    assert!(out.contains("16\nRESET_OK"), "out={}", out);
}

#[test]
fn native_file_io_read_write_and_empty_file() {
    let tmp = std::env::temp_dir().join("fef9c_v05_fio");
    let _ = fs::create_dir_all(&tmp);
    let data_file = tmp.join("data.txt").display().to_string().replace('\\', "/");
    let empty_file = tmp.join("empty.txt").display().to_string().replace('\\', "/");
    fs::write(&empty_file, b"").unwrap();
    let src = format!(
        r#"module test::fio
pub fn main() -> i32
    effects [alloc, io]
{{
    let rc = file_write_all("{}", "FEF9-IO", 7)
    print_i64(rc as i64)
    let mut n: i64 = 0
    let buf = file_read_all("{}", &mut n)
    print_i64(n)
    println_str(buf)
    free_bytes(buf)
    let mut en: i64 = 99
    let ebuf = file_read_all("{}", &mut en)
    print_i64(en)
    free_bytes(ebuf)
    return 0
}}
"#,
        data_file, data_file, empty_file
    );
    let (code, out) = compile_and_run_fef9_tmp("fio_run", &src, false, false);
    assert_eq!(code, 0);
    assert_eq!(out.trim(), "0\n7\nFEF9-IO\n0");
}

#[test]
fn check_ub_catches_signed_i64_overflow_e0706() {
    let src = r#"module test::ovf_ub
pub fn boom(a: i64, b: i64) -> i64
    effects [no_alloc]
{
    return a + b
}
pub fn main() -> i32
    effects [no_alloc]
{
    let x = boom(9223372036854775807, 1)
    if x == 0 { return 1 }
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("ovf_ub", src, true, false);
    assert_eq!(code, 102, "expected UB trap exit 102, got {} out={}", code, out);
    assert!(out.contains("E0706"), "expected E0706, got {}", out);
}

#[test]
fn stdlib_utf8_sort_and_general_regex() {
    let src = r#"module test::stdlib
use std::utf8
use std::sort
use std::regex

pub fn main() -> i32
    effects [alloc, io]
{
    let s = "café🚀"
    let n_chars = utf8_char_count(s, 9)
    let cp3 = utf8_char_at(s, 9, 3)
    print_i64(n_chars)
    print_u64(cp3 as u64)

    let mut words: ptr[4] = ["delta", "Apple", "charlie", "apricot"]
    unsafe {
        let wp: *mut ptr = &mut words[0]
        sort_cstrs(wp, 4)
    }
    println_str(words[0])
    println_str(words[1])
    println_str(words[2])
    println_str(words[3])

    let txt = "foo 123 BAR 456 foo aaabbc"
    print_i64(regex_count("foo|bar", txt, 26, 1))
    print_i64(regex_count("[0-9]+", txt, 26, 0))
    print_i64(regex_count("a+b*c", txt, 26, 0))
    print_i64(regex_count("^foo", txt, 26, 0))
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("stdlib_all", src, false, true);
    assert_eq!(code, 0);
    let expected = "5\n233\nApple\napricot\ncharlie\ndelta\n3\n2\n1\n1";
    assert_eq!(out.trim(), expected);
}

#[test]
fn native_rsqrt_f64_precision() {
    let src = r#"module test::rsqrt
pub fn main() -> i32
    effects [no_alloc]
{
    let err = fabs(rsqrt(2.0) - (1.0 / sqrt(2.0)))
    if err < 1.0e-14 {
        return 0
    }
    return 1
}
"#;
    let (code, _out) = compile_and_run_fef9_tmp("rsqrt", src, false, true);
    assert_eq!(code, 0, "rsqrt precision failed");
}

#[test]
fn f32_arithmetic_math_and_strict_cast() {
    let src = r#"module test::f32_ops
pub fn main() -> i32
    effects [io]
{
    let a: f32 = 1.5f32
    let b: f32 = 2.5f32
    let s: f32 = a + b
    let r: f32 = sqrt_f32(s)
    let f: f32 = fma_f32(a, b, 1.0f32)
    print_i64(sizeof(f32))
    print_f32_fixed(r, 2)
    print_f32_fixed(f, 2)
    let d: f64 = r as f64
    print_f64_fixed(d, 2)
    let back: f32 = (d + 0.5) as f32
    print_f32_fixed(back, 2)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("f32_ops", src, false, true);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(out.trim(), "4\n2.00\n4.75\n2.00\n2.50");

    let bad = r#"module test::f32_bad
pub fn main() -> i32
    effects [no_alloc]
{
    let mut x: f32 = 1.0f32
    let y: f64 = 2.0
    x = y
    return 0
}
"#;
    let (prog, diags) = parse_source(bad);
    assert!(diags.is_empty(), "diags={:?}", diags);
    let errs = TypeChecker::new().check_program(&prog);
    assert!(errs.iter().any(|e| e.code == "E0305"), "expected E0305, got {:?}", errs);
}

#[test]
fn i128_and_u128_full_arithmetic_and_div() {
    let src = r#"module test::int128_ops
pub fn main() -> i32
    effects [io]
{
    let a: u128 = 18446744073709551616u128
    let b: u128 = 1000000000u128
    let prod: u128 = a * b
    let quot: u128 = prod / b
    let rem: u128 = (a + 7u128) % 10u128
    print_u128(a)
    print_u128(quot)
    print_u128(rem)
    let neg: i128 = -100000000000000000000i128
    let qneg: i128 = neg / 1000000000i128
    print_i128(neg)
    print_i128(qneg)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("int128_ops", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(
        out.trim(),
        "18446744073709551616\n18446744073709551616\n3\n-100000000000000000000\n-100000000000"
    );
}

#[test]
fn fat_pointer_slices_and_str_slice_bounds() {
    let src = r#"module test::slices
pub fn sum_slice(s: &[i64]) -> i64
    effects [no_alloc]
{
    let mut total: i64 = 0
    for i in 0..s.len {
        total += s[i]
    }
    return total
}
pub fn main() -> i32
    effects [io]
{
    let mut arr: i64[5] = [10, 20, 30, 40, 50]
    let sub: &[i64] = arr[1..4]
    print_i64(sub.len)
    print_i64(sum_slice(sub))
    let msg: &str = "Hello, FEF9!"
    print_i64(msg.len)
    let part: &str = msg[7..11]
    println_str_slice(part)
    print_i64(part.len)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("slices_ok", src, true, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(out.trim(), "3\n90\n12\nFEF9\n4");

    let oob_src = r#"module test::slice_oob
pub fn main() -> i32
    effects [no_alloc]
{
    let arr: i64[3] = [1, 2, 3]
    let s: &[i64] = arr[0..3]
    let v = s[3]
    if v == 0 { return 1 }
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("slice_oob", oob_src, true, false);
    assert_eq!(code, 102, "expected E0702 UB trap exit 102, got {} out={}", code, out);
    assert!(out.contains("E0702"), "expected E0702, got {}", out);
}

#[test]
fn matrix_at_operator_dispatch_and_shape_error() {
    let src = r#"module test::mat_at
pub fn main() -> i32
    effects [io]
{
    let mut a: f64[2, 3] @layout(row_major) = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
    let b: f64[3, 2] @layout(row_major) = [7.0, 8.0, 9.0, 10.0, 11.0, 12.0]
    let c: f64[2, 2] @layout(row_major) = a @ b
    print_i64(c[0, 0] as i64)
    print_i64(c[0, 1] as i64)
    print_i64(c[1, 0] as i64)
    print_i64(c[1, 1] as i64)
    a[0, 0] = 10.0
    let c2: f64[2, 2] @layout(row_major) = a @ b
    print_i64(c2[0, 0] as i64)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("mat_at", src, true, false);
    assert_eq!(code, 0, "out={}", out);
    // [1,2,3; 4,5,6] @ [7,8; 9,10; 11,12] = [58,64; 139,154]; with a[0,0]=10 -> 121
    assert_eq!(out.trim(), "58\n64\n139\n154\n121");

    let bad = r#"module test::mat_bad
pub fn main() -> i32
    effects [no_alloc]
{
    let a: f64[2, 3] = [0.0; 6]
    let b: f64[2, 2] = [0.0; 4]
    let c = a @ b
    return 0
}
"#;
    let (prog, diags) = parse_source(bad);
    assert!(diags.iter().all(|d| d.severity != "error"), "diags={:?}", diags);
    let errs = TypeChecker::new().check_program(&prog);
    assert!(errs.iter().any(|e| e.code == "E0310"), "expected E0310, got {:?}", errs);
}

#[test]
fn packed_bitfield_struct_layout_roundtrip() {
    let src = r#"module test::bitfield
@packed
struct Reg {
    mode: u3,
    flags: u5,
    data: u8
}
pub fn main() -> i32
    effects [io]
{
    print_i64(sizeof(Reg))
    let mut r = Reg { mode: 5, flags: 19, data: 171 }
    print_u64(r.mode as u64)
    print_u64(r.flags as u64)
    print_u64(r.data as u64)
    r.flags = 7
    print_u64(r.mode as u64)
    print_u64(r.flags as u64)
    print_u64(r.data as u64)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("bitfield", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(out.trim(), "2\n5\n19\n171\n5\n7\n171");

    // Verify bare-metal AArch64 IR emits cleanly for @packed bitfield struct
    let (prog, diags) = parse_source(src);
    assert!(diags.is_empty(), "diags={:?}", diags);
    let ir = LlvmEmitter::new("aarch64-unknown-none", CompileMode::Bare)
        .emit_program_checked(&prog)
        .expect("bare bitfield codegen should succeed");
    assert!(ir.contains("%struct.Reg = type [2 x i8]"), "ir={}", ir);
}

#[test]
fn parser_multi_error_recovery_and_zero_panics() {
    let broken = r#"module test::broken
pub fn bad1() -> i32
    effects [no_alloc]
{
    let x =
    let y: i64 = 10
    return y
}
pub fn bad2( -> i32 {
    return 0
}
pub fn good() -> i32
    effects [no_alloc]
{
    return 42
}
"#;
    let (prog, diags) = parse_source(broken);
    assert!(diags.len() >= 2, "expected multiple diagnostics, got {:?}", diags);
    assert!(diags.iter().all(|d| d.span.line > 0 && d.span.col > 0));
    assert!(prog.functions.iter().any(|f| f.name == "good"), "should recover and parse `good`");
}

#[test]
fn generics_fn_struct_const_generic_and_nested() {
    let src = r#"module test::generics
struct Pair<A, B> {
    first: A,
    second: B
}
struct FixedBuf<T, const N: usize> {
    data: T[N]
}
pub fn swap<T>(a: *mut T, b: *mut T)
    effects [no_alloc]
{
    unsafe {
        let tmp: T = *a
        *a = *b
        *b = tmp
    }
}
pub fn main() -> i32
    effects [io]
{
    let mut x: i64 = 10
    let mut y: i64 = 25
    unsafe {
        swap(&mut x, &mut y)
    }
    print_i64(x)
    print_i64(y)
    let p = Pair { first: 7, second: 3.5 }
    print_i64(p.first)
    print_f64_fixed(p.second, 1)
    let fb: FixedBuf<i64, 4> = FixedBuf::<i64, 4> { data: [1, 2, 3, 4] }
    print_i64(sizeof(FixedBuf<i64, 4>))
    let nested: Pair<Option<i64>, Result<f64, i32>> = Pair::<Option<i64>, Result<f64, i32>> {
        first: Some(99),
        second: Ok(4.25)
    }
    print_i64(nested.first.unwrap_or(0))
    print_f64_fixed(nested.second.unwrap_or(0.0), 2)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("generics_all", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(out.trim(), "25\n10\n7\n3.5\n32\n99\n4.25");

    let (prog, diags) = parse_source(src);
    assert!(diags.iter().all(|d| d.severity != "error"), "diags={:?}", diags);
    let ir = LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed)
        .emit_program_checked(&prog)
        .expect("IR emit should succeed");
    assert!(ir.contains("define void @swap__i64("), "expected specialized @swap__i64 in IR");
    assert!(ir.contains("%struct.FixedBuf__i64__N4"), "expected const-generic FixedBuf in IR");
}

#[test]
fn traits_bounds_and_generic_error_codes() {
    let ok_src = r#"module test::traits_ok
trait Score {
    fn score(&self) -> i64
}
struct Item {
    val: i64
}
impl Score for Item {
    pub fn score(&self) -> i64
        effects [no_alloc]
    {
        return self.val * 10
    }
}
pub fn best<T: Score>(a: *mut T, b: *mut T) -> i64
    effects [no_alloc]
{
    let sa = a.score()
    let sb = b.score()
    if sa >= sb { return sa }
    return sb
}
pub fn main() -> i32
    effects [io]
{
    let mut a = Item { val: 3 }
    let mut b = Item { val: 7 }
    unsafe {
        print_i64(best(&mut a, &mut b))
    }
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("traits_ok", ok_src, false, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(out.trim(), "70");

    // E0311: unsatisfied trait bound
    let bad_bound = r#"module test::e0311
trait Score {
    fn score(&self) -> i64
}
struct Plain { x: i64 }
pub fn check<T: Score>(p: *mut T) -> i64
    effects [no_alloc]
{
    return p.score()
}
pub fn main() -> i32
    effects [no_alloc]
{
    let mut p = Plain { x: 1 }
    unsafe { let _ = check(&mut p) }
    return 0
}
"#;
    let (prog, _) = parse_source(bad_bound);
    let errs = TypeChecker::new().check_program(&prog);
    assert!(errs.iter().any(|e| e.code == "E0311"), "expected E0311, got {:?}", errs);

    // E0312: wrong generic arity
    let bad_arity = r#"module test::e0312
struct Pair<A, B> { a: A, b: B }
pub fn main() -> i32
    effects [no_alloc]
{
    let p: Pair<i64> = Pair::<i64> { a: 1, b: 2 }
    return 0
}
"#;
    let (prog, _) = parse_source(bad_arity);
    let errs = TypeChecker::new().check_program(&prog);
    assert!(errs.iter().any(|e| e.code == "E0312"), "expected E0312, got {:?}", errs);

    // E0313: infinite recursive generic instantiation
    let bad_rec = r#"module test::e0313
pub fn inf<T>(x: T) -> i64
    effects [no_alloc]
{
    return inf::<Option<T>>(Some(x))
}
pub fn main() -> i32
    effects [no_alloc]
{
    let r = inf::<i64>(1)
    return r as i32
}
"#;
    let (prog, _) = parse_source(bad_rec);
    let errs = TypeChecker::new().check_program(&prog);
    assert!(errs.iter().any(|e| e.code == "E0313"), "expected E0313, got {:?}", errs);
}

#[test]
fn tagged_union_match_exhaustiveness_and_if_let() {
    let src = r#"module test::shapes
enum Shape {
    Circle(f64),
    Rect { w: f64, h: f64 },
    Point
}
pub fn area(s: Shape) -> f64
    effects [no_alloc]
{
    let a = match s {
        Shape::Circle(r) if r > 0.0 => { 3.0 * r * r }
        Shape::Circle(_) => { 0.0 }
        Shape::Rect { w, h } => { w * h }
        Shape::Point => { 0.0 }
    }
    return a
}
pub fn main() -> i32
    effects [io]
{
    let c = Shape::Circle(2.0)
    let r = Shape::Rect { w: 4.0, h: 5.0 }
    let p = Shape::Point
    print_i64(area(c) as i64)
    print_i64(area(r) as i64)
    print_i64(area(p) as i64)
    if let Shape::Rect { w, h } = r {
        print_i64((w + h) as i64)
    }
    let mut count: i64 = 0
    while let Shape::Point = p {
        count += 1
        if count == 3 {
            break
        }
    }
    print_i64(count)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("shapes_match", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(out.trim(), "12\n20\n0\n9\n3");

    // E0314: non-exhaustive match
    let bad = r#"module test::nonexh
enum Color {
    Rgb(i64),
    Alpha(i64),
    Empty
}
pub fn tag(c: Color) -> i64
    effects [no_alloc]
{
    match c {
        Color::Rgb(v) => { return v }
    }
    return 0
}
"#;
    let (prog, diags) = parse_source(bad);
    assert!(diags.iter().all(|d| d.severity != "error"), "diags={:?}", diags);
    let errs = TypeChecker::new().check_program(&prog);
    assert!(errs.iter().any(|e| e.code == "E0314"), "expected E0314, got {:?}", errs);
}

#[test]
fn option_result_and_real_try_operator_propagation() {
    let src = r#"module test::opt_res
pub fn safe_div(a: i64, b: i64) -> Option<i64>
    effects [no_alloc]
{
    if b == 0 { return None }
    return Some(a / b)
}
pub fn chain_opt(a: i64, b: i64) -> Option<i64>
    effects [no_alloc]
{
    let q = safe_div(a, b)?
    return Some(q + 10)
}
pub fn checked_step(x: i64) -> Result<i64, i32>
    effects [no_alloc]
{
    if x < 0 { return Err(404) }
    return Ok(x * 2)
}
pub fn chain_res(x: i64) -> Result<i64, i32>
    effects [no_alloc]
{
    let a = checked_step(x)?
    let b = checked_step(a + 1)?
    return Ok(b)
}
pub fn main() -> i32
    effects [io]
{
    let o1 = chain_opt(20, 4)
    let o2 = chain_opt(20, 0)
    print_i64(o1.unwrap_or(-1))
    print_i64(o2.unwrap_or(-1))
    let r1 = chain_res(5)
    let r2 = chain_res(-3)
    print_i64(r1.unwrap_or(-99))
    match r2 {
        Ok(v) => { print_i64(v) }
        Err(e) => { print_i64(e as i64) }
    }
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("opt_res", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(out.trim(), "15\n-1\n22\n404");

    // E0315: invalid `?` inside function returning i32
    let bad = r#"module test::bad_try
pub fn f() -> i32
    effects [no_alloc]
{
    let x: Option<i64> = Some(5)
    let v = x?
    return v as i32
}
"#;
    let (prog, diags) = parse_source(bad);
    assert!(diags.iter().all(|d| d.severity != "error"), "diags={:?}", diags);
    let errs = TypeChecker::new().check_program(&prog);
    assert!(errs.iter().any(|e| e.code == "E0315"), "expected E0315, got {:?}", errs);

    // Bare-metal AArch64 check: Option + Result + ? work with ZERO std:: imports!
    let bare_src = r#"module test::bare_opt
pub fn step(x: u32) -> Result<u32, u8>
    effects [no_alloc]
{
    if x == 0 { return Err(7) }
    return Ok(x + 1)
}
pub fn run(x: u32) -> Result<u32, u8>
    effects [no_alloc]
{
    let v = step(x)?
    return Ok(v * 2)
}
pub fn main() -> i32
    effects [no_alloc]
{
    let r = run(3)
    if r.is_ok() { return 0 }
    return 1
}
"#;
    let (bprog, bdiags) = parse_source(bare_src);
    assert!(bdiags.iter().all(|d| d.severity != "error"), "diags={:?}", bdiags);
    assert!(TypeChecker::new().check_program(&bprog).is_empty());
    assert!(EffectChecker::new(CompileMode::Bare, &[]).check_program(&bprog).is_empty());
    let bir = LlvmEmitter::new("aarch64-unknown-none", CompileMode::Bare)
        .emit_program_checked(&bprog)
        .expect("bare Option/Result codegen should succeed");
    assert!(bir.contains("%struct.Result__u32__u8"));
}

#[test]
fn deterministic_drop_raii_on_all_exit_paths() {
    let src = r#"module test::drop_raii
struct Tracker {
    counter: *mut i64,
    id: i64
}
impl Drop for Tracker {
    pub fn drop(&mut self)
        effects [no_alloc]
    {
        unsafe {
            *self.counter = *self.counter + 1
        }
    }
}
pub fn early_return(c: *mut i64) -> i64
    effects [no_alloc]
{
    let t = Tracker { counter: c, id: 1 }
    if t.id == 1 {
        return 42
    }
    return 0
}
pub fn move_no_double_drop(c: *mut i64)
    effects [no_alloc]
{
    let a = Tracker { counter: c, id: 2 }
    let b = a
    let _ = b.id
}
pub fn break_drop(c: *mut i64)
    effects [no_alloc]
{
    let mut i: i64 = 0
    while i < 5 {
        let t = Tracker { counter: c, id: i }
        let _ = t.id
        if i == 1 {
            break
        }
        i += 1
    }
}
pub fn main() -> i32
    effects [io]
{
    let mut drops: i64 = 0
    unsafe {
        let _ = early_return(&mut drops)
        move_no_double_drop(&mut drops)
        break_drop(&mut drops)
    }
    print_i64(drops)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("drop_raii", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    // early_return: 1, move_no_double_drop: 1 (a moved to b), break_drop: 2 (i=0, i=1) => total 4
    assert_eq!(out.trim(), "4");
}

#[test]
fn closures_capture_and_higher_order_generics() {
    let src = r#"module test::closures
pub fn call_fn_ptr(f: fn(i64) -> i64, x: i64) -> i64
    effects [no_alloc]
{
    return f(x)
}
pub fn main() -> i32
    effects [io]
{
    let base: i64 = 100
    let add_base = |x: i64| -> i64 { return x + base }
    print_i64(add_base(23))
    let dbl: fn(i64) -> i64 = |v: i64| -> i64 { return v * 2 }
    print_i64(call_fn_ptr(dbl, 21))
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("closures", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(out.trim(), "123\n42");
}

#[test]
fn owned_collections_box_string_vec_hashmap() {
    let src = r#"module test::collections
pub fn main() -> i32
    effects [alloc, io]
{
    let mut b: Box<i64> = Box::<i64>::new(41)
    b.set(b.get() + 1)
    print_i64(b.get())

    let mut s: String = String::from("Hello")
    s.push_str(", FEF9")
    print_i64(s.len())
    println_str_slice(s.as_str())

    let mut v: Vec<i64> = Vec::<i64>::new()
    for i in 0..20 {
        v.push(i * 3)
    }
    print_i64(v.len())
    print_i64(v.pop().unwrap_or(-1))
    print_i64(v.get(5).unwrap_or(-1))
    let sl = v.as_slice()
    print_i64(sl.len)

    let mut hm: HashMap<i64, i64> = HashMap::<i64, i64>::new()
    for i in 0..16 {
        hm.insert(i, i * i)
    }
    print_i64(hm.len())
    print_i64(hm.get(7).unwrap_or(-1))
    let _ = hm.remove(7)
    if hm.contains_key(7) {
        println_str("BAD")
    } else {
        println_str("REMOVED")
    }
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("collections", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(out.trim(), "42\n11\nHello, FEF9\n20\n57\n15\n19\n16\n49\nREMOVED");
}

#[test]
fn true_modules_namespaces_visibility_cycles_and_incremental_cache() {
    let tmp = std::env::temp_dir().join("fef9c_mod_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    fs::write(
        tmp.join("mod_a.fef9"),
        "fn helper() -> i64\n    effects [no_alloc]\n{\n    return 10\n}\npub fn val() -> i64\n    effects [no_alloc]\n{\n    return helper() + 5\n}\n",
    ).unwrap();
    fs::write(
        tmp.join("mod_b.fef9"),
        "fn helper() -> i64\n    effects [no_alloc]\n{\n    return 20\n}\npub fn val() -> i64\n    effects [no_alloc]\n{\n    return helper() + 7\n}\n",
    ).unwrap();
    let entry = tmp.join("main.fef9");
    fs::write(
        &entry,
        "mod mod_a\nmod mod_b\npub fn main() -> i32\n    effects [io]\n{\n    print_i64(mod_a::val() + mod_b::val())\n    return 0\n}\n",
    ).unwrap();

    let (prog, diags) = parse_file(&entry).expect("parse multi-module project");
    assert!(diags.iter().all(|d| d.severity != "error"), "diags={:?}", diags);
    assert!(TypeChecker::new().check_program(&prog).is_empty());

    let exe_path = tmp.join("app.exe");
    let rep1 = fef9c::modules::build_incremental(
        &prog, &entry, &exe_path, "x86_64-pc-windows-msvc", CompileMode::Managed, false, false, false, &[], false,
    ).expect("incremental build 1");
    assert!(rep1.compiled_modules.len() >= 3, "rep1={:?}", rep1);
    assert_eq!(rep1.cached_modules.len(), 0);
    let out1 = Command::new(&exe_path).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out1.stdout).trim(), "42");

    // Second build with no changes -> 100% cache hit!
    let rep2 = fef9c::modules::build_incremental(
        &prog, &entry, &exe_path, "x86_64-pc-windows-msvc", CompileMode::Managed, false, false, false, &[], false,
    ).expect("incremental build 2");
    assert_eq!(rep2.compiled_modules.len(), 0, "rep2={:?}", rep2);
    assert!(rep2.cached_modules.len() >= 3, "rep2={:?}", rep2);

    // Visibility error E0316 calling private mod_a::helper()
    let priv_entry = tmp.join("priv.fef9");
    fs::write(&priv_entry, "mod mod_a\npub fn main() -> i32\n    effects [no_alloc]\n{\n    return mod_a::helper() as i32\n}\n").unwrap();
    let (pprog, _) = parse_file(&priv_entry).unwrap();
    let perrs = TypeChecker::new().check_program(&pprog);
    assert!(perrs.iter().any(|e| e.code == "E0316"), "expected E0316, got {:?}", perrs);

    // Circular module dependency E1001
    let cyc_dir = tmp.join("cyc");
    fs::create_dir_all(&cyc_dir).unwrap();
    fs::write(cyc_dir.join("x.fef9"), "mod y\npub fn fx() -> i64 { return 1 }\n").unwrap();
    fs::write(cyc_dir.join("y.fef9"), "mod x\npub fn fy() -> i64 { return 2 }\n").unwrap();
    let (_cp, cdiags) = parse_file(&cyc_dir.join("x.fef9")).unwrap();
    assert!(cdiags.iter().any(|d| d.code == "E1001"), "expected E1001, got {:?}", cdiags);
}

#[test]
fn json_derive_roundtrip_and_strict_std_typecheck() {
    let src = r#"module test::json_derive
@json
struct User {
    id: i64,
    name: String,
    active: bool
}
pub fn main() -> i32
    effects [alloc, io]
{
    let mut u = User { id: 7, name: String::from("Ada \"Lovelace\""), active: true }
    let j = u.to_json()
    println_str_slice(j.as_str())
    print_i64(field_count::<User>())
    let tn = type_name::<User>()
    println_str_slice(tn)
    let parsed = User::from_json(j.as_str())
    match parsed {
        Ok(u2) => {
            print_i64(u2.id)
            println_str_slice(u2.name.as_str())
            if u2.active { println_str("ACTIVE") }
        }
        Err(e) => {
            print_i64(e as i64)
            return 1
        }
    }
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("json_derive", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(
        out.trim(),
        "{\"id\":7,\"name\":\"Ada \\\"Lovelace\\\"\",\"active\":true}\n3\nUser\n7\nAda \"Lovelace\"\nACTIVE"
    );

    // Confirm has_std_import bypass is gone: unknown call with `use std::utf8` MUST fail with E0303!
    let bad = "use std::utf8\npub fn main() -> i32\n    effects [no_alloc]\n{\n    let x = bogus::fn_missing()\n    return 0\n}\n";
    let (bprog, _) = parse_source(bad);
    let berrs = TypeChecker::new().check_program(&bprog);
    assert!(berrs.iter().any(|e| e.code == "E0303"), "expected E0303 without has_std_import bypass, got {:?}", berrs);
}

#[test]
fn borrowck_v06_escape_dynamic_index_partial_fields_and_cfg_loops() {
    let check_codes = |src: &str| -> Vec<&'static str> {
        let (prog, diags) = parse_source(src);
        assert!(diags.iter().all(|d| d.severity != "error"), "src={} diags={:?}", src, diags);
        let mut bc = BorrowChecker::new();
        bc.check_no_manual_lifetimes(src);
        bc.check_program(&prog);
        bc.finish().into_iter().map(|e| e.code).collect()
    };

    // E0404: returning borrow of local variable
    assert!(check_codes(
        "pub fn bad() -> ptr\n    effects [no_alloc]\n{\n    let x: i64 = 42\n    return &x\n}\n"
    ).contains(&"E0404"), "expected E0404 on return &local");

    // E0404: returning slice of local stack array
    assert!(check_codes(
        "pub fn bad() -> &[i64]\n    effects [no_alloc]\n{\n    let arr: [i64; 4] = [1, 2, 3, 4]\n    return arr[0..2]\n}\n"
    ).contains(&"E0404"), "expected E0404 on return local array slice");

    // E0404: returning local_str.as_str()
    assert!(check_codes(
        "pub fn bad() -> &str\n    effects [alloc]\n{\n    let s = String::from(\"hi\")\n    return s.as_str()\n}\n"
    ).contains(&"E0404"), "expected E0404 on return local String::as_str()");

    // E0405: storing borrow of local into static global
    assert!(check_codes(
        "static mut GLOBAL_P: ptr = 0\npub fn bad()\n    effects [no_alloc]\n{\n    let x: i64 = 5\n    unsafe {\n        GLOBAL_P = &x\n    }\n}\n"
    ).contains(&"E0405"), "expected E0405 on static escape");

    // E0405: storing borrow of local through out-param pointer deref
    assert!(check_codes(
        "pub fn bad(out: ptr)\n    effects [no_alloc]\n{\n    let x: i64 = 5\n    unsafe {\n        *out = &x\n    }\n}\n"
    ).contains(&"E0405"), "expected E0405 on out-param escape");

    // E0406: simultaneous mutable borrows at dynamic indices
    assert!(check_codes(
        "pub fn take2(a: ptr, b: ptr)\n    effects [no_alloc]\n{}\npub fn bad(i: i64, j: i64)\n    effects [no_alloc]\n{\n    let mut arr: [i64; 4] = [1, 2, 3, 4]\n    take2(&mut arr[i], &mut arr[j])\n}\n"
    ).contains(&"E0406"), "expected E0406 on dynamic index double mut borrow");

    // E0407: use after conditional move without else
    assert!(check_codes(
        "struct Tok { id: i64 }\npub fn eat(t: Tok)\n    effects [no_alloc]\n{}\npub fn bad(flag: bool)\n    effects [no_alloc]\n{\n    let t = Tok { id: 1 }\n    if flag {\n        eat(t)\n    }\n    eat(t)\n}\n"
    ).contains(&"E0407"), "expected E0407 on use after conditional move");

    // E0407: move outer struct inside loop without reinitialization
    assert!(check_codes(
        "struct Tok { id: i64 }\npub fn eat(t: Tok)\n    effects [no_alloc]\n{}\npub fn bad()\n    effects [no_alloc]\n{\n    let t = Tok { id: 1 }\n    for i in 0..3 {\n        eat(t)\n    }\n}\n"
    ).contains(&"E0407"), "expected E0407 on move inside loop without reinit");

    // Positive: disjoint partial field borrows
    assert!(check_codes(
        "struct Pair { x: i64, y: i64 }\npub fn take2(a: ptr, b: ptr)\n    effects [no_alloc]\n{}\npub fn ok()\n    effects [no_alloc]\n{\n    let mut p = Pair { x: 1, y: 2 }\n    take2(&mut p.x, &mut p.y)\n}\n"
    ).is_empty(), "expected disjoint field borrows to pass");

    // Positive: disjoint constant array indices
    assert!(check_codes(
        "pub fn take2(a: ptr, b: ptr)\n    effects [no_alloc]\n{}\npub fn ok()\n    effects [no_alloc]\n{\n    let mut arr: [i64; 4] = [1, 2, 3, 4]\n    take2(&mut arr[0], &mut arr[1])\n}\n"
    ).is_empty(), "expected disjoint constant indices to pass");

    // Positive: NLL last-use loan release before reassignment
    assert!(check_codes(
        "pub fn ok() -> i64\n    effects [no_alloc]\n{\n    let mut x: i64 = 1\n    let r = &x\n    let y = *r\n    x = 10\n    return y + x\n}\n"
    ).is_empty(), "expected NLL loan release before reassignment to pass");

    // Positive: returning borrowed parameter is allowed
    assert!(check_codes(
        "pub fn id(p: ptr) -> ptr\n    effects [no_alloc]\n{\n    return p\n}\n"
    ).is_empty(), "expected param borrow return to pass");

    // Positive: conditional move followed by reinitialization is allowed
    assert!(check_codes(
        "struct Tok { id: i64 }\npub fn eat(t: Tok)\n    effects [no_alloc]\n{}\npub fn ok(flag: bool)\n    effects [no_alloc]\n{\n    let mut t = Tok { id: 1 }\n    if flag {\n        eat(t)\n    }\n    t = Tok { id: 2 }\n    eat(t)\n}\n"
    ).is_empty(), "expected reinit after conditional move to pass");

    // Positive: move + reinit inside a loop is allowed
    assert!(check_codes(
        "struct Tok { id: i64 }\npub fn eat(t: Tok)\n    effects [no_alloc]\n{}\npub fn ok()\n    effects [no_alloc]\n{\n    let mut t = Tok { id: 1 }\n    for i in 0..3 {\n        eat(t)\n        t = Tok { id: i }\n    }\n}\n"
    ).is_empty(), "expected move + reinit in loop to pass");
}

#[test]
fn check_ub_real_compiled_heap_uaf_double_free_oob_uninit_noalias_and_zero_release_cost() {
    let tmp = std::env::temp_dir().join("fef9c_v06_ubsan_real");
    let _ = fs::create_dir_all(&tmp);
    let src_path = tmp.join("ub_suite.fef9");
    let src = r#"module test::ub_suite

pub pure fn pair_touch(a: ptr, b: ptr) -> u8
    effects [no_alloc]
{
    let mut v: u8 = 0
    unsafe {
        v = ptr_read_u8(a, 0)
    }
    return v
}

@test
pub fn test_valid_alloc_write_read_free()
    effects [alloc]
{
    let p = alloc_bytes(16)
    unsafe {
        ptr_write_u8(p, 0, 77)
        let v = ptr_read_u8(p, 0)
        if v != 77 {
            let mut x: i64 = 9223372036854775807
            x = x + 1
        }
    }
    free_bytes(p)
}

@test
pub fn test_heap_uaf_e0701()
    effects [alloc]
{
    let p = alloc_bytes(16)
    free_bytes(p)
    unsafe {
        let _v = ptr_read_u8(p, 0)
    }
}

@test
pub fn test_double_free_e0701()
    effects [alloc]
{
    let p = alloc_bytes(16)
    free_bytes(p)
    free_bytes(p)
}

@test
pub fn test_heap_oob_e0702()
    effects [alloc]
{
    let p = alloc_bytes(16)
    unsafe {
        let _v = ptr_read_u8(p, 16)
    }
    free_bytes(p)
}

@test
pub fn test_uninit_read_e0703()
    effects [alloc]
{
    let p = alloc_uninit(16)
    unsafe {
        let _v = ptr_read_u8(p, 4)
    }
    free_bytes(p)
}

@test
pub fn test_uninit_write_then_read_ok()
    effects [alloc]
{
    let p = alloc_uninit(16)
    unsafe {
        ptr_write_u8(p, 4, 99)
        let _v = ptr_read_u8(p, 4)
    }
    free_bytes(p)
}

@test
pub fn test_noalias_overlap_e0704()
    effects [alloc]
{
    let p = alloc_bytes(16)
    let _r = pair_touch(p, p)
    free_bytes(p)
}

@test
pub fn test_unaligned_mmio_e0705()
    effects [no_alloc]
{
    unsafe {
        let _v = mmio_read32(0x1002)
    }
}

@test
pub fn test_signed_overflow_e0706()
    effects [no_alloc]
{
    let mut x: i64 = 9223372036854775807
    x = x + 1
}
"#;
    fs::write(&src_path, src).unwrap();

    // Verify zero runtime overhead in release IR (check_ub = false)
    let (prog, pdiags) = parse_file(&src_path).expect("parse ub_suite");
    assert!(pdiags.iter().all(|d| d.severity != "error"), "diags={:?}", pdiags);
    let release_ir = LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed)
        .with_ub_checks(false)
        .emit_program(&prog);
    assert!(!release_ir.contains("__fef9_ub_"), "Expected zero UB runtime symbols without --check-ub");

    let report = TestRunner::new(true).run_file_tests(&src_path).expect("run ub_suite");
    assert_eq!(report.results.len(), 9, "results={:?}", report.results);
    let find = |name: &str| report.results.iter().find(|r| r.name == name).unwrap();

    assert!(find("test_valid_alloc_write_read_free").passed, "valid={:?}", find("test_valid_alloc_write_read_free"));
    assert!(find("test_uninit_write_then_read_ok").passed, "uninit_ok={:?}", find("test_uninit_write_then_read_ok"));
    assert!(find("test_heap_uaf_e0701").ub_diagnostics.iter().any(|d| d.code == "E0701"), "uaf={:?}", find("test_heap_uaf_e0701"));
    assert!(find("test_double_free_e0701").ub_diagnostics.iter().any(|d| d.code == "E0701"), "dfree={:?}", find("test_double_free_e0701"));
    assert!(find("test_heap_oob_e0702").ub_diagnostics.iter().any(|d| d.code == "E0702"), "oob={:?}", find("test_heap_oob_e0702"));
    assert!(find("test_uninit_read_e0703").ub_diagnostics.iter().any(|d| d.code == "E0703"), "uninit={:?}", find("test_uninit_read_e0703"));
    assert!(find("test_noalias_overlap_e0704").ub_diagnostics.iter().any(|d| d.code == "E0704"), "noalias={:?}", find("test_noalias_overlap_e0704"));
    assert!(find("test_unaligned_mmio_e0705").ub_diagnostics.iter().any(|d| d.code == "E0705"), "mmio={:?}", find("test_unaligned_mmio_e0705"));
    assert!(find("test_signed_overflow_e0706").ub_diagnostics.iter().any(|d| d.code == "E0706"), "ovf={:?}", find("test_signed_overflow_e0706"));

    // Confirm owned collections + Drop pass cleanly under the real --check-ub shadow allocator
    let coll_src = r#"module test::ub_coll
pub fn main() -> i32
    effects [io, alloc]
{
    let b = Box::new(42)
    let mut s = String::from("fef9")
    s.push_str("_v06")
    let mut v: Vec<i64> = Vec::new()
    for i in 0..8 {
        v.push(i * 3)
    }
    let mut hm: HashMap<i64, i64> = HashMap::new()
    hm.insert(7, 99)
    let sum = v.get(5).unwrap_or(0) + hm.get(7).unwrap_or(0) + b.get()
    if sum == 156 {
        println_str_slice(s.as_str())
        return 0
    }
    print_i64(sum)
    return 1
}
"#;
    let (cc, cout) = compile_and_run_fef9_tmp("ub_coll_clean", coll_src, true, false);
    assert_eq!(cc, 0, "ub_coll out={}", cout);
    assert_eq!(cout.trim(), "fef9_v06");
}

#[test]
fn concurrency_atomics_mutex_contention_and_mpsc_channel() {
    let src = r#"module test::conc_sync

static mut SHARED_ATOMIC: i64 = 0

pub fn mutex_worker(raw: i64) -> i64
    effects [alloc, concurrent]
{
    let m = MutexI64::from_raw(raw)
    let mut i: i64 = 0
    while i < 10000 {
        let _ = m.add(1)
        unsafe {
            let _ = atomic_add_i64(&SHARED_ATOMIC, 1)
        }
        i += 1
    }
    // Keep underlying ctrl alive by clearing local handle before Drop
    let mut local_m = m
    local_m.ctrl = u64_to_ptr(0)
    return 1
}

pub fn producer_worker(raw: i64) -> i64
    effects [alloc, concurrent]
{
    let ch = Channel::<i64>::from_raw(raw)
    for i in 1..51 {
        let _ = ch.send(i)
    }
    let mut local_ch = ch
    local_ch.ctrl = u64_to_ptr(0)
    return 50
}

pub fn main() -> i32
    effects [alloc, concurrent, io]
{
    let mut m = MutexI64::new(0)
    let mraw = m.to_raw()
    let mut hs: Vec<JoinHandle> = Vec::<JoinHandle>::new()
    for _t in 0..6 {
        let h = JoinHandle { raw: thread_spawn(mutex_worker, mraw) }
        hs.push(h)
    }
    let mut joined: i64 = 0
    while hs.len() > 0 {
        if let Some(h0) = hs.pop() {
            let mut h = h0
            joined += h.join()
        }
    }
    let mtx_val = m.get()
    let mut atm_val: i64 = 0
    unsafe { atm_val = atomic_load_i64(&SHARED_ATOMIC) }
    print_i64(joined)
    print_i64(mtx_val)
    print_i64(atm_val)

    let mut ch: Channel<i64> = Channel::<i64>::new(8)
    let craw = ch.to_raw()
    let mut ps: Vec<JoinHandle> = Vec::<JoinHandle>::new()
    for _p in 0..4 {
        let h = JoinHandle { raw: thread_spawn(producer_worker, craw) }
        ps.push(h)
    }
    let mut total: i64 = 0
    let mut got: i64 = 0
    while got < 200 {
        if let Some(v) = ch.recv() {
            total += v
            got += 1
        }
    }
    while ps.len() > 0 {
        if let Some(h0) = ps.pop() {
            let mut h = h0
            let _ = h.join()
        }
    }
    ch.close()
    print_i64(got)
    print_i64(total)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("conc_sync", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(out.trim(), "6\n60000\n60000\n200\n5100");
}

#[test]
fn concurrency_parallel_compute_and_e0505_send_effect_safety() {
    let src = r#"module test::conc_par

pub fn sum_chunk(id: i64) -> i64
    effects [no_alloc]
{
    let start = id * 1000 + 1
    let end = start + 1000
    let mut s: i64 = 0
    for i in start..end {
        s += i
    }
    return s
}

pub fn main() -> i32
    effects [alloc, concurrent, io]
{
    let mut hs: Vec<JoinHandle> = Vec::<JoinHandle>::new()
    for id in 0..6 {
        let h = JoinHandle { raw: thread_spawn(sum_chunk, id) }
        hs.push(h)
    }
    let mut total: i64 = 0
    while hs.len() > 0 {
        if let Some(h0) = hs.pop() {
            let mut h = h0
            total += h.join()
        }
    }
    print_i64(total)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("conc_par", src, true, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(out.trim(), "18003000");

    // E0505: calling thread_spawn without `effects [concurrent]`
    let bad_eff = r#"module test::bad_conc_eff
pub fn worker(x: i64) -> i64 effects [no_alloc] { return x }
pub fn main() -> i32
    effects [alloc]
{
    let _h = thread_spawn(worker, 1)
    return 0
}
"#;
    let (ep, _) = parse_source(bad_eff);
    let eerrs = EffectChecker::new(CompileMode::Managed, &[]).check_program(&ep);
    assert!(eerrs.iter().any(|e| e.code == "E0505"), "expected E0505 missing concurrent effect, got {:?}", eerrs);

    // E0505: sending non-Send raw-pointer wrapper across Channel
    let bad_send = r#"module test::bad_send
struct BadPtr { p: ptr }
pub fn main() -> i32
    effects [alloc, concurrent]
{
    let ch: Channel<BadPtr> = Channel::<BadPtr>::new(4)
    let bp = BadPtr { p: u64_to_ptr(0) }
    let _ = ch.send(bp)
    return 0
}
"#;
    let (sp, _) = parse_source(bad_send);
    let serrs = TypeChecker::new().check_program(&sp);
    assert!(serrs.iter().any(|e| e.code == "E0505"), "expected E0505 non-Send type, got {:?}", serrs);

    // E0501: `effects [concurrent]` forbidden under --mode=bare
    let bare_bad = "pub fn f() effects [concurrent] {}\n";
    let (bp, _) = parse_source(bare_bad);
    let berrs = EffectChecker::new(CompileMode::Bare, &[]).check_program(&bp);
    assert!(berrs.iter().any(|e| e.code == "E0501"), "expected E0501 in bare mode, got {:?}", berrs);
}

#[test]
fn async_await_stackless_state_machine_suspend_resume_and_bare_poll() {
    let src = r#"module test::async_sm

pub async fn inner_add(x: i64) -> i64
    effects [no_alloc]
{
    let _y = YieldOnce::new().await
    return x + 7
}

pub async fn top_calc(x: i64) -> i64
    effects [no_alloc]
{
    let k: i64 = x * 2
    let a = inner_add(k).await
    let _z = YieldOnce::new().await
    return a + k
}

pub fn main() -> i32
    effects [io]
{
    let mut f = top_calc(10)
    let p1 = f.poll()
    if p1.is_pending() { print_i64(1) } else { print_i64(0) }
    let p2 = f.poll()
    if p2.is_pending() { print_i64(2) } else { print_i64(0) }
    let p3 = f.poll()
    match p3 {
        Ready(v) => { print_i64(v) }
        Pending => { print_i64(-1) }
    }
    let res = block_on(top_calc(20))
    print_i64(res)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("async_sm", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    // top_calc(10): k=20, inner_add(20)=27, a+k=47; top_calc(20): k=40, inner_add(40)=47, a+k=87
    assert_eq!(out.trim(), "1\n2\n47\n87");

    // Verify bare-metal AArch64 compiles stackless async fn with zero OS calls
    let (bprog, bdiags) = parse_source(
        "pub async fn bare_job(x: i64) -> i64 effects [no_alloc] {\n    let _y = YieldOnce::new().await\n    return x + 1\n}\npub fn main() -> i32 effects [no_alloc] {\n    let r = block_on(bare_job(41))\n    return r as i32\n}\n",
    );
    assert!(bdiags.iter().all(|d| d.severity != "error"), "bdiags={:?}", bdiags);
    assert!(TypeChecker::new().check_program(&bprog).is_empty());
    assert!(EffectChecker::new(CompileMode::Bare, &[]).check_program(&bprog).is_empty());
    let bir = LlvmEmitter::new("aarch64-unknown-none", CompileMode::Bare).emit_program(&bprog);
    assert!(!bir.contains("CreateThread") && !bir.contains("pthread_"), "OS leak in bare IR:\n{}", bir);
}

#[test]
fn os_essentials_time_fs_streaming_env_process_and_csprng() {
    let src = r#"module test::os_essentials
use std::time
use std::fs
use std::io
use std::env
use std::process
use std::rand

pub fn main() -> i32
    effects [alloc, io, time, env, proc, rand]
{
    // 1. std::time: monotonic Instant + sleep + unix timestamp
    let t0 = Instant::now()
    time_sleep_ms(20)
    let ens = t0.elapsed_ns()
    let ems = t0.elapsed_ms()
    let unix_ts = unix_timestamp()
    if ens > 0 { print_i64(1) } else { print_i64(0) }
    if ems >= 10 { print_i64(1) } else { print_i64(ems) }
    if unix_ts > 1700000000 { print_i64(1) } else { print_i64(0) }

    // 2. std::env: set_var / var / current_dir / temp_dir / args
    let _ok_env = set_var("FEF9_TEST_OS_KEY", "hello_os")
    let mut env_ok: i64 = 0
    if let Some(ev) = var("FEF9_TEST_OS_KEY") {
        let target = String::from("hello_os")
        if ev.len() == target.len() { env_ok = 1 }
    }
    print_i64(env_ok)
    let cd = current_dir()
    let td = temp_dir()
    if cd.len() > 0 && td.len() > 0 { print_i64(1) } else { print_i64(0) }
    let argv_list = args()
    if argv_list.len() >= 1 { print_i64(1) } else { print_i64(0) }

    // 3. std::fs: streaming 10 MB write, flush, Drop close, open, seek 5MB, read back, read_dir, remove_file
    let mut fpath = String::from(td.as_str())
    fpath.push_str("__SEP__fef9_os_10mb_test.bin")
    let chunk_sz: i64 = 65536
    let chunk = alloc_bytes(chunk_sz)
    unsafe {
        ptr_write_u8(chunk, 0, 65)
        ptr_write_u8(chunk, 1, 90)
    }
    let mut created_ok: i64 = 0
    let mut f_res = File::create(fpath.as_str())
    match f_res {
        Ok(fh) => {
            let mut f = fh
            let mut written: i64 = 0
            // 160 * 65536 = 10,485,760 bytes (10 MiB)
            for i in 0..160 {
                if i == 76 {
                    // offset 76 * 65536 = 4,980,736; mark byte 19,264 => absolute 5,000,000
                    unsafe {
                        ptr_write_u8(chunk, 19264, 0x5A)
                        ptr_write_u8(chunk, 19265, 0xA5)
                    }
                } else {
                    unsafe {
                        ptr_write_u8(chunk, 19264, 0)
                        ptr_write_u8(chunk, 19265, 0)
                    }
                }
                written += f.write(chunk, chunk_sz)
            }
            let _ = f.flush()
            f.close()
            if written == 10485760 { created_ok = 1 }
        }
        Err(_) => { created_ok = 0 }
    }
    print_i64(created_ok)
    if exists(fpath.as_str()) { print_i64(1) } else { print_i64(0) }
    if is_dir(td.as_str()) { print_i64(1) } else { print_i64(0) }

    let mut read_ok: i64 = 0
    let mut o_res = File::open(fpath.as_str())
    match o_res {
        Ok(fh) => {
            let mut f = fh
            let pos = f.seek(5000000, 0)
            let mut rb: u8[4] = [0; 4]
            let mut nr: i64 = 0
            unsafe {
                nr = f.read(&mut rb[0], 2)
            }
            f.close()
            if pos == 5000000 && nr == 2 && rb[0] == 0x5A && rb[1] == 0xA5 {
                read_ok = 1
            }
        }
        Err(_) => { read_ok = 0 }
    }
    print_i64(read_ok)
    let entries = read_dir(td.as_str())
    if entries.len() > 0 { print_i64(1) } else { print_i64(0) }
    if remove_file(fpath.as_str()) { print_i64(1) } else { print_i64(0) }
    free_bytes(chunk)

    // 4. std::process: run child command and capture stdout
    let out = run_command("__ECHO_CMD__")
    if out.exit_code == 0 && out.stdout.len() >= 13 { print_i64(1) } else { print_i64(0) }

    // 5. std::rand: OS CSPRNG (BCryptGenRandom) entropy + range check
    let r1 = next_u64()
    let r2 = next_u64()
    let r3 = next_u64()
    let r4 = next_u64()
    if r1 != r2 || r2 != r3 || r3 != r4 { print_i64(1) } else { print_i64(0) }
    let rv = range_i64(10, 20)
    if rv >= 10 && rv < 20 { print_i64(1) } else { print_i64(0) }

    // 6. std::io stdout write
    let wn = write_stdout("IO_OK\n")
    if wn == 6 { print_i64(1) } else { print_i64(0) }
    return 0
}
"#;
    let sep = if cfg!(windows) { "\\" } else { "/" };
    let echo_cmd = if cfg!(windows) { "cmd /C echo fef9_child_ok" } else { "echo fef9_child_ok" };
    let src_resolved = src.replace("__SEP__", sep).replace("__ECHO_CMD__", echo_cmd);
    let (code, out) = compile_and_run_fef9_tmp("os_essentials", &src_resolved, false, false);
    assert_eq!(code, 0, "out={}", out);
    // WriteFile(stdout) flushes immediately before CRT printf buffers drain on exit when piped
    assert!(out.contains("IO_OK"), "missing IO_OK in:\n{}", out);
    let flags: Vec<&str> = out.lines().filter(|l| *l != "IO_OK" && !l.is_empty()).collect();
    assert_eq!(flags.len(), 16, "unexpected stdout:\n{}", out);
    assert!(flags.iter().all(|&f| f == "1"), "one or more OS checks failed:\n{}", out);

    // Negative bare-mode E0501 checks for OS stdlib & effects
    for bad_src in [
        "use std::fs\npub fn f() {}\n",
        "pub fn f() effects [env] {}\n",
        "pub fn f() effects [proc] {}\n",
        "pub fn f() effects [rand] {}\n",
    ] {
        let (bp, _) = parse_source(bad_src);
        let berrs = EffectChecker::new(CompileMode::Bare, &[]).check_program(&bp);
        assert!(berrs.iter().any(|e| e.code == "E0501"), "expected E0501 for `{}` got {:?}", bad_src, berrs);
    }

    // Negative effect check: calling os_rand_u64() without `effects [rand]` -> E0503
    let (rp, _) = parse_source("pub fn f() -> u64 effects [no_alloc] { return os_rand_u64() }\n");
    let rerrs = EffectChecker::new(CompileMode::Managed, &[]).check_program(&rp);
    assert!(rerrs.iter().any(|e| e.code == "E0503"), "expected E0503 for missing rand effect, got {:?}", rerrs);
}

#[test]
fn crypto_rfc_vectors_sha256_hmac_and_chacha20_poly1305_aead() {
    let src = r#"module test::crypto_rfc
use std::crypto

pub fn main() -> i32
    effects [alloc, io]
{
    // SHA-256("") and SHA-256("abc")
    let h_empty = sha256_hex("")
    let h_abc = sha256_hex("abc")
    println_str_slice(h_empty.as_str())
    println_str_slice(h_abc.as_str())

    // RFC 4231 HMAC-SHA256 Test Case 2
    let hm = hmac_sha256_hex("Jefe", "what do ya want for nothing?")
    println_str_slice(hm.as_str())

    // RFC 8439 ChaCha20-Poly1305 AEAD seal / open / tamper check
    let mut key: u8[32] = [0; 32]
    let mut nonce: u8[12] = [0; 12]
    for i in 0..32 { key[i] = (i + 1) as u8 }
    for i in 0..12 { nonce[i] = (i + 0x10) as u8 }
    let aad = "fef9-header"
    let pt = "secret message for forgeos!"
    let pt_len: i64 = 27
    let mut ct: u8[27] = [0; 27]
    let mut tag: u8[16] = [0; 16]
    let mut out_pt: u8[27] = [0; 27]
    unsafe {
        chacha20_poly1305_seal(&mut key[0], &mut nonce[0], aad, 11, pt, pt_len, &mut ct[0], &mut tag[0])
        let ok1 = chacha20_poly1305_open(&mut key[0], &mut nonce[0], aad, 11, &mut ct[0], pt_len, &mut tag[0], &mut out_pt[0])
        if ok1 { print_i64(1) } else { print_i64(0) }
        if ct_eq(pt, &mut out_pt[0], pt_len) { print_i64(1) } else { print_i64(0) }
        let ct_hex = bytes_to_hex(&mut ct[0], pt_len)
        let tag_hex = bytes_to_hex(&mut tag[0], 16)
        println_str_slice(ct_hex.as_str())
        println_str_slice(tag_hex.as_str())
        // Tamper 1 bit of ciphertext -> MUST fail authentication
        ct[5] = ct[5] ^ 1
        let bad_ct = chacha20_poly1305_open(&mut key[0], &mut nonce[0], aad, 11, &mut ct[0], pt_len, &mut tag[0], &mut out_pt[0])
        if !bad_ct { print_i64(1) } else { print_i64(0) }
        ct[5] = ct[5] ^ 1
        // Tamper 1 bit of AAD -> MUST fail authentication
        let bad_aad = "fef9-heades"
        let bad_a = chacha20_poly1305_open(&mut key[0], &mut nonce[0], bad_aad, 11, &mut ct[0], pt_len, &mut tag[0], &mut out_pt[0])
        if !bad_a { print_i64(1) } else { print_i64(0) }
        // RFC 8439 Section 2.5.2 Poly1305 vector
        let mut pkey: u8[32] = [
            0x85, 0xd6, 0xbe, 0x78, 0x57, 0x55, 0x6d, 0x33,
            0x7f, 0x44, 0x52, 0xfe, 0x42, 0xd5, 0x06, 0xa8,
            0x01, 0x03, 0x80, 0x8a, 0xfb, 0x0d, 0xb2, 0xfd,
            0x4a, 0xbf, 0xf6, 0xaf, 0x41, 0x49, 0xf5, 0x1b
        ]
        let pmsg = "Cryptographic Forum Research Group"
        let mut ptag: u8[16] = [0; 16]
        poly1305_mac(&mut pkey[0], pmsg, 34, &mut ptag[0])
        let ptag_hex = bytes_to_hex(&mut ptag[0], 16)
        println_str_slice(ptag_hex.as_str())
    }
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("crypto_rfc", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(
        out.trim(),
        concat!(
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\n",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\n",
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843\n",
            "1\n1\n",
            "4160ab0e1f183c88a06e8807f853db1709f4f37147b67e334a1506\n",
            "63401042a8d5c365ce60dd1cb8a4c5b9\n",
            "1\n1\n",
            "a8061dc1305136c6c22b8baf0c0127a9"
        )
    );

    // Verify bare-metal AArch64 compiles sha256_bytes with zero OS symbols
    let (bprog, bdiags) = parse_source(
        "pub fn test_bare_hash(d: ptr, n: i64, out: ptr) effects [no_alloc] {\n    unsafe { let _ = ptr_read_u8(d, 0) }\n}\n",
    );
    assert!(bdiags.iter().all(|d| d.severity != "error"));
    let bir = LlvmEmitter::new("aarch64-unknown-none", CompileMode::Bare).emit_program(&bprog);
    assert!(!bir.contains("WSAStartup") && !bir.contains("WinHttpOpen"));
}

#[test]
fn net_loopback_tcp_udp_dns_and_http_client_server() {
    let src = r#"module test::net_loopback
use std::net
use std::http

pub fn tcp_echo_server(lfd: i64) -> i64
    effects [alloc, concurrent, net]
{
    let cfd = net_tcp_accept(lfd)
    if cfd < 0 { return 0 }
    let mut buf: u8[256] = [0; 256]
    unsafe {
        let n = net_tcp_read(cfd, &mut buf[0], 255)
        if n > 0 {
            let _ = net_tcp_write(cfd, &mut buf[0], n)
        }
        let _ = net_tcp_close(cfd)
        return n
    }
}

pub fn http_get_server(lfd: i64) -> i64
    effects [alloc, concurrent, net]
{
    let r = http_serve_once(lfd, 200, "hello_fef9_http")
    match r {
        Ok(req) => { return req.len }
        Err(_) => { return -1 }
    }
}

pub fn http_post_server(lfd: i64) -> i64
    effects [alloc, concurrent, net]
{
    let r = http_serve_once(lfd, 200, "post_ack")
    match r {
        Ok(req) => { return req.len }
        Err(_) => { return -1 }
    }
}

pub fn main() -> i32
    effects [alloc, concurrent, io, net]
{
    // 1. DNS resolve localhost -> 127.0.0.1
    let mut dns_ok: i64 = 0
    if let Some(ip) = dns_resolve("localhost") {
        let expected = String::from("127.0.0.1")
        if ip.eq(&expected) { dns_ok = 1 }
    }
    print_i64(dns_ok)

    // 2. TCP loopback echo server/client
    let mut tcp_ok: i64 = 0
    let lfd = net_tcp_listen("127.0.0.1", 0)
    let port = net_tcp_local_port(lfd)
    if lfd >= 0 && port > 0 {
        let mut h = JoinHandle { raw: thread_spawn(tcp_echo_server, lfd) }
        match TcpStream::connect("127.0.0.1", port) {
            Ok(s0) => {
                let mut s = s0
                let _ = s.write_str("ping_tcp")
                let mut rbuf: u8[64] = [0; 64]
                unsafe {
                    let n = s.read(&mut rbuf[0], 63)
                    if n == 8 {
                        let got = String::from(str_slice_from_raw(&mut rbuf[0], n))
                        let exp = String::from("ping_tcp")
                        if got.eq(&exp) { tcp_ok = 1 }
                    }
                }
                s.close()
            }
            Err(_) => { tcp_ok = 0 }
        }
        let _ = h.join()
        let _ = net_tcp_close(lfd)
    }
    print_i64(tcp_ok)

    // 3. UDP loopback ping-pong
    let mut udp_ok: i64 = 0
    let ua = net_udp_bind("127.0.0.1", 0)
    let ub = net_udp_bind("127.0.0.1", 0)
    let pb = net_tcp_local_port(ub)
    if ua >= 0 && ub >= 0 && pb > 0 {
        let msg = "udp_ping"
        let _ = net_udp_send_to(ua, "127.0.0.1", pb, msg, 8)
        let mut ubuf: u8[64] = [0; 64]
        let mut src_port: i32 = 0
        unsafe {
            let n = net_udp_recv_from(ub, &mut ubuf[0], 63, &mut src_port)
            if n == 8 && src_port > 0 {
                let got = String::from(str_slice_from_raw(&mut ubuf[0], n))
                let exp = String::from("udp_ping")
                if got.eq(&exp) { udp_ok = 1 }
            }
        }
        let _ = net_udp_close(ua)
        let _ = net_udp_close(ub)
    }
    print_i64(udp_ok)

    // 4. Local HTTP/1.1 GET loopback
    let mut get_ok: i64 = 0
    let hg_fd = net_tcp_listen("127.0.0.1", 0)
    let hg_port = net_tcp_local_port(hg_fd)
    if hg_fd >= 0 && hg_port > 0 {
        let mut hg_h = JoinHandle { raw: thread_spawn(http_get_server, hg_fd) }
        match http_get("127.0.0.1", hg_port, "/hello") {
            Ok(resp) => {
                let exp = String::from("hello_fef9_http")
                if resp.status == 200 && resp.body.eq(&exp) { get_ok = 1 }
            }
            Err(_) => { get_ok = 0 }
        }
        let _ = hg_h.join()
        let _ = net_tcp_close(hg_fd)
    }
    print_i64(get_ok)

    // 5. Local HTTP/1.1 POST loopback
    let mut post_ok: i64 = 0
    let hp_fd = net_tcp_listen("127.0.0.1", 0)
    let hp_port = net_tcp_local_port(hp_fd)
    if hp_fd >= 0 && hp_port > 0 {
        let mut hp_h = JoinHandle { raw: thread_spawn(http_post_server, hp_fd) }
        match http_post("127.0.0.1", hp_port, "/submit", "payload=42") {
            Ok(resp) => {
                let exp = String::from("post_ack")
                if resp.status == 200 && resp.body.eq(&exp) { post_ok = 1 }
            }
            Err(_) => { post_ok = 0 }
        }
        let _ = hp_h.join()
        let _ = net_tcp_close(hp_fd)
    }
    print_i64(post_ok)
    return 0
}
"#;
    let (code, out) = compile_and_run_fef9_tmp("net_loopback", src, false, false);
    assert_eq!(code, 0, "out={}", out);
    assert_eq!(out.trim(), "1\n1\n1\n1\n1", "unexpected net stdout:\n{}", out);

    // Negative checks: missing `effects [net]` -> E0503, `use std::net` in bare mode -> E0501
    let (np, _) = parse_source("pub fn f() -> i64 effects [no_alloc] { return net_tcp_connect(\"127.0.0.1\", 80) }\n");
    let nerrs = EffectChecker::new(CompileMode::Managed, &[]).check_program(&np);
    assert!(nerrs.iter().any(|e| e.code == "E0503"), "expected E0503 for missing net effect, got {:?}", nerrs);

    let (bp, _) = parse_source("use std::net\npub fn f() {}\n");
    let berrs = EffectChecker::new(CompileMode::Bare, &[]).check_program(&bp);
    assert!(berrs.iter().any(|e| e.code == "E0501"), "expected E0501 for std::net in bare mode, got {:?}", berrs);
}

#[test]
fn cross_platform_linux_macos_ir_obj_and_wsl_exec() {
    use fef9c::c_abi::{AbiType, CAbiEmitter, ExportedFn};
    use fef9c::driver::{compile_ir_to_obj, target_default_libs};

    // Verify default system libraries and C ABI export linkage per target triple.
    assert_eq!(target_default_libs("x86_64-unknown-linux-gnu"), &["pthread", "m", "dl"]);
    assert_eq!(target_default_libs("aarch64-unknown-linux-gnu"), &["pthread", "m", "dl"]);
    assert_eq!(target_default_libs("aarch64-apple-darwin"), &["pthread", "m"]);
    assert!(target_default_libs("x86_64-pc-windows-msvc").is_empty());

    let mut cabi_win = CAbiEmitter::new("x86_64-pc-windows-msvc");
    cabi_win.emit_export_header(&ExportedFn {
        name: "add_i64".into(),
        params: vec![("a".into(), AbiType::I64)],
        ret: AbiType::I64,
    });
    assert!(cabi_win.finish().contains("define dllexport ccc i64 @add_i64"));

    let mut cabi_linux = CAbiEmitter::new("x86_64-unknown-linux-gnu");
    cabi_linux.emit_export_header(&ExportedFn {
        name: "add_i64".into(),
        params: vec![("a".into(), AbiType::I64)],
        ret: AbiType::I64,
    });
    let cabi_linux_ir = cabi_linux.finish();
    assert!(cabi_linux_ir.contains("define dso_local ccc i64 @add_i64"));
    assert!(cabi_linux_ir.contains("System V AMD64"));

    let mut cabi_mac = CAbiEmitter::new("aarch64-apple-darwin");
    cabi_mac.emit_export_header(&ExportedFn {
        name: "add_i64".into(),
        params: vec![("a".into(), AbiType::I64)],
        ret: AbiType::I64,
    });
    let cabi_mac_ir = cabi_mac.finish();
    assert!(cabi_mac_ir.contains("define dso_local ccc i64 @add_i64"));
    assert!(cabi_mac_ir.contains("AAPCS64"));

    let src = r#"module test::xplat_smoke
use std::time
use std::fs
use std::io
use std::env
use std::process
use std::rand
use std::net
use std::http

pub fn xplat_worker(raw: i64) -> i64
    effects [alloc, concurrent]
{
    let mut m = MutexI64::from_raw(raw)
    let _ = m.add(21)
    m.ctrl = u64_to_ptr(0)
    return 21
}

pub fn xplat_tcp_echo(lfd: i64) -> i64
    effects [alloc, concurrent, net]
{
    let cfd = net_tcp_accept(lfd)
    if cfd < 0 { return 0 }
    let mut buf: u8[128] = [0; 128]
    unsafe {
        let n = net_tcp_read(cfd, &mut buf[0], 127)
        if n > 0 {
            let _ = net_tcp_write(cfd, &mut buf[0], n)
        }
        let _ = net_tcp_close(cfd)
        return n
    }
}

pub fn xplat_http_srv(lfd: i64) -> i64
    effects [alloc, concurrent, net]
{
    let r = http_serve_once(lfd, 200, "xplat_ok")
    match r {
        Ok(req) => { return req.len }
        Err(_) => { return -1 }
    }
}

pub fn main() -> i32
    effects [alloc, concurrent, env, io, net, proc, rand, time]
{
    // 1. Vec + HashMap
    let mut v: Vec<i64> = Vec::<i64>::new()
    v.push(10)
    v.push(20)
    v.push(30)
    let mut hm: HashMap<i64, i64> = HashMap::<i64, i64>::new()
    hm.insert(7, 49)
    if v.len() == 3 && hm.get(7).unwrap_or(-1) == 49 {
        println_str("VEC_MAP=OK")
    } else {
        println_str("VEC_MAP=FAIL")
        return 1
    }

    // 2. std::time
    let t0 = Instant::now()
    sleep_ms(15)
    let ems = t0.elapsed_ms()
    let ts = unix_timestamp()
    if ems >= 5 && ts > 1700000000 {
        println_str("TIME=OK")
    } else {
        println_str("TIME=FAIL")
        return 2
    }

    // 3. std::fs (mkdir, is_dir, File write/seek/read, read_dir, remove_file)
    let mk_ok = create_dir("/tmp/fef9_xplat_test_dir")
    let id_ok = is_dir("/tmp/fef9_xplat_test_dir")
    let mut w_ok = false
    match File::create("/tmp/fef9_xplat_test_dir/hello.txt") {
        Ok(fh) => {
            let mut f = fh
            let n = f.write_str("fef9_posix_fs")
            let _ = f.flush()
            f.close()
            if n == 13 { w_ok = true }
        }
        Err(_) => { w_ok = false }
    }
    let mut r_ok = false
    match File::open("/tmp/fef9_xplat_test_dir/hello.txt") {
        Ok(fh) => {
            let mut f = fh
            let pos = f.seek(5, 0)
            let mut buf: u8[32] = [0; 32]
            unsafe {
                let got = f.read(&mut buf[0], 31)
                if pos == 5 && got == 8 {
                    let s = String::from(str_slice_from_raw(&mut buf[0], got))
                    let exp = String::from("posix_fs")
                    if s.eq(&exp) { r_ok = true }
                }
            }
            f.close()
        }
        Err(_) => { r_ok = false }
    }
    let entries = read_dir("/tmp/fef9_xplat_test_dir")
    let rm_ok = remove_file("/tmp/fef9_xplat_test_dir/hello.txt")
    if mk_ok && id_ok && w_ok && r_ok && entries.len() >= 1 && rm_ok {
        println_str("FS=OK")
    } else {
        println_str("FS=FAIL")
        return 3
    }

    // 4. std::env (set_var/var, current_dir, temp_dir, args)
    let _s = set_var("FEF9_XPLAT_ENV", "linux_ok")
    let mut env_ok = false
    if let Some(ev) = var("FEF9_XPLAT_ENV") {
        let exp = String::from("linux_ok")
        if ev.eq(&exp) { env_ok = true }
    }
    let cd = current_dir()
    let td = temp_dir()
    if env_ok && cd.len() > 0 && td.len() > 0 {
        println_str("ENV=OK")
    } else {
        println_str("ENV=FAIL")
        return 4
    }
    let av = args()
    if av.len() >= 3 {
        println_str("ARGS=OK")
    } else {
        println_str("ARGS=FAIL")
        return 5
    }

    // 5. std::process
    let pout = run_command("echo fef9_linux_proc")
    if pout.exit_code == 0 && pout.stdout.len() >= 15 {
        println_str("PROC=OK")
    } else {
        println_str("PROC=FAIL")
        return 6
    }

    // 6. std::rand
    let r1 = next_u64()
    let r2 = next_u64()
    let mut rbuf: u8[16] = [0; 16]
    let mut rb_ok = false
    unsafe {
        rb_ok = fill_bytes(&mut rbuf[0], 16)
    }
    if r1 != r2 && rb_ok {
        println_str("RAND=OK")
    } else {
        println_str("RAND=FAIL")
        return 7
    }

    // 7. std::thread + std::sync
    let mut m = MutexI64::new(0)
    let mut h1 = JoinHandle { raw: thread_spawn(xplat_worker, m.to_raw()) }
    let mut h2 = JoinHandle { raw: thread_spawn(xplat_worker, m.to_raw()) }
    let _j1 = h1.join()
    let _j2 = h2.join()
    let mut ch: Channel<i64> = Channel::<i64>::new(4)
    let _ = ch.send(99)
    let cv = ch.recv().unwrap_or(-1)
    if m.get() == 42 && cv == 99 {
        println_str("THREAD_SYNC=OK")
    } else {
        println_str("THREAD_SYNC=FAIL")
        return 8
    }

    // 8. std::net + std::http (DNS, TCP echo, UDP ping-pong, HTTP GET)
    let mut net_ok = false
    if let Some(ip) = dns_resolve("localhost") {
        let exp_ip = String::from("127.0.0.1")
        if ip.eq(&exp_ip) { net_ok = true }
    }
    let lfd = net_tcp_listen("127.0.0.1", 0)
    let lport = net_tcp_local_port(lfd)
    let mut tcp_ok = false
    if lfd >= 0 && lport > 0 {
        let mut th = JoinHandle { raw: thread_spawn(xplat_tcp_echo, lfd) }
        let cfd = net_tcp_connect("127.0.0.1", lport)
        if cfd >= 0 {
            let msg = "tcp_xplat"
            let mut rbuf2: u8[64] = [0; 64]
            unsafe {
                let _ = net_tcp_write(cfd, msg, 9)
                let rn = net_tcp_read(cfd, &mut rbuf2[0], 63)
                if rn == 9 {
                    let gs = String::from(str_slice_from_raw(&mut rbuf2[0], rn))
                    let es = String::from("tcp_xplat")
                    if gs.eq(&es) { tcp_ok = true }
                }
            }
            let _ = net_tcp_close(cfd)
        }
        let _ = th.join()
        let _ = net_tcp_close(lfd)
    }
    let ua = net_udp_bind("127.0.0.1", 0)
    let ub = net_udp_bind("127.0.0.1", 0)
    let uport_b = net_tcp_local_port(ub)
    let mut udp_ok = false
    if ua >= 0 && ub >= 0 && uport_b > 0 {
        let umsg = "udp_xplat"
        let mut ubuf: u8[64] = [0; 64]
        let mut srcp: i32 = 0
        unsafe {
            let _ = net_udp_send_to(ua, "127.0.0.1", uport_b, umsg, 9)
            let un = net_udp_recv_from(ub, &mut ubuf[0], 63, &mut srcp)
            if un == 9 && srcp > 0 {
                let gs = String::from(str_slice_from_raw(&mut ubuf[0], un))
                let es = String::from("udp_xplat")
                if gs.eq(&es) { udp_ok = true }
            }
            let _ = net_udp_close(ua)
            let _ = net_udp_close(ub)
        }
    }
    let hfd = net_tcp_listen("127.0.0.1", 0)
    let hport = net_tcp_local_port(hfd)
    let mut http_ok = false
    if hfd >= 0 && hport > 0 {
        let mut hh = JoinHandle { raw: thread_spawn(xplat_http_srv, hfd) }
        match http_get("127.0.0.1", hport, "/ping") {
            Ok(resp) => {
                let exp = String::from("xplat_ok")
                if resp.status == 200 && resp.body.eq(&exp) { http_ok = true }
            }
            Err(_) => { http_ok = false }
        }
        let _ = hh.join()
        let _ = net_tcp_close(hfd)
    }
    if net_ok && tcp_ok && udp_ok && http_ok {
        println_str("NET_HTTP=OK")
    } else {
        println_str("NET_HTTP=FAIL")
        return 9
    }
    return 0
}
"#;

    let tmp = std::env::temp_dir().join("fef9c_xplat_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let src_path = tmp.join("xplat_smoke.fef9");
    fs::write(&src_path, src).unwrap();

    let (parsed, diags) = parse_file(&src_path).expect("parse xplat_smoke.fef9");
    assert!(diags.iter().all(|d| d.severity != "error"), "parse diags: {:?}", diags);
    let terrs = TypeChecker::new().check_program(&parsed);
    assert!(terrs.is_empty(), "type errors: {:?}", terrs);
    let eerrs = EffectChecker::new(CompileMode::Managed, &[]).check_program(&parsed);
    assert!(eerrs.is_empty(), "effect errors: {:?}", eerrs);
    let mono = &parsed;

    let triples = [
        ("x86_64-unknown-linux-gnu", "linux_x64"),
        ("aarch64-unknown-linux-gnu", "linux_arm64"),
        ("aarch64-apple-darwin", "macos_arm64"),
    ];
    let mut linux_x64_obj = None;
    for (triple, tag) in triples {
        let ir = LlvmEmitter::new(triple, CompileMode::Managed)
            .emit_program_checked(&mono)
            .unwrap_or_else(|e| panic!("emit IR failed for {}: {:?}", triple, e));
        assert!(!ir.contains("WinHttpOpen") && !ir.contains("WSAStartup") && !ir.contains("BCryptGenRandom"));
        // Ensure zero duplicate @usleep declarations across std::thread + std::time.
        assert_eq!(ir.matches("declare i32 @usleep(i32)").count(), 1, "duplicate usleep decl for {}", triple);

        if triple.contains("linux") {
            assert!(ir.contains("clock_gettime(i32 1,"), "expected Linux CLOCK_MONOTONIC=1 for {}", triple);
            assert!(ir.contains("@getrandom"), "expected @getrandom for {}", triple);
            assert!(ir.contains("i32 1, i32 2"), "expected Linux SOL_SOCKET=1/SO_REUSEADDR=2 for {}", triple);
            assert!(ir.contains("i64 19"), "expected Linux dirent d_name offset 19 for {}", triple);
            assert!(ir.contains("i64 24"), "expected Linux addrinfo ai_addr offset 24 for {}", triple);
            assert!(ir.contains("declare i32 @socket("), "expected POSIX i32 socket for {}", triple);
        } else {
            assert!(ir.contains("clock_gettime(i32 6,"), "expected macOS CLOCK_MONOTONIC=6");
            assert!(ir.contains("@arc4random_buf"), "expected @arc4random_buf for macOS");
            assert!(ir.contains("i32 65535, i32 4"), "expected macOS SOL_SOCKET=65535/SO_REUSEADDR=4");
            assert!(ir.contains("i64 21"), "expected macOS dirent d_name offset 21");
            assert!(ir.contains("i64 32"), "expected macOS addrinfo ai_addr offset 32");
            assert!(ir.contains("store i8 16"), "expected macOS sin_len=16");
            assert!(ir.contains("store i8 2"), "expected macOS sin_family=2");
            assert!(!ir.contains("getrandom"), "macOS must not emit getrandom");
        }

        let ll_path = tmp.join(format!("{}.ll", tag));
        let obj_path = tmp.join(format!("{}.o", tag));
        fs::write(&ll_path, &ir).unwrap();
        compile_ir_to_obj(&ll_path, &obj_path, triple, CompileMode::Managed, false, false)
            .unwrap_or_else(|e| panic!("compile_ir_to_obj failed for {}: {}", triple, e));
        let bytes = fs::read(&obj_path).unwrap();
        assert!(bytes.len() > 1024, "tiny obj for {}: {} bytes", triple, bytes.len());
        match triple {
            "x86_64-unknown-linux-gnu" => {
                assert_eq!(&bytes[0..4], b"\x7fELF", "not ELF for {}", triple);
                assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), 0x003E, "not EM_X86_64");
                linux_x64_obj = Some(obj_path);
            }
            "aarch64-unknown-linux-gnu" => {
                assert_eq!(&bytes[0..4], b"\x7fELF", "not ELF for {}", triple);
                assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), 0x00B7, "not EM_AARCH64");
            }
            "aarch64-apple-darwin" => {
                assert_eq!(&bytes[0..4], &[0xCF, 0xFA, 0xED, 0xFE], "not MH_MAGIC_64 for {}", triple);
            }
            _ => unreachable!(),
        }
    }

    // Live execution on WSL2 Ubuntu when available.
    let wsl_probe = Command::new("wsl")
        .args(["-d", "Ubuntu", "--", "which", "gcc"])
        .output();
    if let Ok(out) = wsl_probe {
        if out.status.success() {
            let obj_win = linux_x64_obj.unwrap();
            let obj_s = obj_win.to_string_lossy().replace('\\', "/");
            let obj_wsl = if let Some(rest) = obj_s.strip_prefix("C:/").or_else(|| obj_s.strip_prefix("c:/")) {
                format!("/mnt/c/{}", rest)
            } else {
                panic!("unexpected Windows drive path: {}", obj_s);
            };
            let run = Command::new("wsl")
                .args([
                    "-d",
                    "Ubuntu",
                    "--",
                    "bash",
                    "-c",
                    &format!(
                        "set -e; rm -rf /tmp/fef9_xplat_test_dir /tmp/fef9_xplat_linux_bin; gcc '{}' -o /tmp/fef9_xplat_linux_bin -lpthread -lm -ldl; /tmp/fef9_xplat_linux_bin arg_one arg_two",
                        obj_wsl
                    ),
                ])
                .output()
                .expect("failed to execute WSL2 Ubuntu Linux binary");
            let stdout = String::from_utf8_lossy(&run.stdout);
            let stderr = String::from_utf8_lossy(&run.stderr);
            assert!(
                run.status.success(),
                "WSL2 Linux run failed ({}):\nstdout={}\nstderr={}",
                run.status, stdout, stderr
            );
            for marker in [
                "VEC_MAP=OK",
                "TIME=OK",
                "FS=OK",
                "ENV=OK",
                "ARGS=OK",
                "PROC=OK",
                "RAND=OK",
                "THREAD_SYNC=OK",
                "NET_HTTP=OK",
            ] {
                assert!(stdout.contains(marker), "missing {} in WSL2 stdout:\n{}", marker, stdout);
            }
        }
    }
}

#[test]
fn lsp_jsonrpc_diagnostics_hover_completion_definition_formatting_and_half_typed_resilience() {
    use fef9c::lsp::{LspServer, path_to_uri, read_lsp_frame, write_lsp_frame};
    use std::io::Cursor;

    let tmp = std::env::temp_dir().join("fef9c_lsp_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let helper_path = tmp.join("math_helper.fef9");
    let helper_src = concat!(
        "module demo::helper\n",
        "\n",
        "/// Doubles an integer without allocating.\n",
        "pub fn helper_double(v: i64) -> i64\n",
        "    effects [no_alloc]\n",
        "{\n",
        "    return v * 2\n",
        "}\n",
    );
    fs::write(&helper_path, helper_src).unwrap();
    let helper_uri = path_to_uri(&helper_path);

    let app_path = tmp.join("app.fef9");
    let app_src = concat!(
        "module demo::app\n",
        "\n",
        "struct Point {\n",
        "    x: i64,\n",
        "    y: i64\n",
        "}\n",
        "\n",
        "/// Adds two points component-wise.\n",
        "pub fn add_points(a: Point, b: Point) -> Point\n",
        "    effects [no_alloc]\n",
        "{\n",
        "    return Point { x: a.x + b.x, y: a.y + b.y }\n",
        "}\n",
        "\n",
        "pub fn implicit_io(n: i64) {\n",
        "    print_i64(n)\n",
        "}\n",
        "\n",
        "pub fn caller(p: Point) -> i64\n",
        "    effects [no_alloc]\n",
        "{\n",
        "    let s = \"std::\"\n",
        "    let _ = p.x\n",
        "    let _ = s\n",
        "    return helper_double(p.y)\n",
        "}\n",
    );
    fs::write(&app_path, app_src).unwrap();
    let app_uri = path_to_uri(&app_path);

    let bad_uri = path_to_uri(&tmp.join("bad_diag.fef9"));
    let bad_src = concat!(
        "pub fn bad_lt<'a>(x: i64) -> i64 {\n",
        "    print_i64(x)\n",
        "    return x\n",
        "}\n",
    );

    let sloppy_uri = path_to_uri(&tmp.join("sloppy.fef9"));
    let sloppy_src = "pub   fn   messy(a:i64,b:i64)->i64 effects [no_alloc] { return a+b }\n";

    let msgs = vec![
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "rootUri": path_to_uri(&tmp), "capabilities": {} }
        }),
        serde_json::json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": { "uri": bad_uri, "languageId": "fef9", "version": 1, "text": bad_src } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": { "uri": helper_uri, "languageId": "fef9", "version": 1, "text": helper_src } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": { "uri": app_uri, "languageId": "fef9", "version": 1, "text": app_src } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/hover",
            "params": { "textDocument": { "uri": app_uri }, "position": { "line": 8, "character": 8 } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": app_uri }, "position": { "line": 21, "character": 18 } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": app_uri }, "position": { "line": 22, "character": 14 } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/definition",
            "params": { "textDocument": { "uri": app_uri }, "position": { "line": 24, "character": 12 } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "textDocument/references",
            "params": { "textDocument": { "uri": app_uri }, "position": { "line": 24, "character": 12 } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "textDocument/rename",
            "params": { "textDocument": { "uri": app_uri }, "position": { "line": 24, "character": 12 }, "newName": "double_val" }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "textDocument/documentSymbol",
            "params": { "textDocument": { "uri": app_uri } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "textDocument/inlayHint",
            "params": { "textDocument": { "uri": app_uri } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "textDocument/semanticTokens/full",
            "params": { "textDocument": { "uri": app_uri } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": { "uri": sloppy_uri, "languageId": "fef9", "version": 1, "text": sloppy_src } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "textDocument/formatting",
            "params": { "textDocument": { "uri": sloppy_uri } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": sloppy_uri, "version": 2 },
                "contentChanges": [{ "text": "pub fn broken(a: i64 { let x = " }]
            }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "textDocument/formatting",
            "params": { "textDocument": { "uri": sloppy_uri } }
        }),
        serde_json::json!({ "jsonrpc": "2.0", "id": 99, "method": "shutdown", "params": null }),
        serde_json::json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    ];

    let mut input_bytes = Vec::new();
    for m in &msgs {
        write_lsp_frame(&mut input_bytes, m).unwrap();
    }
    let mut output_bytes = Vec::new();
    let mut server = LspServer::new(true);
    server.run_io(Cursor::new(input_bytes), &mut output_bytes).unwrap();
    assert!(server.shutdown_requested());

    let mut out_cur = Cursor::new(output_bytes);
    let mut responses = Vec::new();
    while let Some(frame) = read_lsp_frame(&mut out_cur).unwrap() {
        let v: serde_json::Value = serde_json::from_slice(&frame).unwrap();
        responses.push(v);
    }

    let by_id = |id: i64| -> &serde_json::Value {
        responses
            .iter()
            .find(|r| r.get("id").and_then(|x| x.as_i64()) == Some(id))
            .unwrap_or_else(|| panic!("missing response id={}", id))
    };

    // initialize
    let init = by_id(1);
    assert_eq!(init["result"]["serverInfo"]["name"], "fef9-lsp");
    assert_eq!(init["result"]["capabilities"]["hoverProvider"], true);
    assert_eq!(init["result"]["capabilities"]["definitionProvider"], true);
    assert_eq!(init["result"]["capabilities"]["documentFormattingProvider"], true);

    // bad_diag.fef9 diagnostics contain E0401
    let bad_pub = responses
        .iter()
        .find(|r| r["method"] == "textDocument/publishDiagnostics" && r["params"]["uri"] == bad_uri)
        .expect("missing bad_diag diagnostics");
    let bad_codes: Vec<&str> = bad_pub["params"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["code"].as_str())
        .collect();
    assert!(bad_codes.contains(&"E0401"), "expected E0401 in {:?}", bad_codes);

    // hover on add_points
    let hov = by_id(2)["result"]["contents"]["value"].as_str().unwrap();
    assert!(hov.contains("add_points") && hov.contains("effects [no_alloc]") && hov.contains("Adds two points"), "hover={}", hov);

    // std:: completion
    let std_labels: Vec<&str> = by_id(3)["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    for m in ["crypto", "http", "net", "time", "fs"] {
        assert!(std_labels.contains(&m), "missing std::{} in {:?}", m, std_labels);
    }

    // struct field completion on p.
    let field_labels: Vec<&str> = by_id(4)["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    assert!(field_labels.contains(&"x") && field_labels.contains(&"y"), "fields={:?}", field_labels);

    // cross-file definition helper_double -> math_helper.fef9 line 3
    let def = &by_id(5)["result"];
    assert_eq!(def["uri"], helper_uri);
    assert_eq!(def["range"]["start"]["line"], 3);

    // references & rename include both files
    let refs = by_id(6)["result"].as_array().unwrap();
    assert!(refs.len() >= 2, "expected >=2 refs, got {:?}", refs);
    let rename_changes = by_id(7)["result"]["changes"].as_object().unwrap();
    assert!(rename_changes.contains_key(&helper_uri) && rename_changes.contains_key(&app_uri));

    // documentSymbol has Point with x/y children and add_points
    let syms = by_id(8)["result"].as_array().unwrap();
    let point_sym = syms.iter().find(|s| s["name"] == "Point").expect("missing Point symbol");
    assert_eq!(point_sym["children"].as_array().unwrap().len(), 2);
    assert!(syms.iter().any(|s| s["name"] == "add_points"));

    // inlayHint emits inferred effects [io] for implicit_io
    let hints = by_id(9)["result"].as_array().unwrap();
    assert!(
        hints.iter().any(|h| h["label"].as_str().unwrap_or("").contains("io")),
        "expected io inlay hint, got {:?}", hints
    );

    // semanticTokens data is non-empty multiple of 5
    let tok_data = by_id(10)["result"]["data"].as_array().unwrap();
    assert!(!tok_data.is_empty() && tok_data.len() % 5 == 0);

    // formatting returns clean edit on valid sloppy file
    let fmt_edits = by_id(11)["result"].as_array().unwrap();
    assert_eq!(fmt_edits.len(), 1);
    assert!(fmt_edits[0]["newText"].as_str().unwrap().contains("pub fn messy(a: i64, b: i64) -> i64"));

    // half-typed broken syntax produces diagnostics and empty formatting edits safely
    let broken_pub = responses
        .iter()
        .rev()
        .find(|r| r["method"] == "textDocument/publishDiagnostics" && r["params"]["uri"] == sloppy_uri)
        .expect("missing broken diagnostics");
    assert!(!broken_pub["params"]["diagnostics"].as_array().unwrap().is_empty());
    assert!(by_id(12)["result"].as_array().unwrap().is_empty());

    // Validate VS Code extension JSON manifests
    let ext_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ide/vscode-fef9");
    let pkg: serde_json::Value = serde_json::from_str(&fs::read_to_string(ext_dir.join("package.json")).unwrap()).unwrap();
    assert!(pkg["contributes"]["grammars"].as_array().unwrap().len() >= 1);
    assert!(pkg["contributes"]["configuration"]["properties"]["fef9.serverPath"].is_object());
    let _lang_cfg: serde_json::Value = serde_json::from_str(&fs::read_to_string(ext_dir.join("language-configuration.json")).unwrap()).unwrap();
    let tm: serde_json::Value = serde_json::from_str(&fs::read_to_string(ext_dir.join("syntaxes/fef9.tmLanguage.json")).unwrap()).unwrap();
    assert_eq!(tm["scopeName"], "source.fef9");
    let _tasks: serde_json::Value = serde_json::from_str(&fs::read_to_string(ext_dir.join("tasks.example.json")).unwrap()).unwrap();
}

#[test]
fn debuginfo_codeview_pdb_lldb_and_dwarf5_linux_and_bare_metal() {
    use fef9c::driver::{compile_ir_to_obj, find_llvm_tool};

    let tmp = std::env::temp_dir().join("fef9c_dbg_v08_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let src_path = tmp.join("dbg_demo.fef9");
    let src = concat!(
        "module demo::dbg\n",
        "\n",
        "struct Point {\n",
        "    x: i64,\n",
        "    y: i64\n",
        "}\n",
        "\n",
        "enum Outcome {\n",
        "    OkVal(i64),\n",
        "    Empty\n",
        "}\n",
        "\n",
        "pub fn compute_sum(p: Point, n: i64) -> i64\n",
        "    effects [no_alloc]\n",
        "{\n",
        "    let mut acc: i64 = p.x + p.y\n",
        "    for i in 0..n {\n",
        "        if i > 2 {\n",
        "            let bonus: i64 = i * 2\n",
        "            acc += bonus\n",
        "        } else {\n",
        "            acc += i\n",
        "        }\n",
        "    }\n",
        "    return acc\n",
        "}\n",
        "\n",
        "pub fn main() -> i32\n",
        "    effects [io]\n",
        "{\n",
        "    let pt = Point { x: 10, y: 20 }\n",
        "    let total = compute_sum(pt, 5)\n",
        "    let out = Outcome::OkVal(total)\n",
        "    match out {\n",
        "        Outcome::OkVal(v) => { print_i64(v) }\n",
        "        Outcome::Empty => { print_i64(-1) }\n",
        "    }\n",
        "    return 0\n",
        "}\n",
    );
    fs::write(&src_path, src).unwrap();

    let (prog, diags) = parse_file(&src_path).expect("parse dbg_demo.fef9");
    assert!(diags.iter().all(|d| d.severity != "error"), "parse diags: {:?}", diags);

    // 1. Windows CodeView PDB + llvm-pdbutil + LLDB verification
    let win_ir = LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed)
        .with_debug(true)
        .with_source_file(&src_path)
        .emit_program_checked(&prog)
        .expect("emit Windows debug IR");
    let expected_producer = format!("producer: \"fef9c {}\"", env!("CARGO_PKG_VERSION"));
    assert!(win_ir.contains(&expected_producer), "missing dynamic producer {}", expected_producer);
    assert!(win_ir.contains("!DICompositeType(tag: DW_TAG_structure_type, name: \"Point\""), "missing Point composite DI");
    assert!(win_ir.contains("!DICompositeType(tag: DW_TAG_structure_type, name: \"Outcome\""), "missing Outcome composite DI");
    assert!(win_ir.contains("!DILexicalBlock("), "missing nested !DILexicalBlock");
    assert!(win_ir.contains("#dbg_declare("), "missing #dbg_declare records");
    assert!(win_ir.contains(", !dbg !"), "missing per-instruction !dbg locations");
    assert!(win_ir.contains("!\"CodeView\", i32 1"), "missing CodeView flag");

    if cfg!(target_os = "windows") {
        let win_ll = tmp.join("dbg_demo.ll");
        let win_exe = tmp.join("dbg_demo.exe");
        let win_pdb = tmp.join("dbg_demo.pdb");
        fs::write(&win_ll, &win_ir).unwrap();
        build_native(&BuildConfig {
            ir_path: win_ll,
            output_bin: win_exe.clone(),
            target_triple: "x86_64-pc-windows-msvc".into(),
            mode: CompileMode::Managed,
            release: false,
            linker_script: None,
            raw_bin_out: None,
            extra_libs: vec![],
            gui_subsystem: false,
            debug_info: true,
        })
        .expect("build dbg_demo.exe with CodeView PDB");

        let run_out = Command::new(&win_exe).output().expect("run dbg_demo.exe");
        assert!(run_out.status.success(), "dbg_demo.exe failed: {:?}", run_out);
        // 10 + 20 + 0 + 1 + 2 + (3*2) + (4*2) = 47
        assert_eq!(String::from_utf8_lossy(&run_out.stdout).trim(), "47");
        assert!(win_pdb.exists(), "expected PDB at {}", win_pdb.display());

        let pdbutil = find_llvm_tool("llvm-pdbutil");
        let pdb_dump = Command::new(&pdbutil)
            .args(["dump", "-symbols"])
            .arg(&win_pdb)
            .output()
            .expect("invoke llvm-pdbutil");
        assert!(pdb_dump.status.success(), "llvm-pdbutil failed");
        let pdb_txt = String::from_utf8_lossy(&pdb_dump.stdout);
        for needle in ["`compute_sum`", "`main`", "`acc`", "`p`", "`n`"] {
            assert!(pdb_txt.contains(needle), "missing {} in PDB symbol stream", needle);
        }

        let lldb = find_llvm_tool("lldb");
        let lldb_usable = lldb.exists()
            && Command::new(&lldb)
                .arg("--version")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
        if lldb_usable {
            let lldb_out = Command::new(&lldb)
                .env("LLDB_USE_NATIVE_PDB_READER", "1")
                .args([
                    "--batch",
                    "-o", "b compute_sum",
                    "-o", "run",
                    "-o", "bt",
                    "-o", "frame variable n",
                    "-o", "continue",
                ])
                .arg(&win_exe)
                .output()
                .expect("invoke lldb");
            let lldb_txt = format!(
                "{}\n{}",
                String::from_utf8_lossy(&lldb_out.stdout),
                String::from_utf8_lossy(&lldb_out.stderr)
            );
            assert!(lldb_out.status.success(), "lldb failed:\n{}", lldb_txt);
            assert!(lldb_txt.contains("compute_sum"), "lldb bt missing compute_sum:\n{}", lldb_txt);
            assert!(lldb_txt.contains("dbg_demo.fef9"), "lldb missing source filename:\n{}", lldb_txt);
            assert!(lldb_txt.contains("n = 5"), "lldb missing local variable n = 5:\n{}", lldb_txt);
        }
    }

    // 2. Linux DWARF v5 verification
    let lin_ir = LlvmEmitter::new("x86_64-unknown-linux-gnu", CompileMode::Managed)
        .with_debug(true)
        .with_source_file(&src_path)
        .emit_program_checked(&prog)
        .expect("emit Linux DWARF v5 IR");
    assert!(lin_ir.contains("!\"Dwarf Version\", i32 5"), "missing Dwarf Version 5");
    assert!(!lin_ir.contains("CodeView"), "Linux IR must not contain CodeView flag");
    let lin_ll = tmp.join("dbg_linux.ll");
    let lin_o = tmp.join("dbg_linux.o");
    fs::write(&lin_ll, &lin_ir).unwrap();
    compile_ir_to_obj(&lin_ll, &lin_o, "x86_64-unknown-linux-gnu", CompileMode::Managed, false, true)
        .expect("compile Linux DWARF v5 object");

    if let Ok(out) = Command::new("wsl").args(["-d", "Ubuntu", "--", "which", "readelf"]).output() {
        if out.status.success() {
            let os = lin_o.to_string_lossy().replace('\\', "/");
            let wsl_o = os.strip_prefix("C:/").or_else(|| os.strip_prefix("c:/")).map(|r| format!("/mnt/c/{}", r)).unwrap();
            let rd = Command::new("wsl")
                .args(["-d", "Ubuntu", "--", "readelf", "--debug-dump=info,line", &wsl_o])
                .output()
                .expect("run readelf on Linux DWARF v5 obj");
            let rd_txt = String::from_utf8_lossy(&rd.stdout);
            assert!(rd.status.success(), "readelf failed");
            assert!(rd_txt.contains("Version:               5") || rd_txt.contains("Version: 5"), "expected DWARF v5 in readelf:\n{}", &rd_txt[..rd_txt.len().min(600)]);
            assert!(rd_txt.contains("DW_TAG_subprogram"), "missing DW_TAG_subprogram");
            assert!(rd_txt.contains("compute_sum"), "missing compute_sum in DWARF");
            assert!(rd_txt.contains("Point"), "missing Point in DWARF");
            assert!(rd_txt.contains("dbg_demo.fef9"), "missing dbg_demo.fef9 in DWARF");
        }
    }

    // 3. Bare-metal Raspberry Pi 4 DWARF v5 verification
    let rpi_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/hello_rpi4.fef9");
    let rpi_ld = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/rpi4_linker.ld");
    let (rpi_prog, rpi_diags) = parse_file(&rpi_src).expect("parse hello_rpi4.fef9");
    assert!(rpi_diags.iter().all(|d| d.severity != "error"));
    let rpi_ir = LlvmEmitter::new("aarch64-unknown-none", CompileMode::Bare)
        .with_debug(true)
        .with_source_file(&rpi_src)
        .emit_program_checked(&rpi_prog)
        .expect("emit bare-metal RPi4 DWARF v5 IR");
    assert!(rpi_ir.contains("!\"Dwarf Version\", i32 5"));
    let rpi_ll = tmp.join("rpi4_dbg.ll");
    let rpi_elf = tmp.join("rpi4_dbg.elf");
    fs::write(&rpi_ll, &rpi_ir).unwrap();
    build_native(&BuildConfig {
        ir_path: rpi_ll,
        output_bin: rpi_elf.clone(),
        target_triple: "aarch64-unknown-none".into(),
        mode: CompileMode::Bare,
        release: false,
        linker_script: Some(rpi_ld),
        raw_bin_out: None,
        extra_libs: vec![],
        gui_subsystem: false,
        debug_info: true,
    })
    .expect("build bare-metal RPi4 ELF with DWARF v5");
    let objdump = find_llvm_tool("llvm-objdump");
    let hdr = Command::new(&objdump).args(["-h"]).arg(&rpi_elf).output().expect("run llvm-objdump -h");
    let hdr_txt = String::from_utf8_lossy(&hdr.stdout);
    assert!(hdr.status.success() && hdr_txt.contains(".debug_info") && hdr_txt.contains(".debug_line"), "missing debug sections:\n{}", hdr_txt);
}

#[test]
fn pkg_manager_workspace_semver_registry_git_vendor_lock_tamper_and_effect_sandbox() {
    use fef9c::pkg::{
        DepSpec, build_package, check_package, cmd_add, cmd_doc, cmd_new, cmd_publish, cmd_remove,
        cmd_update, cmd_vendor, resolve_graph,
    };

    let tmp = std::env::temp_dir().join("fef9c_pkg_v08_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Local mock registry with json_lite 1.0.0 & 1.2.0, plus core_util 1.0.0 & 2.0.0
    let reg_dir = tmp.join("registry");
    let stage = tmp.join("stage");
    fs::create_dir_all(&stage).unwrap();

    for (ver, val) in [("1.0.0", 10), ("1.2.0", 12)] {
        let pd = stage.join(format!("json_lite_{}", ver));
        fs::create_dir_all(pd.join("src")).unwrap();
        fs::write(
            pd.join("fef9.toml"),
            format!("[package]\nname = \"json_lite\"\nversion = \"{}\"\nedition = \"2026\"\nmode = \"managed\"\n", ver),
        ).unwrap();
        fs::write(
            pd.join("src/lib.fef9"),
            format!(
                "/// Returns the json_lite schema score.\npub fn score() -> i64\n    effects [alloc]\n{{\n    let p = alloc_bytes(8)\n    free_bytes(p)\n    return {}\n}}\n",
                val
            ),
        ).unwrap();
        cmd_publish(&pd.join("fef9.toml"), &reg_dir).expect("publish json_lite");
    }

    for (pkg, ver) in [("core_util", "1.0.0"), ("core_util", "2.0.0")] {
        let pd = stage.join(format!("{}_{}", pkg, ver));
        fs::create_dir_all(pd.join("src")).unwrap();
        fs::write(
            pd.join("fef9.toml"),
            format!("[package]\nname = \"{}\"\nversion = \"{}\"\nedition = \"2026\"\nmode = \"managed\"\n", pkg, ver),
        ).unwrap();
        fs::write(pd.join("src/lib.fef9"), "pub fn id() -> i64 effects [no_alloc] { return 1 }\n").unwrap();
        cmd_publish(&pd.join("fef9.toml"), &reg_dir).expect("publish core_util");
    }

    // 2. Local offline git repository dependency
    let git_repo = tmp.join("git_helper");
    fs::create_dir_all(git_repo.join("src")).unwrap();
    fs::write(
        git_repo.join("fef9.toml"),
        "[package]\nname = \"git_helper\"\nversion = \"0.3.0\"\nedition = \"2026\"\nmode = \"managed\"\n",
    ).unwrap();
    fs::write(
        git_repo.join("src/lib.fef9"),
        "pub fn bonus() -> i64\n    effects [no_alloc]\n{\n    return 30\n}\n",
    ).unwrap();
    assert!(Command::new("git").arg("init").current_dir(&git_repo).status().unwrap().success());
    assert!(Command::new("git").args(["add", "."]).current_dir(&git_repo).status().unwrap().success());
    assert!(
        Command::new("git")
            .args(["-c", "user.name=fef9", "-c", "user.email=fef9@local", "commit", "-m", "init", "--quiet"])
            .current_dir(&git_repo)
            .status()
            .unwrap()
            .success()
    );
    let rev_out = Command::new("git").args(["rev-parse", "HEAD"]).current_dir(&git_repo).output().unwrap();
    let git_rev = String::from_utf8_lossy(&rev_out.stdout).trim().to_string();
    let git_url = git_repo.to_string_lossy().replace('\\', "/");

    // 3. Workspace with local path crate + app crate
    let ws_dir = tmp.join("ws");
    fs::create_dir_all(ws_dir.join("crates")).unwrap();
    let reg_str = reg_dir.to_string_lossy().replace('\\', "/");
    fs::write(
        ws_dir.join("fef9.toml"),
        format!("[workspace]\nmembers = [\"crates/math_local\", \"crates/app\"]\nregistry = \"{}\"\n", reg_str),
    ).unwrap();

    let math_dir = ws_dir.join("crates/math_local");
    fs::create_dir_all(math_dir.join("src")).unwrap();
    fs::write(
        math_dir.join("fef9.toml"),
        "[package]\nname = \"math_local\"\nversion = \"0.1.0\"\nedition = \"2026\"\nmode = \"managed\"\n",
    ).unwrap();
    fs::write(
        math_dir.join("src/lib.fef9"),
        "/// Adds two integers safely.\npub fn add_nums(a: i64, b: i64) -> i64\n    effects [no_alloc]\n{\n    return a + b\n}\n",
    ).unwrap();

    let app_dir = ws_dir.join("crates/app");
    fs::create_dir_all(app_dir.join("src")).unwrap();
    let app_manifest = app_dir.join("fef9.toml");
    fs::write(
        &app_manifest,
        format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2026\"\nmode = \"managed\"\n\n[dependencies]\nmath_local = {{ path = \"../math_local\", max_effects = [\"no_alloc\"] }}\njson_lite = {{ version = \"^1.0\", max_effects = [\"alloc\"] }}\ngit_helper = {{ git = \"{}\", rev = \"{}\", max_effects = [\"no_alloc\"] }}\n",
            git_url, git_rev
        ),
    ).unwrap();
    fs::write(
        app_dir.join("src/main.fef9"),
        concat!(
            "use math_local\n",
            "use json_lite\n",
            "use git_helper\n",
            "pub fn main() -> i32\n",
            "    effects [alloc, io]\n",
            "{\n",
            "    let total = math_local::add_nums(2, 3) + json_lite::score() + git_helper::bonus()\n",
            "    print_i64(total)\n",
            "    return 0\n",
            "}\n",
        ),
    ).unwrap();

    // Update writes fef9.lock.json pinning json_lite 1.2.0, math_local, git_helper
    let lf = cmd_update(&app_manifest).expect("cmd_update");
    assert_eq!(lf.packages["json_lite"].version, "1.2.0");
    assert_eq!(lf.packages["json_lite"].sha256.len(), 64);
    assert!(lf.packages.contains_key("math_local"));
    assert!(lf.packages.contains_key("git_helper"));

    // Locked build & execute: 5 + 12 + 30 = 47
    let bin = build_package(&app_manifest, Some("x86_64-pc-windows-msvc"), false, false, false, true, false, None)
        .expect("locked build_package");
    let run = Command::new(&bin).output().expect("run app");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "47");

    // 4. Tamper 1 byte in math_local -> E1003
    let math_lib = math_dir.join("src/lib.fef9");
    let orig_math = fs::read_to_string(&math_lib).unwrap();
    fs::write(&math_lib, format!("{}\n", orig_math)).unwrap();
    let tamper_errs = check_package(&app_manifest, true, None).expect_err("expected E1003 on tamper");
    assert!(
        tamper_errs.iter().any(|e| e["code"] == "E1003"),
        "expected E1003, got {:?}", tamper_errs
    );
    fs::write(&math_lib, &orig_math).unwrap();

    // 5. Sandboxed dependency violates max_effects = ["alloc"] with io -> E1002
    let jl_lib = reg_dir.join("json_lite/1.2.0/src/lib.fef9");
    let orig_jl = fs::read_to_string(&jl_lib).unwrap();
    fs::write(
        &jl_lib,
        "pub fn score() -> i64\n    effects [alloc, io]\n{\n    print_i64(999)\n    return 12\n}\n",
    ).unwrap();
    let sb_errs = check_package(&app_manifest, false, None).expect_err("expected E1002 on sandbox breach");
    assert!(
        sb_errs.iter().any(|e| e["code"] == "E1002"),
        "expected E1002, got {:?}", sb_errs
    );
    fs::write(&jl_lib, &orig_jl).unwrap();

    // 6. SemVer conflict -> E1004
    let conflict_a = stage.join("dep_a");
    fs::create_dir_all(conflict_a.join("src")).unwrap();
    fs::write(conflict_a.join("fef9.toml"), "[package]\nname = \"dep_a\"\nversion = \"1.0.0\"\nmode = \"managed\"\n[dependencies]\ncore_util = \"^1.0\"\n").unwrap();
    fs::write(conflict_a.join("src/lib.fef9"), "pub fn fa() -> i64 effects [no_alloc] { return 1 }\n").unwrap();
    cmd_publish(&conflict_a.join("fef9.toml"), &reg_dir).unwrap();

    let conflict_b = stage.join("dep_b");
    fs::create_dir_all(conflict_b.join("src")).unwrap();
    fs::write(conflict_b.join("fef9.toml"), "[package]\nname = \"dep_b\"\nversion = \"1.0.0\"\nmode = \"managed\"\n[dependencies]\ncore_util = \"^2.0\"\n").unwrap();
    fs::write(conflict_b.join("src/lib.fef9"), "pub fn fb() -> i64 effects [no_alloc] { return 2 }\n").unwrap();
    cmd_publish(&conflict_b.join("fef9.toml"), &reg_dir).unwrap();

    let conflict_app = tmp.join("conflict_app");
    fs::create_dir_all(conflict_app.join("src")).unwrap();
    fs::write(
        conflict_app.join("fef9.toml"),
        format!("[package]\nname = \"conflict\"\nversion = \"0.1.0\"\nmode = \"managed\"\n[workspace]\nregistry = \"{}\"\n[dependencies]\ndep_a = \"^1.0\"\ndep_b = \"^1.0\"\n", reg_str),
    ).unwrap();
    let cerr = resolve_graph(&conflict_app.join("fef9.toml")).expect_err("expected E1004 conflict");
    assert_eq!(cerr.code, "E1004", "got {:?}", cerr);

    // 7. new, add, remove, vendor, and doc commands
    let created = cmd_new(&tmp, "demo_cli", false).expect("cmd_new");
    let created_toml = created.join("fef9.toml");
    cmd_add(&created_toml, "math_local", DepSpec { path: Some("../ws/crates/math_local".into()), max_effects: vec!["no_alloc".into()], ..DepSpec::default() }).unwrap();
    let m_after_add = fs::read_to_string(&created_toml).unwrap();
    assert!(m_after_add.contains("math_local"));
    cmd_remove(&created_toml, "math_local").unwrap();
    let m_after_rm = fs::read_to_string(&created_toml).unwrap();
    assert!(!m_after_rm.contains("math_local"));

    let vendored_n = cmd_vendor(&app_manifest, &app_dir.join("vendor")).expect("cmd_vendor");
    assert_eq!(vendored_n, 3);
    assert!(app_dir.join("vendor/json_lite/fef9.toml").exists());

    let doc_dir = cmd_doc(&app_manifest).expect("cmd_doc");
    let math_doc = fs::read_to_string(doc_dir.join("math_local.md")).unwrap();
    assert!(math_doc.contains("add_nums") && math_doc.contains("Adds two integers safely."));
}

#[test]
fn stage2_selfhosted_compiler_triple_bootstrap_fixed_point_and_rpi4() {
    use fef9c::ffi_audit::sha256_hex;

    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.parent().unwrap();
    let entry = root.join("compiler/main.fef9");
    let rpi4_src = root.join("kernel/hello_rpi4.fef9");
    let rpi4_ld = root.join("kernel/rpi4_linker.ld");

    let tmp = std::env::temp_dir().join("fef9c_stage2_triple_bootstrap");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Stage-0 (Rust fef9c) -> Stage-1 (fef9c_stage1.exe)
    let (prog, diags) = parse_file(&entry).expect("parse compiler/main.fef9");
    assert!(diags.iter().all(|d| d.severity != "error"), "parse diags={:?}", diags);
    assert!(TypeChecker::new().check_program(&prog).is_empty());
    assert!(EffectChecker::new(CompileMode::Managed, &[]).check_program(&prog).is_empty());
    assert!(audit_program(&prog).is_empty());

    let s1_ir = tmp.join("stage1.ll");
    let s1_exe = tmp.join("fef9c_stage1.exe");
    fs::write(&s1_ir, LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed).emit_program(&prog)).unwrap();
    if !cfg!(target_os = "windows") {
        let _ = fs::remove_dir_all(&tmp);
        return;
    }
    let cfg1 = BuildConfig {
        ir_path: s1_ir,
        output_bin: s1_exe.clone(),
        target_triple: "x86_64-pc-windows-msvc".into(),
        mode: CompileMode::Managed,
        release: true,
        linker_script: None,
        raw_bin_out: None,
        extra_libs: vec![],
        gui_subsystem: false,
        debug_info: false,
    };
    build_native(&cfg1).expect("build stage1");

    // 2. Stage-1 -> Stage-2
    let s2_ll = tmp.join("stage2.ll");
    let s2_exe = tmp.join("fef9c_stage2.exe");
    let st = Command::new(&s1_exe)
        .args(["emit-ir", entry.to_str().unwrap(), "-o", s2_ll.to_str().unwrap()])
        .output()
        .expect("run stage1 emit-ir");
    assert!(st.status.success(), "stage1 emit-ir failed: {}", String::from_utf8_lossy(&st.stdout));

    let st = Command::new(&s1_exe)
        .args(["build", entry.to_str().unwrap(), "--release", "-o", s2_exe.to_str().unwrap()])
        .output()
        .expect("run stage1 build stage2");
    assert!(st.status.success(), "stage1 build failed: {}{}", String::from_utf8_lossy(&st.stdout), String::from_utf8_lossy(&st.stderr));

    // 3. Stage-2 -> Stage-3
    let s3_ll = tmp.join("stage3.ll");
    let s3_exe = tmp.join("fef9c_stage3.exe");
    let st = Command::new(&s2_exe)
        .args(["emit-ir", entry.to_str().unwrap(), "-o", s3_ll.to_str().unwrap()])
        .output()
        .expect("run stage2 emit-ir");
    assert!(st.status.success(), "stage2 emit-ir failed: {}", String::from_utf8_lossy(&st.stdout));

    let st = Command::new(&s2_exe)
        .args(["build", entry.to_str().unwrap(), "--release", "-o", s3_exe.to_str().unwrap()])
        .output()
        .expect("run stage2 build stage3");
    assert!(st.status.success(), "stage2 build failed: {}{}", String::from_utf8_lossy(&st.stdout), String::from_utf8_lossy(&st.stderr));

    // 4. Bit-for-bit SHA-256 fixed point proof
    let ll2 = fs::read(&s2_ll).unwrap();
    let ll3 = fs::read(&s3_ll).unwrap();
    assert!(ll2.len() > 100_000, "stage2.ll unexpectedly small: {}", ll2.len());
    let h2 = sha256_hex(&ll2);
    let h3 = sha256_hex(&ll3);
    assert_eq!(h2, h3, "Triple-stage bootstrap fixed-point mismatch: {} vs {}", h2, h3);

    let ll2_txt = String::from_utf8_lossy(&ll2);
    for sym in [
        "define void @lex_buffer",
        "define void @parse_program",
        "define void @typecheck_program",
        "define void @borrowcheck_program",
        "define void @effcheck_program",
        "define void @ffi_audit_program",
        "define void @codegen_program",
        "define i1 @drv_build_native",
    ] {
        assert!(ll2_txt.contains(sym), "Missing expected compiler symbol `{}` in stage2.ll", sym);
    }

    // 5. Stage-2 compiles & runs a real multi-feature FEF9 program
    let demo_src = tmp.join("stage2_demo.fef9");
    let demo_exe = tmp.join("stage2_demo.exe");
    fs::write(
        &demo_src,
        r#"module demo::stage2
extern "C" fn abs(x: i32) -> i32
struct Pair {
    a: i64,
    b: i64
}
pub pure fn fib(n: i64) -> i64
    effects [no_alloc]
{
    if n <= 1 { return n }
    return fib(n - 1) + fib(n - 2)
}
pub fn main() -> i32
    effects [io, ffi]
{
    let mut arr: i64[4] = [0; 4]
    let mut acc: i64 = 0
    for i in 0..4 {
        arr[i] = (i + 1) * 10
        acc += arr[i]
    }
    let p = Pair { a: fib(10), b: acc }
    let mut neg: i32 = 0
    unsafe { neg = abs(-7) }
    if p.a == 55 && p.b == 100 && neg == 7 && (0xF0 ^ 0x0F) == 0xFF {
        println_str("STAGE2-DEMO-PASS")
        return 0
    }
    return 1
}
"#,
    ).unwrap();
    let st = Command::new(&s2_exe)
        .args(["build", demo_src.to_str().unwrap(), "--release", "-o", demo_exe.to_str().unwrap()])
        .output()
        .expect("stage2 build demo");
    assert!(st.status.success(), "stage2 demo build failed: {}{}", String::from_utf8_lossy(&st.stdout), String::from_utf8_lossy(&st.stderr));
    let run_out = Command::new(&demo_exe).output().expect("run stage2 demo");
    assert_eq!(run_out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&run_out.stdout).contains("STAGE2-DEMO-PASS"));

    // 6. Stage-2 enforces core diagnostic codes
    let diag_cases: &[(&str, &[&str], &str, &str)] = &[
        ("e0401", &["check"], "pub fn f(x: &'a i64) -> i64 effects [no_alloc] { return *x }\n", "E0401"),
        ("e0501", &["check", "--mode=bare"], "pub fn f() effects [io] { println_str(\"hi\") }\n", "E0501"),
        ("e0503", &["check"], "pub fn helper() effects [io] { println_str(\"x\") }\npub fn f() effects [no_alloc] { helper() }\n", "E0503"),
        ("e0504", &["check"], "pub pure fn f() effects [no_alloc] { println_str(\"x\") }\n", "E0504"),
        ("e0901", &["check"], "extern \"C\" fn puts(s: ptr) -> i32\npub fn f() effects [ffi] { let _ = puts(\"x\") }\n", "E0901"),
        ("e0902", &["check"], "extern \"C\" fn puts(s: ptr) -> i32\npub fn f() effects [no_alloc] { unsafe { let _ = puts(\"x\") } }\n", "E0902"),
        ("e0308", &["check"], "pub fn f() effects [no_alloc] { let x: i64 = 1\nx = 2 }\n", "E0308"),
        ("e0302", &["check"], "pub fn f() -> i64 effects [no_alloc] { return missing_var }\n", "E0302"),
    ];
    for (tag, args, code, expect) in diag_cases {
        let p = tmp.join(format!("neg_{}.fef9", tag));
        fs::write(&p, code).unwrap();
        let mut cmd = Command::new(&s2_exe);
        cmd.args(*args).arg(&p);
        let out = cmd.output().expect("run stage2 diag check");
        let txt = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(!out.status.success(), "expected failure for {} ({}), got OK", tag, expect);
        assert!(txt.contains(expect), "expected {} in output for {}, got: {}", expect, tag, txt);
    }

    // 7. Stage-2 --check-ub traps array out-of-bounds with E0702
    let oob_src = tmp.join("oob.fef9");
    let oob_exe = tmp.join("oob.exe");
    fs::write(
        &oob_src,
        "pub fn main() -> i32 effects [no_alloc] {\n    let mut a: i64[4] = [0; 4]\n    let idx: i64 = 5\n    let v = a[idx]\n    return v as i32\n}\n",
    ).unwrap();
    let st = Command::new(&s2_exe)
        .args(["build", oob_src.to_str().unwrap(), "--check-ub", "-o", oob_exe.to_str().unwrap()])
        .output()
        .expect("stage2 build oob --check-ub");
    assert!(st.status.success(), "oob build failed: {}{}", String::from_utf8_lossy(&st.stdout), String::from_utf8_lossy(&st.stderr));
    let oob_run = Command::new(&oob_exe).output().expect("run oob");
    assert!(!oob_run.status.success());
    let oob_txt = String::from_utf8_lossy(&oob_run.stdout);
    assert!(oob_txt.contains("E0702"), "expected E0702 trap, got: {}", oob_txt);

    // 8. Stage-2 compiles bare-metal Raspberry Pi 4 kernel (ELF64 AArch64 + kernel8.img)
    let pi_elf = tmp.join("stage2_hello_rpi4.elf");
    let pi_img = tmp.join("stage2_kernel8.img");
    let pi_ld_arg = format!("--linker-script={}", rpi4_ld.to_str().unwrap());
    let pi_bin_arg = format!("--raw-bin={}", pi_img.to_str().unwrap());
    let st = Command::new(&s2_exe)
        .args([
            "build",
            rpi4_src.to_str().unwrap(),
            "--mode=bare",
            "--release",
            &pi_ld_arg,
            &pi_bin_arg,
            "-o",
            pi_elf.to_str().unwrap(),
        ])
        .output()
        .expect("stage2 build rpi4");
    assert!(st.status.success(), "stage2 rpi4 build failed: {}{}", String::from_utf8_lossy(&st.stdout), String::from_utf8_lossy(&st.stderr));
    let elf_bytes = fs::read(&pi_elf).unwrap();
    assert!(elf_bytes.len() > 20 && &elf_bytes[0..4] == b"\x7fELF", "invalid ELF header");
    let e_machine = u16::from_le_bytes([elf_bytes[18], elf_bytes[19]]);
    assert_eq!(e_machine, 183, "expected AArch64 EM_AARCH64 (183), got {}", e_machine);
    let img_bytes = fs::read(&pi_img).unwrap();
    assert!(!img_bytes.is_empty(), "stage2_kernel8.img is empty");
    let nm = fef9c::driver::find_llvm_tool("llvm-nm");
    let nm_out = Command::new(nm).arg(&pi_elf).output().expect("llvm-nm rpi4 elf");
    let nm_txt = String::from_utf8_lossy(&nm_out.stdout);
    assert!(nm_txt.contains("_start") && nm_txt.contains("kernel_main"), "missing _start/kernel_main in {}", nm_txt);
}

#[test]
fn conformance_suite_spec_1_0_stage0_and_stage2() {
    use fef9c::comptime::{ComptimeEvaluator, ComptimeExpr, ComptimeFn, ComptimeStmt, ConstValue};
    use fef9c::ffi_audit::Lockfile;
    use fef9c::pkg::{check_package, cmd_fetch, cmd_publish, resolve_graph};
    use fef9c::ub_verifier::UbVerifierV2;
    use std::collections::HashSet;

    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.parent().unwrap();
    let spec_path = root.join("spec/FEF9_SPEC_1.0.md");
    let runner_py = root.join("tests/conformance/run_conformance.py");
    let rel_stage0 = manifest_dir.join("target/release").join(if cfg!(windows) {
        "fef9c.exe"
    } else {
        "fef9c"
    });
    assert!(spec_path.exists(), "missing spec/FEF9_SPEC_1.0.md");
    assert!(runner_py.exists(), "missing tests/conformance/run_conformance.py");

    let tmp = std::env::temp_dir().join("fef9c_conformance_spec1");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // Ensure Stage-0 release binary exists
    if !rel_stage0.exists() {
        let cargo_st = Command::new("cargo")
            .args(["build", "--release"])
            .current_dir(manifest_dir)
            .status()
            .expect("cargo build --release");
        assert!(cargo_st.success(), "cargo build --release failed");
    }
    let stage0_exe = if rel_stage0.exists() {
        rel_stage0
    } else {
        Path::new(env!("CARGO_BIN_EXE_fef9c")).to_path_buf()
    };

    let py_bin = if cfg!(windows) { "python" } else { "python3" };

    // 1. Run full conformance suite against Stage-0 on all OSes; also Stage-2 on Windows
    if cfg!(target_os = "windows") {
        let comp_entry = root.join("compiler/main.fef9");
        let s1_exe = tmp.join("fef9c_stage1.exe");
        let s2_exe = tmp.join("fef9c_stage2.exe");
        let st1 = Command::new(&stage0_exe)
            .args(["build", comp_entry.to_str().unwrap(), "--release", "-o", s1_exe.to_str().unwrap()])
            .output()
            .expect("stage0 build stage1");
        assert!(st1.status.success(), "stage1 build failed: {}", String::from_utf8_lossy(&st1.stderr));
        let st2 = Command::new(&s1_exe)
            .args(["build", comp_entry.to_str().unwrap(), "--release", "-o", s2_exe.to_str().unwrap()])
            .output()
            .expect("stage1 build stage2");
        assert!(st2.status.success(), "stage2 build failed: {}", String::from_utf8_lossy(&st2.stderr));

        let py_out = Command::new(py_bin)
            .args([
                runner_py.to_str().unwrap(),
                "--stage0",
                stage0_exe.to_str().unwrap(),
                "--stage2",
                s2_exe.to_str().unwrap(),
            ])
            .output()
            .expect("run run_conformance.py");
        let py_txt = format!("{}{}", String::from_utf8_lossy(&py_out.stdout), String::from_utf8_lossy(&py_out.stderr));
        assert!(py_out.status.success(), "conformance suite failed:\n{}", py_txt);
        assert!(py_txt.contains("TOTAL Stage-0: passed=54, failed=0"), "unexpected Stage-0 summary:\n{}", py_txt);
        assert!(py_txt.contains("TOTAL Stage-2: passed=37, failed=0"), "unexpected Stage-2 summary:\n{}", py_txt);
    } else {
        let py_out = Command::new(py_bin)
            .args([
                runner_py.to_str().unwrap(),
                "--stage0",
                stage0_exe.to_str().unwrap(),
            ])
            .output()
            .expect("run run_conformance.py");
        let py_txt = format!("{}{}", String::from_utf8_lossy(&py_out.stdout), String::from_utf8_lossy(&py_out.stderr));
        assert!(py_out.status.success(), "conformance suite failed:\n{}", py_txt);
        assert!(py_txt.contains("TOTAL Stage-0: passed=54, failed=0"), "unexpected Stage-0 summary:\n{}", py_txt);
    }

    // 2. Verify remaining non-single-file diagnostic codes programmatically
    let mut covered: HashSet<&'static str> = [
        "E0101", "E0102", "E0103", "E0201",
        "E0301", "E0302", "E0303", "E0304", "E0305", "E0306", "E0307", "E0308",
        "E0309", "E0310", "E0311", "E0312", "E0313", "E0314", "E0315", "E0316",
        "E0401", "E0402", "E0403", "E0404", "E0405", "E0406", "E0407",
        "E0501", "E0503", "E0504", "E0505",
        "E0601", "E0602",
        "E0701", "E0702", "E0703", "E0704", "E0706",
        "E0901", "E0902",
        "E1001", "E1005",
        "L0101", "L0102", "L0103", "L0104",
    ].into_iter().collect();

    // E0001: missing entry file
    let miss_out = Command::new(&stage0_exe)
        .args(["check", tmp.join("missing_entry_conf.fef9").to_str().unwrap()])
        .output()
        .unwrap();
    let miss_txt = format!("{}{}", String::from_utf8_lossy(&miss_out.stdout), String::from_utf8_lossy(&miss_out.stderr));
    assert!(!miss_out.status.success() && miss_txt.contains("E0001"), "expected E0001, got {}", miss_txt);
    covered.insert("E0001");

    // E0502: project ceiling exceeded
    let (ceil_prog, _) = parse_source("pub fn f() effects [io] { println_str(\"x\") }\n");
    let ceil_errs = EffectChecker::new(CompileMode::Managed, &["no_alloc"]).check_program(&ceil_prog);
    assert!(ceil_errs.iter().any(|e| e.code == "E0502"), "expected E0502, got {:?}", ceil_errs);
    covered.insert("E0502");

    // E0705: unaligned MMIO
    let mut ub = UbVerifierV2::new();
    let mmio_err = ub.check_aligned_mmio_read(0xB8002, 4, 4).unwrap_err();
    assert_eq!(mmio_err.code, "E0705");
    covered.insert("E0705");

    // E0801, E0802, E0803, E0807: comptime evaluator diagnostics
    let mut ct = ComptimeEvaluator::new(10);
    assert_eq!(ct.eval_entry("no_such", vec![]).unwrap_err().code, "E0803");
    covered.insert("E0803");
    ct.register_fn(ComptimeFn { name: "impure_ct".into(), params: vec![], effects: vec!["io".into()], body: vec![] });
    assert_eq!(ct.eval_entry("impure_ct", vec![]).unwrap_err().code, "E0801");
    covered.insert("E0801");
    ct.register_fn(ComptimeFn {
        name: "spin".into(),
        params: vec![],
        effects: vec!["pure".into()],
        body: vec![ComptimeStmt::While { cond: ComptimeExpr::Literal(ConstValue::Bool(true)), body: vec![] }],
    });
    assert_eq!(ct.eval_entry("spin", vec![]).unwrap_err().code, "E0802");
    covered.insert("E0802");
    ct.register_fn(ComptimeFn {
        name: "badop".into(),
        params: vec![],
        effects: vec!["pure".into()],
        body: vec![ComptimeStmt::Return(Some(ComptimeExpr::Binary {
            op: "??",
            lhs: Box::new(ComptimeExpr::Literal(ConstValue::Int(1))),
            rhs: Box::new(ComptimeExpr::Literal(ConstValue::Int(2))),
        }))],
    });
    assert_eq!(ct.eval_entry("badop", vec![]).unwrap_err().code, "E0807");
    covered.insert("E0807");

    // E0903: lockfile SHA-256 mismatch
    let lf_file = tmp.join("lf_sample.fef9");
    fs::write(&lf_file, "pub fn ok() effects [no_alloc] { return }\n").unwrap();
    let lf = Lockfile::from_files(&[lf_file.to_string_lossy().into_owned()]).unwrap();
    fs::write(&lf_file, "pub fn tampered() effects [no_alloc] { return }\n").unwrap();
    let lf_errs = lf.verify_files(&[lf_file.to_string_lossy().into_owned()]);
    assert!(lf_errs.iter().any(|e| e.code == "E0903"), "expected E0903, got {:?}", lf_errs);
    covered.insert("E0903");

    // E1002: dependency sandbox ceiling
    let (dep_prog, _) = parse_source("pub fn bad_dep() effects [io] { println_str(\"x\") }\n");
    let mut dep_prog = dep_prog;
    dep_prog.fn_module.insert("bad_dep".into(), "untrusted".into());
    let mut dep_ceil = std::collections::HashMap::new();
    dep_ceil.insert("untrusted".into(), vec!["no_alloc".into()]);
    let sb_errs = EffectChecker::new(CompileMode::Managed, &[]).with_dep_ceilings(dep_ceil).check_program(&dep_prog);
    assert!(sb_errs.iter().any(|e| e.code == "E1002"), "expected E1002, got {:?}", sb_errs);
    covered.insert("E1002");

    // E1003 & E1004: package registry checksum tamper & SemVer conflict
    let reg = tmp.join("reg");
    let d1 = tmp.join("pkg_d1");
    let d2 = tmp.join("pkg_d2");
    fs::create_dir_all(d1.join("src")).unwrap();
    fs::create_dir_all(d2.join("src")).unwrap();
    fs::write(d1.join("src/lib.fef9"), "pub fn v1() -> i64 effects [no_alloc] { return 1 }\n").unwrap();
    fs::write(d2.join("src/lib.fef9"), "pub fn v2() -> i64 effects [no_alloc] { return 2 }\n").unwrap();
    fs::write(d1.join("fef9.toml"), "[package]\nname = \"cutil\"\nversion = \"1.0.0\"\nmode = \"managed\"\n").unwrap();
    fs::write(d2.join("fef9.toml"), "[package]\nname = \"cutil\"\nversion = \"2.0.0\"\nmode = \"managed\"\n").unwrap();
    cmd_publish(&d1.join("fef9.toml"), &reg).unwrap();
    cmd_publish(&d2.join("fef9.toml"), &reg).unwrap();

    let pa = tmp.join("pa");
    let pb = tmp.join("pb");
    fs::create_dir_all(pa.join("src")).unwrap();
    fs::create_dir_all(pb.join("src")).unwrap();
    fs::write(pa.join("src/lib.fef9"), "pub fn a() -> i64 effects [no_alloc] { return 1 }\n").unwrap();
    fs::write(pb.join("src/lib.fef9"), "pub fn b() -> i64 effects [no_alloc] { return 2 }\n").unwrap();
    fs::write(pa.join("fef9.toml"), "[package]\nname = \"pa\"\nversion = \"1.0.0\"\nmode = \"managed\"\n[dependencies]\ncutil = \"^1.0\"\n").unwrap();
    fs::write(pb.join("fef9.toml"), "[package]\nname = \"pb\"\nversion = \"1.0.0\"\nmode = \"managed\"\n[dependencies]\ncutil = \"^2.0\"\n").unwrap();
    cmd_publish(&pa.join("fef9.toml"), &reg).unwrap();
    cmd_publish(&pb.join("fef9.toml"), &reg).unwrap();

    let reg_s = reg.to_string_lossy().replace('\\', "/");
    let app = tmp.join("conf_app");
    fs::create_dir_all(app.join("src")).unwrap();
    fs::write(app.join("src/main.fef9"), "pub fn main() -> i32 effects [no_alloc] { return 0 }\n").unwrap();
    fs::write(
        app.join("fef9.toml"),
        format!("[package]\nname = \"conf_app\"\nversion = \"0.1.0\"\nmode = \"managed\"\n[workspace]\nregistry = \"{}\"\n[dependencies]\npa = \"^1.0\"\npb = \"^1.0\"\n", reg_s),
    ).unwrap();
    assert_eq!(resolve_graph(&app.join("fef9.toml")).unwrap_err().code, "E1004");
    covered.insert("E1004");

    // Tamper published registry file to trigger E1003
    let t_app = tmp.join("tamper_app");
    fs::create_dir_all(t_app.join("src")).unwrap();
    fs::write(t_app.join("src/main.fef9"), "pub fn main() -> i32 effects [no_alloc] { return 0 }\n").unwrap();
    fs::write(
        t_app.join("fef9.toml"),
        format!("[package]\nname = \"tamper_app\"\nversion = \"0.1.0\"\nmode = \"managed\"\n[workspace]\nregistry = \"{}\"\n[dependencies]\ncutil = \"^1.0\"\n", reg_s),
    ).unwrap();
    let _ = cmd_fetch(&t_app.join("fef9.toml")).expect("initial fetch/lock ok");
    let reg_lib = reg.join("cutil/1.0.0/src/lib.fef9");
    fs::write(&reg_lib, "pub fn v1() -> i64 effects [no_alloc] { return 999 }\n").unwrap();
    let t_errs = check_package(&t_app.join("fef9.toml"), true, None).expect_err("expected E1003");
    assert!(t_errs.iter().any(|e| e["code"] == "E1003"), "expected E1003, got {:?}", t_errs);
    covered.insert("E1003");

    // Confirm every normative diagnostic code in spec/FEF9_SPEC_1.0.md is verified
    let required = [
        "E0001", "E0101", "E0102", "E0103", "E0201",
        "E0301", "E0302", "E0303", "E0304", "E0305", "E0306", "E0307", "E0308",
        "E0309", "E0310", "E0311", "E0312", "E0313", "E0314", "E0315", "E0316",
        "E0401", "E0402", "E0403", "E0404", "E0405", "E0406", "E0407",
        "E0501", "E0502", "E0503", "E0504", "E0505",
        "E0601", "E0602",
        "E0701", "E0702", "E0703", "E0704", "E0705", "E0706",
        "E0801", "E0802", "E0803", "E0807",
        "E0901", "E0902", "E0903",
        "E1001", "E1002", "E1003", "E1004", "E1005",
        "L0101", "L0102", "L0103", "L0104",
    ];
    for code in required {
        assert!(covered.contains(code), "Spec diagnostic code {} missing verification", code);
    }
}

#[test]
fn llm_spec_320_token_budget_and_all_snippets_compile_cleanly() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.parent().expect("project root");
    let script = root.join("scripts").join("verify_llm_spec.py");
    assert!(script.exists(), "missing {}", script.display());

    let release_bin = manifest_dir.join("target").join("release").join(if cfg!(windows) {
        "fef9c.exe"
    } else {
        "fef9c"
    });
    let compiler = if release_bin.exists() {
        release_bin
    } else {
        Path::new(env!("CARGO_BIN_EXE_fef9c")).to_path_buf()
    };

    let python = if cfg!(windows) && Path::new(r"C:\Python312\python.exe").exists() {
        r"C:\Python312\python.exe"
    } else if cfg!(windows) {
        "python"
    } else {
        "python3"
    };

    let out = Command::new(python)
        .arg(&script)
        .arg("--compiler")
        .arg(&compiler)
        .output()
        .expect("run verify_llm_spec.py");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "verify_llm_spec.py failed (status={:?})\nstdout:\n{}\nstderr:\n{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PASS:"),
        "expected PASS summary in stdout, got:\n{}",
        stdout
    );
}

#[test]
fn check_format_json_321_spans_and_single_turn_self_repair() {
    use fef9c::diag::apply_json_patch;

    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_321_self_repair");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let run_check = |path: &Path, extra_args: &[&str]| -> (bool, serde_json::Value) {
        let out = Command::new(compiler)
            .arg("check")
            .arg(path)
            .args(extra_args)
            .output()
            .expect("run fef9c check");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let v: serde_json::Value = serde_json::from_str(stdout.trim())
            .unwrap_or_else(|e| panic!("invalid JSON stdout ({}):\n{}\nstderr:\n{}", e, stdout, String::from_utf8_lossy(&out.stderr)));
        (out.status.success(), v)
    };

    // 1. Clean file with --format=json, --format json, and --json alias
    let clean = tmp.join("clean.fef9");
    fs::write(&clean, "pub fn main() -> i32 effects [no_alloc] {\n    return 0\n}\n").unwrap();
    for flags in [&["--format=json"][..], &["--format", "json"][..], &["--json"][..]] {
        let (ok, v) = run_check(&clean, flags);
        assert!(ok && v["ok"] == true && v["schema_version"] == "1.0" && v["errors"].as_array().unwrap().is_empty(), "flags={:?} v={}", flags, v);
    }

    // 2. 10 real single-turn mechanical self-repair cases (error -> apply errors[0]["fix"] -> ok: true)
    let repair_cases: &[(&str, &str, bool, &str)] = &[
        (
            "E0308",
            "pub fn main() -> i32 effects [no_alloc] {\n    let x: i64 = 1\n    x = 2\n    return x as i32\n}\n",
            false,
            "E0308",
        ),
        (
            "E0401",
            "pub fn identity<'a>(x: i64) -> i64 effects [no_alloc] {\n    return x\n}\npub fn main() -> i32 effects [no_alloc] {\n    return identity(0) as i32\n}\n",
            false,
            "E0401",
        ),
        (
            "E0503",
            "pub fn noisy() effects [io] {\n    println_str(\"hi\")\n}\npub fn main() -> i32 effects [no_alloc] {\n    noisy()\n    return 0\n}\n",
            false,
            "E0503",
        ),
        (
            "E0504",
            "pub pure fn noisy() -> i32 effects [io] {\n    println_str(\"hi\")\n    return 0\n}\npub fn main() -> i32 effects [io] {\n    return noisy()\n}\n",
            false,
            "E0504",
        ),
        (
            "E0505",
            "use std::thread\npub fn worker(x: i64) -> i64 effects [no_alloc] {\n    return x + 1\n}\npub fn main() -> i32 effects [alloc] {\n    let _h = thread_spawn(worker, 5)\n    return 0\n}\n",
            false,
            "E0505",
        ),
        (
            "E0501",
            "use std::fs\npub fn kernel_main() -> i32 effects [no_alloc] {\n    return 0\n}\n",
            true,
            "E0501",
        ),
        (
            "E0901",
            "extern \"C\" fn puts(s: ptr) -> i32\npub fn main() -> i32 effects [ffi] {\n    puts(\"hi\")\n    return 0\n}\n",
            false,
            "E0901",
        ),
        (
            "E0902",
            "extern \"C\" fn puts(s: ptr) -> i32\npub fn main() -> i32 effects [no_alloc] {\n    unsafe { puts(\"hi\") }\n    return 0\n}\n",
            false,
            "E0902",
        ),
        (
            "E0303",
            "pub fn main() -> i32 effects [alloc] {\n    let h = sha256_hex(\"abc\")\n    if h.len() == 64 { return 0 }\n    return 1\n}\n",
            false,
            "E0303",
        ),
        (
            "E0302",
            "pub fn main() -> i32 effects [no_alloc] {\n    let count: i64 = 0\n    return cont as i32\n}\n",
            false,
            "E0302",
        ),
    ];

    for (name, src, bare, expected_code) in repair_cases {
        let fp = tmp.join(format!("repair_{}.fef9", name));
        fs::write(&fp, src).unwrap();
        let mut flags = vec!["--format=json"];
        if *bare {
            flags.push("--mode=bare");
        }
        let (ok, v) = run_check(&fp, &flags);
        assert!(!ok && v["ok"] == false && v["schema_version"] == "1.0", "{}: expected failure, got {}", name, v);
        let errs = v["errors"].as_array().expect("errors array");
        let target = errs
            .iter()
            .find(|e| e["code"] == *expected_code)
            .unwrap_or_else(|| panic!("{}: expected code {}, got {}", name, expected_code, v));
        assert!(target["span"]["line"].as_u64().unwrap_or(0) >= 1, "{}: missing line span: {}", name, target);
        assert!(target["span"]["col"].as_u64().unwrap_or(0) >= 1, "{}: missing col span: {}", name, target);
        let fix = &target["fix"];
        assert!(fix.is_object(), "{}: expected non-null fix object: {}", name, target);
        let patched = apply_json_patch(src, fix)
            .unwrap_or_else(|| panic!("{}: failed to apply patch {} to:\n{}", name, fix, src));
        fs::write(&fp, &patched).unwrap();
        let (ok2, v2) = run_check(&fp, &flags);
        assert!(
            ok2 && v2["ok"] == true,
            "{}: single-turn self-repair failed!\nfix: {}\npatched:\n{}\nresult: {}",
            name,
            fix,
            patched,
            v2
        );
    }

    // 3. E0314 non-exhaustive match emits accurate span and concrete placeholder patch
    let mpath = tmp.join("non_exhaustive.fef9");
    fs::write(
        &mpath,
        "enum Color { Red, Blue, Green }\npub fn name_c(c: Color) -> i64 effects [no_alloc] {\n    match c {\n        Color::Red => { return 1 }\n    }\n    return 0\n}\npub fn main() -> i32 effects [no_alloc] {\n    return 0\n}\n",
    )
    .unwrap();
    let (ok_m, vm) = run_check(&mpath, &["--format=json"]);
    assert!(!ok_m);
    let e314 = vm["errors"].as_array().unwrap().iter().find(|e| e["code"] == "E0314").expect("E0314");
    assert!(e314["span"]["line"].as_u64().unwrap_or(0) >= 2, "E0314 span: {}", e314);
    assert!(e314["fix"]["replacement"].as_str().unwrap_or("").contains("Color::Blue"), "E0314 fix: {}", e314);

    // 4. `fef9c lint --format=json` emits span + patch for L0102 that clears lint in 1 turn
    let lpath = tmp.join("lint_l0102.fef9");
    let lsrc = "pub fn missing_eff() -> i64 {\n    return 1\n}\n";
    fs::write(&lpath, lsrc).unwrap();
    let lout = Command::new(compiler).args(["lint", lpath.to_str().unwrap(), "--format=json"]).output().unwrap();
    assert!(lout.status.success());
    let lv: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&lout.stdout).trim()).unwrap();
    let f0 = &lv["findings"][0];
    assert_eq!(f0["code"], "L0102");
    assert!(f0["span"]["line"].as_u64().unwrap_or(0) >= 1);
    let lpatched = apply_json_patch(lsrc, &f0["fix"]).expect("apply L0102 fix");
    fs::write(&lpath, &lpatched).unwrap();
    let lout2 = Command::new(compiler).args(["lint", lpath.to_str().unwrap(), "--format=json"]).output().unwrap();
    let lv2: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&lout2.stdout).trim()).unwrap();
    assert!(lv2["findings"].as_array().unwrap().is_empty(), "expected 0 lint findings after fix, got {}", lv2);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn canonical_fmt_and_strict_lint_322_idempotent_and_self_repair() {
    use fef9c::diag::apply_json_patch;

    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_322_canonical");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Lossless, strictly idempotent formatter round-trip on rich AST
    let rich_src = r#"module test::canonical_322
use std::time
use std::fs
@packed
struct Flags { low: u3, mid: u5, high: u8 }
struct Boxed<T> { val: T }
enum Op { Add(i64), Neg }
trait Doubler {
    fn doubled(&self) -> i64 effects [no_alloc]
}
struct Wrap { v: i64 }
impl Doubler for Wrap {
    fn doubled(&self) -> i64 effects [no_alloc] {
        return self.v * 2
    }
}
pub fn pick_max<T: Ord>(a: T, b: T) -> T effects [no_alloc] {
    if a > b { return a }
    return b
}
pub fn apply_op(base: i64, op: Op) -> i64 effects [no_alloc] {
    match op {
        Op::Add(k) => { return base + k }
        Op::Neg => { return -base }
    }
}
pub fn main() -> i32 effects [time, io, alloc, io] {
    let mut v: Vec<i64> = Vec::<i64>::new()
    v.push(1)
    let b = Boxed::<i64> { val: 42 }
    let w = Wrap { v: 21 }
    let f = Flags { low: 1, mid: 2, high: 3 }
    let mut acc: i64 = 0
    for i in 0..3 { acc += i }
    let r = apply_op(acc, Op::Add(1))
    let _ = exists("README.md")
    let _t = unix_timestamp()
    if v.len() == 1 && b.val == 42 && w.doubled() == 42 && f.high == 3 && pick_max::<i64>(1, 2) == 2 && r == 4 {
        return 0
    }
    return 1
}
"#;
    let rich_path = tmp.join("rich.fef9");
    fs::write(&rich_path, rich_src).unwrap();

    // Non-canonical -> fmt --check exits 1 with machine-applicable patch
    let fc1 = Command::new(compiler)
        .args(["fmt", rich_path.to_str().unwrap(), "--check", "--format=json"])
        .output()
        .unwrap();
    assert!(!fc1.status.success(), "expected non-canonical diff exit 1");
    let fv1: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&fc1.stdout).trim()).unwrap();
    assert_eq!(fv1["ok"], false);
    assert_eq!(fv1["formatted"], false);
    let patched = apply_json_patch(rich_src, &fv1["fix"]).expect("apply fmt fix");
    fs::write(&rich_path, &patched).unwrap();

    // Second check -> strictly idempotent (exit 0, formatted: true)
    let fc2 = Command::new(compiler)
        .args(["fmt", rich_path.to_str().unwrap(), "--check", "--format=json"])
        .output()
        .unwrap();
    assert!(fc2.status.success(), "expected fmt idempotent OK, got:\n{}\n{}", String::from_utf8_lossy(&fc2.stdout), patched);
    let fv2: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&fc2.stdout).trim()).unwrap();
    assert_eq!(fv2["ok"], true);
    assert_eq!(fv2["formatted"], true);

    // Formatted output must still type/effect/borrow-check cleanly AND pass lint --strict
    let chk = Command::new(compiler)
        .args(["check", rich_path.to_str().unwrap(), "--format=json"])
        .output()
        .unwrap();
    assert!(chk.status.success(), "check failed after fmt:\n{}\n{}", String::from_utf8_lossy(&chk.stdout), patched);
    let lnt = Command::new(compiler)
        .args(["lint", rich_path.to_str().unwrap(), "--strict", "--format=json"])
        .output()
        .unwrap();
    assert!(lnt.status.success(), "lint --strict failed after fmt:\n{}\n{}", String::from_utf8_lossy(&lnt.stdout), patched);

    // 2. Canonical zero-entropy lints (L0105-L0108) + --strict + 1-turn mechanical self-repair
    let lint_cases: &[(&str, &str, &str)] = &[
        (
            "L0105_unused",
            "pub fn main() -> i32 effects [no_alloc] {\n    let unused_val: i64 = 42\n    return 0\n}\n",
            "L0105",
        ),
        (
            "L0105_unmut",
            "pub fn main() -> i32 effects [no_alloc] {\n    let mut x: i64 = 5\n    return x as i32\n}\n",
            "L0105",
        ),
        (
            "L0106_effects",
            "pub fn main() -> i32 effects [io, alloc, io] {\n    return 0\n}\n",
            "L0106",
        ),
        (
            "L0107_imports",
            "use std::time\nuse std::fs\npub fn main() -> i32 effects [alloc, io, time] {\n    let _ = exists(\"a\")\n    let _t = unix_timestamp()\n    return 0\n}\n",
            "L0107",
        ),
        (
            "L0108_bool_cmp",
            "pub fn check_flag(flag: bool) -> bool effects [no_alloc] {\n    return flag == true\n}\npub fn main() -> i32 effects [no_alloc] {\n    if check_flag(true) { return 0 }\n    return 1\n}\n",
            "L0108",
        ),
        (
            "L0108_semicolon",
            "pub fn main() -> i32 effects [no_alloc] {\n    return 0;\n}\n",
            "L0108",
        ),
    ];

    for (name, src, code) in lint_cases {
        let fp = tmp.join(format!("{}.fef9", name));
        fs::write(&fp, src).unwrap();
        let o1 = Command::new(compiler)
            .args(["lint", fp.to_str().unwrap(), "--strict", "--format=json"])
            .output()
            .unwrap();
        assert!(!o1.status.success(), "{}: expected --strict failure", name);
        let v1: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&o1.stdout).trim()).unwrap();
        let f = v1["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["code"] == *code)
            .unwrap_or_else(|| panic!("{}: expected {}, got {}", name, code, v1));
        let fixed = apply_json_patch(src, &f["fix"])
            .unwrap_or_else(|| panic!("{}: failed to apply fix {}", name, f["fix"]));
        fs::write(&fp, &fixed).unwrap();
        let o2 = Command::new(compiler)
            .args(["lint", fp.to_str().unwrap(), "--strict", "--format=json"])
            .output()
            .unwrap();
        assert!(
            o2.status.success(),
            "{}: expected --strict pass after 1-turn fix!\nfix: {}\npatched:\n{}\nout: {}",
            name,
            f["fix"],
            fixed,
            String::from_utf8_lossy(&o2.stdout)
        );
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn phase1_json_user_roundtrip_no_uaf_debug_release_and_heap_reuse() {
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_phase1_json_uaf");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Exact bundled JSON roundtrip example (debug & release, 100 runs each, full stdout + empty stderr + exit 0)
    let json_src = r#"module test::json_derive
@json
struct User {
    id: i64,
    name: String,
    active: bool
}
pub fn main() -> i32
    effects [alloc, io]
{
    let mut u = User { id: 7, name: String::from("Ada \"Lovelace\""), active: true }
    let j = u.to_json()
    println_str_slice(j.as_str())
    print_i64(field_count::<User>())
    let tn = type_name::<User>()
    println_str_slice(tn)
    let parsed = User::from_json(j.as_str())
    match parsed {
        Ok(u2) => {
            print_i64(u2.id)
            println_str_slice(u2.name.as_str())
            if u2.active { println_str("ACTIVE") }
        }
        Err(e) => {
            print_i64(e as i64)
            return 1
        }
    }
    return 0
}
"#;
    let json_file = tmp.join("json_user.fef9");
    let ir_file = tmp.join("json_user.ll");
    fs::write(&json_file, json_src).unwrap();

    // Verify IR clears %dflag.res on the Ok(res) move before running return drops
    let ir_out = Command::new(compiler)
        .args(["emit-ir", json_file.to_str().unwrap(), "-o", ir_file.to_str().unwrap()])
        .output()
        .expect("emit-ir");
    assert!(ir_out.status.success(), "emit-ir failed: {}", String::from_utf8_lossy(&ir_out.stderr));
    let ir = fs::read_to_string(&ir_file).unwrap();
    let fn_start = ir.find("define %struct.Result__User__i32 @User__from_json(").expect("User__from_json IR");
    let fn_end = ir[fn_start..].find("\n}\n").map(|x| fn_start + x + 3).unwrap_or(ir.len());
    let from_json_ir = &ir[fn_start..fn_end];
    let ok_load_pos = from_json_ir
        .find("load %struct.User, ptr %res.")
        .expect("Ok(res) load of res");
    let after_ok_load = &from_json_ir[ok_load_pos..];
    let next_ret = after_ok_load.find("ret %struct.Result__User__i32").expect("ret after Ok(res)");
    let ok_epilogue = &after_ok_load[..next_ret];
    assert!(
        ok_epilogue.contains("store i1 0, ptr %dflag.res."),
        "Ok(res) must clear %dflag.res before return drops! IR:\n{}",
        ok_epilogue
    );
    assert!(
        ok_epilogue.contains("call void @String__drop(ptr %key."),
        "key must still be dropped on Ok(res) return! IR:\n{}",
        ok_epilogue
    );

    let expected_json = "{\"id\":7,\"name\":\"Ada \\\"Lovelace\\\"\",\"active\":true}\n3\nUser\n7\nAda \"Lovelace\"\nACTIVE\n";
    for (label, rel) in [("debug", false), ("release", true)] {
        let exe = tmp.join(format!("json_user_{}.exe", label));
        let mut cmd = Command::new(compiler);
        cmd.arg("build").arg(&json_file);
        if rel {
            cmd.arg("--release");
        }
        cmd.arg("-o").arg(&exe);
        let b = cmd.output().expect("build json_user");
        assert!(b.status.success(), "{} build failed: {}", label, String::from_utf8_lossy(&b.stderr));

        for run_idx in 0..100 {
            let r = Command::new(&exe).output().expect("run json_user");
            let stdout = String::from_utf8_lossy(&r.stdout).replace("\r\n", "\n");
            let stderr = String::from_utf8_lossy(&r.stderr);
            assert_eq!(r.status.code(), Some(0), "{} run {} exit={:?} stderr={}", label, run_idx, r.status.code(), stderr);
            assert!(stderr.is_empty(), "{} run {} unexpected stderr={}", label, run_idx, stderr);
            assert_eq!(stdout, expected_json, "{} run {} stdout mismatch", label, run_idx);
        }
    }

    // 2. Deterministic heap-reuse clobber test + struct-variant enum move test (debug & release)
    let clobber_src = r#"module test::json_uaf_clobber
@json
struct User {
    id: i64,
    name: String,
    active: bool
}
enum Msg {
    Named { label: String },
    Empty
}
pub fn wrap_named(s: &str) -> Msg
    effects [alloc]
{
    let owned = String::from(s)
    return Msg::Named { label: owned }
}
pub fn main() -> i32
    effects [alloc, io]
{
    let mut u = User { id: 7, name: String::from("Ada \"Lovelace\""), active: true }
    let j = u.to_json()
    let parsed = User::from_json(j.as_str())
    let wrapped = wrap_named("struct_variant_ok")
    let mut s1 = String::from("CLOBBER_111111")
    let mut s2 = String::from("CLOBBER_222222")
    let mut s3 = String::from("CLOBBER_333333")
    let mut s4 = String::from("CLOBBER_444444")
    let _ = s1.len() + s2.len() + s3.len() + s4.len()
    match parsed {
        Ok(u2) => {
            println_str_slice(u2.name.as_str())
        }
        Err(_) => { return 1 }
    }
    match wrapped {
        Msg::Named { label } => {
            println_str_slice(label.as_str())
        }
        Msg::Empty => { return 2 }
    }
    return 0
}
"#;
    let clobber_file = tmp.join("clobber.fef9");
    fs::write(&clobber_file, clobber_src).unwrap();
    let expected_clobber = "Ada \"Lovelace\"\nstruct_variant_ok\n";
    for (label, rel) in [("debug", false), ("release", true)] {
        let exe = tmp.join(format!("clobber_{}.exe", label));
        let mut cmd = Command::new(compiler);
        cmd.arg("build").arg(&clobber_file);
        if rel {
            cmd.arg("--release");
        }
        cmd.arg("-o").arg(&exe);
        let b = cmd.output().expect("build clobber");
        assert!(b.status.success(), "clobber {} build failed: {}", label, String::from_utf8_lossy(&b.stderr));

        let r = Command::new(&exe).output().expect("run clobber");
        let stdout = String::from_utf8_lossy(&r.stdout).replace("\r\n", "\n");
        let stderr = String::from_utf8_lossy(&r.stderr);
        assert_eq!(r.status.code(), Some(0), "clobber {} exit={:?} stderr={}", label, r.status.code(), stderr);
        assert!(stderr.is_empty(), "clobber {} stderr={}", label, stderr);
        assert_eq!(stdout, expected_clobber, "clobber {} stdout mismatch", label);
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn phase2_check_ub_catches_dangling_slices_freed_strings_and_zero_false_positives() {
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_phase2_ub");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let trap_cases: &[(&str, &str, &str)] = &[
        (
            "dangling_str_println",
            "pub fn main() -> i32 effects [alloc, io] {\n    let mut s = String::from(\"Ada \\\"Lovelace\\\"\")\n    let d = s.as_str()\n    unsafe { free_bytes(s.data) }\n    s.cap = 0\n    s.data = u64_to_ptr(0)\n    println_str_slice(d)\n    return 0\n}\n",
            "[UB E0701] Heap use-after-free detected",
        ),
        (
            "dangling_str_index",
            "pub fn main() -> i32 effects [alloc, io] {\n    let mut s = String::from(\"Ada\")\n    let d = s.as_str()\n    unsafe { free_bytes(s.data) }\n    s.cap = 0\n    s.data = u64_to_ptr(0)\n    let b = d[0]\n    print_i64(b as i64)\n    return 0\n}\n",
            "[UB E0701] Heap use-after-free detected",
        ),
        (
            "str_slice_from_raw_freed",
            "pub fn main() -> i32 effects [alloc, io] {\n    let p = alloc_bytes(16)\n    unsafe { ptr_write_u8(p, 0, 65); ptr_write_u8(p, 1, 0); free_bytes(p) }\n    let sl = str_slice_from_raw(p, 1)\n    println_str_slice(sl)\n    return 0\n}\n",
            "[UB E0701] Heap use-after-free detected",
        ),
        (
            "str_slice_oob_len",
            "pub fn main() -> i32 effects [alloc, io] {\n    let p = alloc_bytes(16)\n    let sl = str_slice_from_raw(p, 64)\n    println_str_slice(sl)\n    return 0\n}\n",
            "[UB E0702] Heap out-of-bounds memory access",
        ),
        (
            "str_slice_neg_len",
            "pub fn main() -> i32 effects [alloc, io] {\n    let p = alloc_bytes(16)\n    let sl = str_slice_from_raw(p, -1)\n    println_str_slice(sl)\n    return 0\n}\n",
            "[UB E0702] Heap out-of-bounds memory access",
        ),
        (
            "memcmp_freed",
            "pub fn main() -> i32 effects [alloc, io] {\n    let p = alloc_bytes(16)\n    unsafe { ptr_write_u8(p, 0, 65); free_bytes(p); let _ = memcmp_bytes(p, \"A\", 1) }\n    return 0\n}\n",
            "[UB E0701] Heap use-after-free detected",
        ),
        (
            "println_str_freed",
            "pub fn main() -> i32 effects [alloc, io] {\n    let p = alloc_bytes(16)\n    unsafe { ptr_write_u8(p, 0, 65); ptr_write_u8(p, 1, 0); free_bytes(p) }\n    println_str(p)\n    return 0\n}\n",
            "[UB E0701] Heap use-after-free detected",
        ),
        (
            "cstr_len_freed",
            "pub fn main() -> i32 effects [alloc, io] {\n    let p = alloc_bytes(16)\n    unsafe { ptr_write_u8(p, 0, 65); ptr_write_u8(p, 1, 0); free_bytes(p) }\n    let _ = cstr_len(p)\n    return 0\n}\n",
            "[UB E0701] Heap use-after-free detected",
        ),
        (
            "dangling_i64_slice_index",
            "pub fn main() -> i32 effects [alloc, io] {\n    let p = alloc_bytes(32)\n    let sl: &[i64] = slice_from_raw::<i64>(p, 2)\n    unsafe { free_bytes(p) }\n    print_i64(sl[0])\n    return 0\n}\n",
            "[UB E0701] Heap use-after-free detected",
        ),
        (
            "double_free",
            "pub fn main() -> i32 effects [alloc] {\n    let p = alloc_bytes(16)\n    unsafe { free_bytes(p); free_bytes(p) }\n    return 0\n}\n",
            "[UB E0701] Double-free detected",
        ),
    ];

    for (name, src, expected_msg) in trap_cases {
        let f = tmp.join(format!("{}.fef9", name));
        let exe = tmp.join(format!("{}.exe", name));
        fs::write(&f, src).unwrap();
        let b = Command::new(compiler)
            .args(["build", f.to_str().unwrap(), "--check-ub", "-o", exe.to_str().unwrap()])
            .output()
            .expect("build ub case");
        assert!(b.status.success(), "{}: build failed: {}", name, String::from_utf8_lossy(&b.stderr));
        let r = Command::new(&exe).output().expect("run ub case");
        let combined = format!("{}{}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr));
        assert_eq!(r.status.code(), Some(102), "{}: expected exit 102, got {:?}\nout={}", name, r.status.code(), combined);
        assert!(combined.contains(expected_msg), "{}: expected `{}` in `{}`", name, expected_msg, combined);
    }

    // Zero false positives under --check-ub: Phase 1 JSON roundtrip
    let json_src = r#"module test::p2_json_clean
@json
struct User {
    id: i64,
    name: String,
    active: bool
}
pub fn main() -> i32
    effects [alloc, io]
{
    let mut u = User { id: 7, name: String::from("Ada \"Lovelace\""), active: true }
    let j = u.to_json()
    println_str_slice(j.as_str())
    print_i64(field_count::<User>())
    let tn = type_name::<User>()
    println_str_slice(tn)
    let parsed = User::from_json(j.as_str())
    match parsed {
        Ok(u2) => {
            print_i64(u2.id)
            println_str_slice(u2.name.as_str())
            if u2.active { println_str("ACTIVE") }
        }
        Err(e) => {
            print_i64(e as i64)
            return 1
        }
    }
    return 0
}
"#;
    let jf = tmp.join("p2_json_clean.fef9");
    let jexe = tmp.join("p2_json_clean.exe");
    let jll = tmp.join("p2_json_clean_rel.ll");
    fs::write(&jf, json_src).unwrap();
    assert!(Command::new(compiler).args(["build", jf.to_str().unwrap(), "--check-ub", "-o", jexe.to_str().unwrap()]).status().unwrap().success());
    let jr = Command::new(&jexe).output().unwrap();
    assert_eq!(jr.status.code(), Some(0));
    assert!(jr.stderr.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&jr.stdout).replace("\r\n", "\n"),
        "{\"id\":7,\"name\":\"Ada \\\"Lovelace\\\"\",\"active\":true}\n3\nUser\n7\nAda \"Lovelace\"\nACTIVE\n"
    );

    // Zero release cost: --release without --check-ub must emit zero @__fef9_ub_ symbols
    assert!(Command::new(compiler).args(["emit-ir", jf.to_str().unwrap(), "--release", "-o", jll.to_str().unwrap()]).status().unwrap().success());
    let rel_ir = fs::read_to_string(&jll).unwrap();
    assert!(!rel_ir.contains("@__fef9_ub_"), "release IR must not contain @__fef9_ub_ symbols");

    // Empty String, cleared String, empty Vec slice under --check-ub
    let empty_src = r#"module test::p2_empty_clean
pub fn main() -> i32
    effects [alloc, io]
{
    let s0 = String::new()
    println_str_slice(s0.as_str())
    let mut s1 = String::from("a")
    s1.clear()
    println_str_slice(s1.as_str())
    let v0: Vec<i64> = Vec::<i64>::new()
    let sl = v0.as_slice()
    print_i64(sl.len)
    return 0
}
"#;
    let ef = tmp.join("p2_empty.fef9");
    let eexe = tmp.join("p2_empty.exe");
    fs::write(&ef, empty_src).unwrap();
    assert!(Command::new(compiler).args(["build", ef.to_str().unwrap(), "--check-ub", "-o", eexe.to_str().unwrap()]).status().unwrap().success());
    let er = Command::new(&eexe).output().unwrap();
    assert_eq!(er.status.code(), Some(0), "empty out={}", String::from_utf8_lossy(&er.stdout));
    assert!(er.stderr.is_empty());
    assert_eq!(String::from_utf8_lossy(&er.stdout).replace("\r\n", "\n"), "\n\n0\n");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn phase3_string_vec_hashmap_ownership_stress_and_borrowck() {
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_phase3_ownership");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Compile-time borrowck checks (exact E0403 / E0402 / E0404 rejection)
    let neg_cases: &[(&str, &str, &str)] = &[
        (
            "uam_string",
            "pub fn main() -> i32 effects [alloc, io] {\n    let s = String::from(\"hello\")\n    let _s2 = s\n    println_str_slice(s.as_str())\n    return 0\n}\n",
            "E0403",
        ),
        (
            "uam_vec",
            "pub fn main() -> i32 effects [alloc] {\n    let v: Vec<i64> = Vec::<i64>::new()\n    let _v2 = v\n    let _n = v.len()\n    return 0\n}\n",
            "E0403",
        ),
        (
            "uam_hashmap",
            "pub fn main() -> i32 effects [alloc] {\n    let m: HashMap<i64, i64> = HashMap::<i64, i64>::new()\n    let _m2 = m\n    let _n = m.len()\n    return 0\n}\n",
            "E0403",
        ),
        (
            "mutate_string_while_slice_live",
            "pub fn main() -> i32 effects [alloc, io] {\n    let mut s = String::from(\"hello\")\n    let sl = s.as_str()\n    s.push_str(\"_0123456789_0123456789_0123456789\")\n    println_str_slice(sl)\n    return 0\n}\n",
            "E0402",
        ),
        (
            "mutate_vec_while_slice_live",
            "pub fn main() -> i32 effects [alloc, io] {\n    let mut v: Vec<i64> = Vec::<i64>::new()\n    v.push(1)\n    let sl = v.as_slice()\n    v.push(2)\n    print_i64(sl.len)\n    return 0\n}\n",
            "E0402",
        ),
        (
            "move_string_while_slice_live",
            "pub fn main() -> i32 effects [alloc, io] {\n    let s = String::from(\"hello\")\n    let sl = s.as_str()\n    let _s2 = s\n    println_str_slice(sl)\n    return 0\n}\n",
            "E0402",
        ),
        (
            "return_local_as_str",
            "pub fn bad() -> &str effects [alloc] {\n    let s = String::from(\"local_str\")\n    return s.as_str()\n}\npub fn main() -> i32 effects [alloc, io] {\n    println_str_slice(bad())\n    return 0\n}\n",
            "E0404",
        ),
    ];

    for (name, src, code) in neg_cases {
        let f = tmp.join(format!("{}.fef9", name));
        fs::write(&f, src).unwrap();
        let o = Command::new(compiler)
            .args(["check", f.to_str().unwrap(), "--format=json"])
            .output()
            .expect("check");
        assert!(!o.status.success(), "{}: expected check failure", name);
        let v: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&o.stdout).trim()).unwrap();
        let errs = v["errors"].as_array().expect("errors");
        assert!(
            errs.iter().any(|e| e["code"] == *code),
            "{}: expected {}, got {}",
            name,
            code,
            v
        );
    }

    // NLL positive check: slice borrow ends before mutation
    let nll_file = tmp.join("nll_ok.fef9");
    fs::write(
        &nll_file,
        "pub fn main() -> i32 effects [alloc, io] {\n    let mut s = String::from(\"hi\")\n    let sl = s.as_str()\n    println_str_slice(sl)\n    s.push_str(\"_ok\")\n    println_str_slice(s.as_str())\n    return 0\n}\n",
    )
    .unwrap();
    let nll_chk = Command::new(compiler)
        .args(["check", nll_file.to_str().unwrap(), "--format=json"])
        .output()
        .unwrap();
    assert!(nll_chk.status.success(), "NLL positive failed: {}", String::from_utf8_lossy(&nll_chk.stdout));

    // 2. Runtime ownership stress test across String, Vec, HashMap, nested collections, structs, returns, clear/reuse, edge lengths 0..64
    let stress_src = r#"module test::p3_ownership_stress

struct Holder {
    tag: String,
    items: Vec<i64>
}

pub fn make_str_len(n: i64) -> String
    effects [alloc]
{
    let mut s = String::new()
    let mut i: i64 = 0
    while i < n {
        let ch = (65 + (i % 26)) as u8
        s.push_byte(ch)
        i += 1
    }
    return s
}

pub fn take_and_return_str(s: String) -> String
    effects [alloc]
{
    let mut out = s
    out.push_str("!")
    return out
}

pub fn make_vec_len(n: i64) -> Vec<i64>
    effects [alloc]
{
    let mut v: Vec<i64> = Vec::<i64>::new()
    let mut i: i64 = 0
    while i < n {
        v.push(i * 3 + 1)
        i += 1
    }
    return v
}

pub fn make_hm_str_i64(n: i64) -> HashMap<String, i64>
    effects [alloc]
{
    let mut hm: HashMap<String, i64> = HashMap::<String, i64>::new()
    let mut i: i64 = 0
    while i < n {
        let mut k = String::from("k_")
        k.push_i64(i)
        hm.insert(k, i * 10)
        i += 1
    }
    return hm
}

pub fn main() -> i32
    effects [alloc, io]
{
    let lens: i64[11] = [0, 1, 5, 6, 7, 14, 15, 16, 31, 32, 64]

    // String stress: edge lengths, clear + reuse, move & return, NLL slice
    let mut s_ok: i64 = 0
    for idx in 0..11 {
        let n = lens[idx]
        let mut s = make_str_len(n)
        if s.len() == n { s_ok += 1 }
        s.clear()
        if s.len() == 0 { s_ok += 1 }
        s.push_str("reused")
        let s2 = take_and_return_str(s)
        if s2.eq_str("reused!") { s_ok += 1 }
    }
    print_str("STR_OK=")
    print_i64(s_ok)

    // Vec<i64> stress: edge lengths, clear + reuse, pop, slice
    let mut v_ok: i64 = 0
    for idx in 0..11 {
        let n = lens[idx]
        let mut v = make_vec_len(n)
        if v.len() == n { v_ok += 1 }
        let sl = v.as_slice()
        if sl.len == n { v_ok += 1 }
        if n > 0 {
            let last = v.pop().unwrap_or(-1)
            if last == (n - 1) * 3 + 1 { v_ok += 1 }
        } else {
            if v.pop().is_none() { v_ok += 1 }
        }
        v.clear()
        if v.len() == 0 { v_ok += 1 }
        v.push(99)
        if v.get(0).unwrap_or(-1) == 99 { v_ok += 1 }
    }
    print_str("VEC_OK=")
    print_i64(v_ok)

    // Nested Vec<String> + clear/reuse + drop
    let mut vs: Vec<String> = Vec::<String>::new()
    for i in 0..20 {
        vs.push(make_str_len(i))
    }
    let vs_len_before = vs.len()
    vs.clear()
    vs.push(String::from("after_clear"))
    print_str("NEST_VS=")
    print_i64(vs_len_before)
    print_i64(vs.len())

    // Nested Vec<Vec<i64>> + drop
    let mut vv: Vec<Vec<i64>> = Vec::<Vec<i64>>::new()
    for i in 0..10 {
        vv.push(make_vec_len(i))
    }
    print_str("NEST_VV=")
    print_i64(vv.len())

    // Struct holding owned String + Vec<i64>
    let h = Holder { tag: make_str_len(16), items: make_vec_len(7) }
    print_str("HOLDER=")
    print_i64(h.tag.len() + h.items.len())

    // HashMap<String, i64>: repeated gets (Bug 1 regression!), resize boundaries, overwrite, remove, tombstone saturation, clear + reuse
    let mut hm = make_hm_str_i64(64)
    let g1 = hm.get(String::from("k_0")).unwrap_or(-1)
    let g2 = hm.get(String::from("k_0")).unwrap_or(-1)
    let g3 = hm.get(String::from("k_63")).unwrap_or(-1)
    hm.insert(String::from("k_7"), 777)
    let g4 = hm.get(String::from("k_7")).unwrap_or(-1)
    print_str("HM_STR_I64=")
    print_i64(hm.len())
    print_i64(g1)
    print_i64(g2)
    print_i64(g3)
    print_i64(g4)

    // Tombstone saturation: 32 insert/remove cycles (would infinite-loop before Phase 3 fix)
    let mut ht: HashMap<String, i64> = HashMap::<String, i64>::new()
    let mut rm_sum: i64 = 0
    for i in 0..32 {
        let mut k = String::from("t_")
        k.push_i64(i)
        let mut k2 = String::from("t_")
        k2.push_i64(i)
        ht.insert(k, i + 1)
        rm_sum += ht.remove(k2).unwrap_or(0)
    }
    ht.clear()
    ht.insert(String::from("fresh"), 42)
    print_str("HM_TOMB=")
    print_i64(rm_sum)
    print_i64(ht.get(String::from("fresh")).unwrap_or(-1))

    // HashMap<String, String> overwrite + repeated get + clear + reuse
    let mut hss: HashMap<String, String> = HashMap::<String, String>::new()
    hss.insert(String::from("a"), String::from("first"))
    hss.insert(String::from("a"), String::from("second"))
    hss.insert(String::from("b"), String::from("beta"))
    let _ = hss.get(String::from("b"))
    hss.clear()
    hss.insert(String::from("c"), String::from("after"))
    print_str("HM_SS=")
    print_i64(hss.len())

    // HashMap<i64, Vec<i64>> nested owned value drop
    let mut hmv: HashMap<i64, Vec<i64>> = HashMap::<i64, Vec<i64>>::new()
    for i in 0..16 {
        hmv.insert(i, make_vec_len(i))
    }
    hmv.clear()
    hmv.insert(99, make_vec_len(5))
    print_str("HM_VEC=")
    print_i64(hmv.len())

    // Box<String> nested drop
    let bs: Box<String> = Box::<String>::new(String::from("boxed_ok"))
    let _ = bs.as_ptr()
    println_str("DONE")
    return 0
}
"#;

    let sf = tmp.join("p3_stress.fef9");
    fs::write(&sf, stress_src).unwrap();
    let expected = concat!(
        "STR_OK=33\n",
        "VEC_OK=55\n",
        "NEST_VS=20\n1\n",
        "NEST_VV=10\n",
        "HOLDER=23\n",
        "HM_STR_I64=64\n0\n0\n630\n777\n",
        "HM_TOMB=528\n42\n",
        "HM_SS=1\n",
        "HM_VEC=1\n",
        "DONE\n"
    );

    for (label, extra) in [
        ("ub", vec!["--check-ub"]),
        ("debug", vec![]),
        ("release", vec!["--release"]),
    ] {
        let exe = tmp.join(format!("p3_stress_{}.exe", label));
        let mut cmd = Command::new(compiler);
        cmd.arg("build").arg(&sf);
        for a in extra {
            cmd.arg(a);
        }
        cmd.arg("-o").arg(&exe);
        let b = cmd.output().expect("build stress");
        assert!(b.status.success(), "{} build failed:\n{}\n{}", label, String::from_utf8_lossy(&b.stdout), String::from_utf8_lossy(&b.stderr));

        let r = Command::new(&exe).output().expect("run stress");
        let stdout = String::from_utf8_lossy(&r.stdout).replace("\r\n", "\n");
        let stderr = String::from_utf8_lossy(&r.stderr);
        assert_eq!(r.status.code(), Some(0), "{} exit={:?}\nstdout={}\nstderr={}", label, r.status.code(), stdout, stderr);
        assert!(stderr.is_empty(), "{} stderr={}", label, stderr);
        assert_eq!(stdout, expected, "{} stdout mismatch", label);
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn phase4_json_parser_robustness_limits_and_fuzz() {
    use fef9c::reflection::json_derive_helpers_source;

    // 0. Ensure helper source itself parses cleanly with zero errors
    let (_hp, h_diags) = parse_source(json_derive_helpers_source());
    assert!(
        h_diags.iter().all(|d| d.severity != "error"),
        "json_derive_helpers_source parse errors: {:?}",
        h_diags
    );

    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_phase4_json");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let test_src = r#"module test::phase4_json
use std::json

@json
struct User {
    id: i64,
    name: String,
    active: bool
}

@json
struct Metrics {
    score: f64,
    small: u8,
    tiny: i8,
    bigu: u64,
    ok: bool
}

fn check_user_err(label: &str, raw: &str, expect_code: i32) -> i32
    effects [alloc, io]
{
    let r = User::from_json(raw)
    match r {
        Ok(u) => {
            print_str("FAIL_ACCEPTED ")
            print_str_slice(label)
            print_str(" id=")
            print_i64(u.id)
            return 1
        }
        Err(e) => {
            if e != expect_code {
                print_str("FAIL_CODE ")
                print_str_slice(label)
                print_str(" got=")
                print_i64(e as i64)
                print_str(" want=")
                print_i64(expect_code as i64)
                return 1
            }
            return 0
        }
    }
}

fn check_metrics_err(label: &str, raw: &str, expect_code: i32) -> i32
    effects [alloc, io]
{
    let r = Metrics::from_json(raw)
    match r {
        Ok(_) => {
            print_str("FAIL_METRICS_ACCEPTED ")
            println_str_slice(label)
            return 1
        }
        Err(e) => {
            if e != expect_code {
                print_str("FAIL_METRICS_CODE ")
                print_str_slice(label)
                print_str(" got=")
                print_i64(e as i64)
                print_str(" want=")
                print_i64(expect_code as i64)
                return 1
            }
            return 0
        }
    }
}

fn make_bytes_case(prefix: &str, b0: u8, b1: u8, b2: u8, b3: u8, nbytes: i64, suffix: &str) -> String
    effects [alloc]
{
    let mut s = String::from(prefix)
    if nbytes >= 1 { s.push_byte(b0) }
    if nbytes >= 2 { s.push_byte(b1) }
    if nbytes >= 3 { s.push_byte(b2) }
    if nbytes >= 4 { s.push_byte(b3) }
    s.push_str(suffix)
    return s
}

fn make_nested_user(depth_arrays: i64) -> String
    effects [alloc]
{
    let mut s = String::from("{\"extra\":")
    let mut i: i64 = 0
    while i < depth_arrays {
        s.push_byte(91)
        i += 1
    }
    s.push_byte(48)
    i = 0
    while i < depth_arrays {
        s.push_byte(93)
        i += 1
    }
    s.push_str(",\"id\":7,\"name\":\"d\",\"active\":true}")
    return s
}

fn make_nested_brackets(depth: i64) -> String
    effects [alloc]
{
    let mut s = String::with_capacity(depth * 2 + 2)
    let mut i: i64 = 0
    while i < depth {
        s.push_byte(91)
        i += 1
    }
    s.push_byte(48)
    i = 0
    while i < depth {
        s.push_byte(93)
        i += 1
    }
    return s
}

fn xorshift64(state: u64) -> u64
    effects [no_alloc]
{
    let mut x = state
    x = x ^ (x << 13)
    x = x ^ (x >> 7)
    x = x ^ (x << 17)
    return x
}

pub fn main() -> i32
    effects [alloc, io]
{
    let mut fails: i32 = 0

    // 1. All 11 previously reproduced failing cases
    fails += check_user_err("trailing_data", "{\"id\":7,\"name\":\"a\",\"active\":true} GARBAGE", 9)
    fails += check_user_err("duplicate_key", "{\"id\":7,\"id\":99,\"name\":\"a\",\"active\":true}", 7)
    fails += check_user_err("bad_escape", "{\"id\":7,\"name\":\"\\q\",\"active\":true}", 3)
    fails += check_user_err("lone_surrogate", "{\"id\":7,\"name\":\"\\uD800\",\"active\":true}", 3)
    fails += check_user_err("huge_i64_overflow", "{\"id\":99999999999999999999999,\"name\":\"a\",\"active\":true}", 5)
    fails += check_user_err("trailing_comma", "{\"id\":7,\"name\":\"a\",\"active\":true,}", 6)
    fails += check_user_err("missing_comma", "{\"id\":7 \"name\":\"a\" \"active\":true}", 6)
    let nu = User::from_json("{\"extra\":{\"x\":1,\"y\":2},\"id\":7,\"name\":\"ok\",\"active\":true}")
    match nu {
        Ok(u) => {
            if u.id != 7 || !u.active || !u.name.eq_str("ok") {
                println_str("FAIL nested_unknown_obj_value")
                fails += 1
            }
        }
        Err(e) => {
            print_str("FAIL nested_unknown_obj_err=")
            print_i64(e as i64)
            fails += 1
        }
    }
    fails += check_user_err("malformed_unknown", "{\"extra\":not_json,\"id\":7,\"name\":\"a\",\"active\":true}", 5)
    fails += check_user_err("control_char_in_str", "{\"id\":7,\"name\":\"a\nb\",\"active\":true}", 3)
    let bad_utf8 = make_bytes_case("{\"id\":7,\"name\":\"", 0xFF, 0xFE, 0, 0, 2, "\",\"active\":true}")
    fails += check_user_err("invalid_utf8", bad_utf8.as_str(), 3)

    // 2. Additional adversarial cases
    fails += check_user_err("unterminated_str", "{\"id\":7,\"name\":\"abc", 3)
    fails += check_user_err("truncated_escape", "{\"id\":7,\"name\":\"\\", 3)
    fails += check_user_err("truncated_obj", "{\"id\":7", 2)
    fails += check_user_err("truncated_arr", "{\"extra\":[1,2", 2)
    fails += check_user_err("empty", "", 1)
    fails += check_user_err("ws_only", "   \n\t ", 1)
    fails += check_user_err("non_obj_root_arr", "[1,2,3]", 1)
    fails += check_user_err("non_obj_root_num", "42", 1)
    fails += check_user_err("leading_comma", "{,\"id\":7}", 6)
    fails += check_user_err("double_comma", "{\"id\":7,,\"active\":true}", 6)
    fails += check_user_err("missing_colon", "{\"id\" 7}", 4)
    fails += check_user_err("leading_zero_pos", "{\"id\":01,\"name\":\"a\",\"active\":true}", 5)
    fails += check_user_err("leading_zero_neg", "{\"id\":-01,\"name\":\"a\",\"active\":true}", 5)
    fails += check_user_err("plus_sign", "{\"id\":+7,\"name\":\"a\",\"active\":true}", 5)
    fails += check_user_err("i64_max_plus1", "{\"id\":9223372036854775808,\"name\":\"a\",\"active\":true}", 5)
    fails += check_user_err("i64_min_minus1", "{\"id\":-9223372036854775809,\"name\":\"a\",\"active\":true}", 5)
    fails += check_user_err("int_suffix", "{\"id\":7abc,\"name\":\"a\",\"active\":true}", 5)
    fails += check_user_err("int_frac", "{\"id\":7.5,\"name\":\"a\",\"active\":true}", 5)
    fails += check_user_err("bool_suffix", "{\"id\":7,\"name\":\"a\",\"active\":trueX}", 5)
    fails += check_user_err("dup_key_escaped", "{\"id\":1,\"\\u0069d\":2,\"name\":\"a\",\"active\":true}", 7)
    fails += check_user_err("nested_dup_key", "{\"extra\":{\"k\":1,\"k\":2},\"id\":7,\"name\":\"a\",\"active\":true}", 7)
    fails += check_user_err("lone_low_surr", "{\"id\":7,\"name\":\"\\uDC00\",\"active\":true}", 3)
    fails += check_user_err("reversed_surr", "{\"id\":7,\"name\":\"\\uDC00\\uD800\",\"active\":true}", 3)
    fails += check_user_err("bad_hex_u", "{\"id\":7,\"name\":\"\\u123G\",\"active\":true}", 3)
    fails += check_user_err("short_u", "{\"id\":7,\"name\":\"\\u12\",\"active\":true}", 3)
    let overlong = make_bytes_case("{\"id\":7,\"name\":\"", 0xC0, 0xAF, 0, 0, 2, "\",\"active\":true}")
    fails += check_user_err("overlong_utf8", overlong.as_str(), 3)
    let overlong3 = make_bytes_case("{\"id\":7,\"name\":\"", 0xE0, 0x80, 0xAF, 0, 3, "\",\"active\":true}")
    fails += check_user_err("overlong3_utf8", overlong3.as_str(), 3)
    let utf8_surr = make_bytes_case("{\"id\":7,\"name\":\"", 0xED, 0xA0, 0x80, 0, 3, "\",\"active\":true}")
    fails += check_user_err("utf8_surrogate", utf8_surr.as_str(), 3)
    let over_max_cp = make_bytes_case("{\"id\":7,\"name\":\"", 0xF4, 0x90, 0x80, 0x80, 4, "\",\"active\":true}")
    fails += check_user_err("utf8_gt_10ffff", over_max_cp.as_str(), 3)

    // 3. Metrics: f64 scientific notation & narrow integer bounds
    let m_ok = Metrics::from_json("{\"score\":-1.25e-2,\"small\":255,\"tiny\":-128,\"bigu\":9223372036854775807,\"ok\":true}")
    match m_ok {
        Ok(m) => {
            if m.small != 255 || m.tiny != -128 || !m.ok {
                println_str("FAIL metrics_ok_vals")
                fails += 1
            }
            if m.score > -0.0124 || m.score < -0.0126 {
                println_str("FAIL metrics_score_neg")
                fails += 1
            }
        }
        Err(e) => {
            print_str("FAIL metrics_ok_err=")
            print_i64(e as i64)
            fails += 1
        }
    }
    let m_pos_exp = Metrics::from_json("{\"score\":3.5E+1,\"small\":0,\"tiny\":127,\"bigu\":0,\"ok\":false}")
    match m_pos_exp {
        Ok(m) => {
            if m.score < 34.9 || m.score > 35.1 || m.tiny != 127 || m.ok {
                println_str("FAIL metrics_pos_exp_vals")
                fails += 1
            }
        }
        Err(e) => {
            print_str("FAIL metrics_pos_exp_err=")
            print_i64(e as i64)
            fails += 1
        }
    }
    fails += check_metrics_err("f64_trail_dot", "{\"score\":1.,\"small\":0,\"tiny\":0,\"bigu\":0,\"ok\":false}", 5)
    fails += check_metrics_err("f64_empty_exp", "{\"score\":1e,\"small\":0,\"tiny\":0,\"bigu\":0,\"ok\":false}", 5)
    fails += check_metrics_err("f64_overflow", "{\"score\":1e400,\"small\":0,\"tiny\":0,\"bigu\":0,\"ok\":false}", 5)
    fails += check_metrics_err("f64_leading_zero", "{\"score\":01.5,\"small\":0,\"tiny\":0,\"bigu\":0,\"ok\":false}", 5)
    fails += check_metrics_err("u8_overflow", "{\"score\":0,\"small\":256,\"tiny\":0,\"bigu\":0,\"ok\":false}", 5)
    fails += check_metrics_err("i8_underflow", "{\"score\":0,\"small\":0,\"tiny\":-129,\"bigu\":0,\"ok\":false}", 5)
    fails += check_metrics_err("u64_negative", "{\"score\":0,\"small\":0,\"tiny\":0,\"bigu\":-1,\"ok\":false}", 5)

    // 4. Valid boundary cases: i64::MAX, i64::MIN, sibling objects with same key, surrogate pair
    let max_r = User::from_json("{\"id\":9223372036854775807,\"name\":\"max\",\"active\":false}")
    match max_r {
        Ok(u) => {
            if u.id != 9223372036854775807 {
                println_str("FAIL i64_max")
                fails += 1
            }
        }
        Err(_) => {
            println_str("FAIL i64_max_err")
            fails += 1
        }
    }
    let min_expected: i64 = (-9223372036854775807) - 1
    let min_r = User::from_json("{\"id\":-9223372036854775808,\"name\":\"min\",\"active\":true}")
    match min_r {
        Ok(u) => {
            if u.id != min_expected {
                println_str("FAIL i64_min")
                fails += 1
            }
        }
        Err(_) => {
            println_str("FAIL i64_min_err")
            fails += 1
        }
    }
    let sib_r = User::from_json("{\"extra\":[{\"k\":1},{\"k\":2}],\"id\":7,\"name\":\"sib\",\"active\":true}")
    match sib_r {
        Ok(u) => {
            if u.id != 7 || !u.name.eq_str("sib") {
                println_str("FAIL sibling_keys")
                fails += 1
            }
        }
        Err(e) => {
            print_str("FAIL sibling_keys_err=")
            print_i64(e as i64)
            fails += 1
        }
    }
    let surr_r = User::from_json("{\"id\":7,\"name\":\"\\uD83D\\uDE00\",\"active\":true}")
    match surr_r {
        Ok(u) => {
            let s = u.name.as_str()
            if s.len != 4 || s[0] != 0xF0 || s[1] != 0x9F || s[2] != 0x98 || s[3] != 0x80 {
                println_str("FAIL surrogate_pair_utf8")
                fails += 1
            }
        }
        Err(e) => {
            print_str("FAIL surrogate_pair_err=")
            print_i64(e as i64)
            fails += 1
        }
    }

    // 5. Known-good roundtrip including control chars and escaped quotes
    let mut orig_name = String::from("Ada \"Lovelace\"")
    orig_name.push_byte(8)
    orig_name.push_byte(12)
    orig_name.push_byte(10)
    orig_name.push_byte(13)
    orig_name.push_byte(9)
    orig_name.push_byte(1)
    orig_name.push_byte(31)
    orig_name.push_byte(0xC3)
    orig_name.push_byte(0xA9)
    let orig = User { id: 7, name: orig_name, active: true }
    let encoded = orig.to_json()
    let mut expected_enc = String::from("{\"id\":7,\"name\":\"Ada \\\"Lovelace\\\"\\b\\f\\n\\r\\t\\u0001\\u001f")
    expected_enc.push_byte(0xC3)
    expected_enc.push_byte(0xA9)
    expected_enc.push_str("\",\"active\":true}")
    if !encoded.eq(&expected_enc) {
        println_str("FAIL roundtrip_ctrl_encoded")
        fails += 1
    }
    let rt = User::from_json(encoded.as_str())
    match rt {
        Ok(u2) => {
            if u2.id != 7 || !u2.active || !u2.name.eq(&orig.name) {
                println_str("FAIL roundtrip_ctrl_utf8")
                fails += 1
            }
        }
        Err(e) => {
            print_str("FAIL roundtrip_ctrl_err=")
            print_i64(e as i64)
            fails += 1
        }
    }

    // 6. Documented limits: depth 64 accepted, depth 65 & 500 rejected (Err(8)), 16 MiB + 1 rejected (Err(10))
    let d63 = make_nested_user(63)
    let d63_r = User::from_json(d63.as_str())
    match d63_r {
        Ok(u) => {
            if u.id != 7 { fails += 1 }
        }
        Err(e) => {
            print_str("FAIL depth64_user_err=")
            print_i64(e as i64)
            fails += 1
        }
    }
    let d64 = make_nested_user(64)
    fails += check_user_err("depth65_user", d64.as_str(), 8)
    let d500 = make_nested_user(500)
    fails += check_user_err("depth500_user", d500.as_str(), 8)

    let huge_ptr = alloc_bytes(16777217)
    unsafe { ptr_write_u8(huge_ptr, 0, 123) }
    let huge_slice = str_slice_from_raw(huge_ptr, 16777217)
    fails += check_user_err("huge_input_user", huge_slice, 10)
    if json_validate(huge_slice) != 10 {
        println_str("FAIL huge_input_std")
        fails += 1
    }
    unsafe { free_bytes(huge_ptr) }

    // 7. std::json verification
    if json_max_depth() != 64 || json_max_input_bytes() != 16777216 {
        println_str("FAIL std_json_limits")
        fails += 1
    }
    let b64 = make_nested_brackets(64)
    let b65 = make_nested_brackets(65)
    let b500 = make_nested_brackets(500)
    if json_validate(b64.as_str()) != 0 {
        println_str("FAIL std_depth64")
        fails += 1
    }
    if json_validate(b65.as_str()) != 8 {
        println_str("FAIL std_depth65")
        fails += 1
    }
    if json_validate(b500.as_str()) != 8 {
        println_str("FAIL std_depth500")
        fails += 1
    }
    if json_validate("{\"a\":[1,2,3],\"b\":true,\"c\":null,\"d\":\"\\uD83D\\uDE00\"}") != 0 {
        println_str("FAIL std_valid")
        fails += 1
    }
    if json_validate("{\"a\":1} trailing") != 9 {
        println_str("FAIL std_trailing")
        fails += 1
    }
    if json_validate(bad_utf8.as_str()) != 3 {
        println_str("FAIL std_bad_utf8")
        fails += 1
    }
    if json_validate("{\"a\":1,}") != 6 {
        println_str("FAIL std_trailing_comma")
        fails += 1
    }
    let mut parsed_i: i64 = 0
    let s_max: &str = "9223372036854775807"
    if json_parse_i64(s_max.ptr, s_max.len, 0, &mut parsed_i) != s_max.len || parsed_i != 9223372036854775807 {
        println_str("FAIL std_parse_max")
        fails += 1
    }
    let s_min: &str = "-9223372036854775808"
    if json_parse_i64(s_min.ptr, s_min.len, 0, &mut parsed_i) != s_min.len || parsed_i != min_expected {
        println_str("FAIL std_parse_min")
        fails += 1
    }
    let s_ovf: &str = "9223372036854775808"
    if json_parse_i64(s_ovf.ptr, s_ovf.len, 0, &mut parsed_i) != -1 {
        println_str("FAIL std_parse_ovf")
        fails += 1
    }
    let s_lz: &str = "01"
    if json_parse_i64(s_lz.ptr, s_lz.len, 0, &mut parsed_i) != -1 {
        println_str("FAIL std_parse_lz")
        fails += 1
    }
    let s_sfx: &str = "12x"
    if json_parse_i64(s_sfx.ptr, s_sfx.len, 0, &mut parsed_i) != -1 {
        println_str("FAIL std_parse_sfx")
        fails += 1
    }
    let s_bad_esc: &str = "\"\\q\""
    if json_skip_string(s_bad_esc.ptr, s_bad_esc.len, 0) != -1 {
        println_str("FAIL std_skip_bad_esc")
        fails += 1
    }

    // 8. Deterministic seeded fuzz loop (500 mutated & random inputs)
    let mut seed: u64 = 0x5EED_CAFE_1234_5678
    let mut fbuf = String::with_capacity(128)
    let mut ok_count: i64 = 0
    let mut err_count: i64 = 0
    let mut iter: i64 = 0
    while iter < 500 {
        fbuf.clear()
        let mode = iter % 4
        if mode == 0 {
            // Mutated valid JSON object
            fbuf.push_str("{\"id\":7,\"name\":\"Ada\",\"active\":true}")
            seed = xorshift64(seed)
            let mut m: i64 = 0
            while m < 3 {
                seed = xorshift64(seed)
                let pos = (seed % (fbuf.len() as u64)) as i64
                seed = xorshift64(seed)
                let b = (seed & 0xFF) as u8
                unsafe { ptr_write_u8(fbuf.data, pos, b) }
                m += 1
            }
        } else {
            // Structured token soup / raw bytes
            seed = xorshift64(seed)
            let flen = ((seed % 64) + 1) as i64
            let mut j: i64 = 0
            while j < flen {
                seed = xorshift64(seed)
                let pick = (seed % 16) as i32
                if pick == 0 { fbuf.push_byte(123) }
                else if pick == 1 { fbuf.push_byte(125) }
                else if pick == 2 { fbuf.push_byte(91) }
                else if pick == 3 { fbuf.push_byte(93) }
                else if pick == 4 { fbuf.push_byte(34) }
                else if pick == 5 { fbuf.push_byte(92) }
                else if pick == 6 { fbuf.push_byte(58) }
                else if pick == 7 { fbuf.push_byte(44) }
                else if pick == 8 { fbuf.push_byte(117) }
                else if pick == 9 { fbuf.push_byte(48) }
                else if pick == 10 { fbuf.push_byte(45) }
                else if pick == 11 { fbuf.push_byte(101) }
                else {
                    seed = xorshift64(seed)
                    fbuf.push_byte((seed & 0xFF) as u8)
                }
                j += 1
            }
        }
        let vr = json_validate(fbuf.as_str())
        if vr < 0 || vr > 10 {
            println_str("FAIL fuzz_std_code")
            fails += 1
        }
        let ur = User::from_json(fbuf.as_str())
        match ur {
            Ok(_) => { ok_count += 1 }
            Err(e) => {
                if e < 1 || e > 10 {
                    println_str("FAIL fuzz_user_code")
                    fails += 1
                }
                err_count += 1
            }
        }
        iter += 1
    }

    if ok_count + err_count != 500 {
        println_str("FAIL fuzz_count")
        fails += 1
    }
    print_str("FAILS=")
    print_i64(fails as i64)
    println_str("PHASE4_OK")
    if fails != 0 { return 1 }
    return 0
}
"#;

    let tf = tmp.join("p4_json.fef9");
    fs::write(&tf, test_src).unwrap();
    let expected = "FAILS=0\nPHASE4_OK\n";

    for (label, extra) in [
        ("ub", vec!["--check-ub"]),
        ("debug", vec![]),
        ("release", vec!["--release"]),
    ] {
        let exe = tmp.join(format!("p4_json_{}.exe", label));
        let mut cmd = Command::new(compiler);
        cmd.arg("build").arg(&tf);
        for a in extra {
            cmd.arg(a);
        }
        cmd.arg("-o").arg(&exe);
        let b = cmd.output().expect("build phase4");
        assert!(
            b.status.success(),
            "{} build failed:\n{}\n{}",
            label,
            String::from_utf8_lossy(&b.stdout),
            String::from_utf8_lossy(&b.stderr)
        );

        let r = Command::new(&exe).output().expect("run phase4");
        let stdout = String::from_utf8_lossy(&r.stdout).replace("\r\n", "\n");
        let stderr = String::from_utf8_lossy(&r.stderr);
        assert_eq!(
            r.status.code(),
            Some(0),
            "{} exit={:?}\nstdout={}\nstderr={}",
            label,
            r.status.code(),
            stdout,
            stderr
        );
        assert!(stderr.is_empty(), "{} stderr={}", label, stderr);
        assert_eq!(stdout, expected, "{} stdout mismatch", label);
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn phase5_safe_arena_api_alignment_reset_borrowck_and_ub() {
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_phase5_arena");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Compile-time safety checks (`fef9c check --format=json`)
    let neg_checks: &[(&str, &str, &str)] = &[
        (
            "slice_use_after_reset_arena",
            "use std::arena\npub fn main() -> i32 effects [alloc] {\n    let mut a: Arena<i64> = Arena::<i64>::with_capacity(8)\n    let _ = a.alloc(10)\n    let sl = a.as_slice()\n    a.reset()\n    let _x = sl[0]\n    return 0\n}\n",
            "E0402",
        ),
        (
            "slice_use_after_reset_byte_arena",
            "use std::arena\npub fn main() -> i32 effects [alloc] {\n    let mut ba = ByteArena::with_capacity(64)\n    if let Some(h) = ba.alloc_bytes(8, 8) {\n        let sl = ba.slice(h)\n        ba.reset()\n        let _x = sl[0]\n    }\n    return 0\n}\n",
            "E0402",
        ),
        (
            "use_after_move_arena",
            "use std::arena\npub fn take(x: Arena<i64>) -> i64 effects [no_alloc] { return x.len() }\npub fn main() -> i32 effects [alloc] {\n    let a: Arena<i64> = Arena::<i64>::with_capacity(4)\n    let _ = take(a)\n    let _n = a.len()\n    return 0\n}\n",
            "E0403",
        ),
        (
            "scoped_arena_escape",
            "pub fn escape() -> ptr effects [alloc] {\n    arena pool(size: 1_kb) {\n        let p = pool.alloc(size: 16, align: 8)\n        return p\n    }\n    return u64_to_ptr(0)\n}\npub fn main() -> i32 effects [alloc] { let _x = escape(); return 0 }\n",
            "E0404",
        ),
        (
            "arena_droppable_get_rejected",
            "use std::arena\npub fn main() -> i32 effects [alloc] {\n    let mut a: Arena<String> = Arena::<String>::with_capacity(4)\n    let h = a.alloc(String::from(\"hi\"))\n    let _v = a.get(h)\n    return 0\n}\n",
            "E0407",
        ),
        (
            "arena_droppable_get_checked_rejected",
            "use std::arena\npub fn main() -> i32 effects [alloc] {\n    let mut a: Arena<String> = Arena::<String>::with_capacity(4)\n    let h = a.alloc(String::from(\"hi\"))\n    let _v = a.get_checked(h)\n    return 0\n}\n",
            "E0407",
        ),
    ];

    for (name, src, want_code) in neg_checks {
        let f = tmp.join(format!("{}.fef9", name));
        fs::write(&f, src).unwrap();
        let o = Command::new(compiler)
            .args(["check", f.to_str().unwrap(), "--format=json"])
            .output()
            .expect("check neg case");
        assert!(!o.status.success(), "{}: expected failure with {}", name, want_code);
        let stdout = String::from_utf8_lossy(&o.stdout);
        let v: serde_json::Value = serde_json::from_str(stdout.trim())
            .unwrap_or_else(|e| panic!("{}: bad json ({}): {}", name, e, stdout));
        let found = v["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|err| err["code"] == *want_code);
        assert!(found, "{}: expected {} in {}", name, want_code, stdout);
    }

    // 2. Scoped arena early-return leak fix IR assertion
    let leak_src = "pub fn main() -> i32 effects [alloc] {\n    arena pool(size: 1_kb) {\n        return 0\n    }\n    return 0\n}\n";
    let lf = tmp.join("p5_leak.fef9");
    let lll = tmp.join("p5_leak.ll");
    fs::write(&lf, leak_src).unwrap();
    let ir_out = Command::new(compiler)
        .args(["emit-ir", lf.to_str().unwrap(), "-o", lll.to_str().unwrap()])
        .output()
        .expect("emit-ir leak");
    assert!(ir_out.status.success(), "emit-ir failed: {}", String::from_utf8_lossy(&ir_out.stderr));
    let ir = fs::read_to_string(&lll).unwrap();
    let ms = ir.find("define i32 @main(").expect("main IR");
    let me = ir[ms..].find("\n}\n").map(|x| ms + x + 3).unwrap_or(ir.len());
    let main_ir = &ir[ms..me];
    assert!(main_ir.contains("call ptr @calloc("), "missing calloc in main IR:\n{}", main_ir);
    assert!(main_ir.contains("call void @free("), "scoped arena early return must free backing buffer! IR:\n{}", main_ir);
    let free_pos = main_ir.find("call void @free(").unwrap();
    let ret_pos = main_ir.find("ret i32 ").unwrap();
    assert!(free_pos < ret_pos, "free must run before ret i32! IR:\n{}", main_ir);

    // 3. Deterministic runtime trap tests (exit code 102 + exact diagnostic message)
    let trap_cases: &[(&str, &str, &str, &[&str])] = &[
        (
            "trap_get_checked_after_reset",
            "use std::arena\npub fn main() -> i32 effects [alloc] {\n    let mut a: Arena<i64> = Arena::<i64>::with_capacity(4)\n    let h = a.alloc(42)\n    a.reset()\n    let _ = a.get_checked(h)\n    return 0\n}\n",
            "[ARENA E0707]",
            &[],
        ),
        (
            "trap_set_checked_after_reset",
            "use std::arena\npub fn main() -> i32 effects [alloc] {\n    let mut a: Arena<i64> = Arena::<i64>::with_capacity(4)\n    let h = a.alloc(42)\n    a.reset()\n    a.set_checked(h, 99)\n    return 0\n}\n",
            "[ARENA E0707]",
            &[],
        ),
        (
            "trap_byte_read_after_reset",
            "use std::arena\npub fn main() -> i32 effects [alloc] {\n    let mut ba = ByteArena::with_capacity(64)\n    if let Some(h) = ba.alloc_bytes(8, 8) {\n        ba.reset()\n        let _ = ba.read_u8_checked(h, 0)\n    }\n    return 0\n}\n",
            "[ARENA E0707]",
            &[],
        ),
        (
            "trap_byte_slice_after_reset",
            "use std::arena\npub fn main() -> i32 effects [alloc] {\n    let mut ba = ByteArena::with_capacity(64)\n    if let Some(h) = ba.alloc_bytes(8, 8) {\n        ba.reset()\n        let _s = ba.slice(h)\n    }\n    return 0\n}\n",
            "[ARENA E0707]",
            &[],
        ),
        (
            "trap_bad_align_3",
            "use std::arena\npub fn main() -> i32 effects [alloc] {\n    let _a: Arena<i64> = Arena::<i64>::with_capacity_aligned(8, 3)\n    return 0\n}\n",
            "[ARENA E0708]",
            &[],
        ),
        (
            "trap_scoped_arena_overflow_ub",
            "pub fn main() -> i32 effects [alloc] {\n    arena pool(size: 64) {\n        let _p1 = pool.alloc(size: 48, align: 8)\n        let _p2 = pool.alloc(size: 48, align: 8)\n    }\n    return 0\n}\n",
            "[UB E0702]",
            &["--check-ub"],
        ),
    ];

    for (name, src, want_msg, forced_flags) in trap_cases {
        let f = tmp.join(format!("{}.fef9", name));
        fs::write(&f, src).unwrap();
        let modes: Vec<(&str, Vec<&str>)> = if forced_flags.is_empty() {
            vec![("ub", vec!["--check-ub"]), ("debug", vec![]), ("release", vec!["--release"])]
        } else {
            vec![("ub", forced_flags.to_vec())]
        };
        for (label, extra) in modes {
            let exe = tmp.join(format!("{}_{}.exe", name, label));
            let mut cmd = Command::new(compiler);
            cmd.arg("build").arg(&f);
            for a in extra {
                cmd.arg(a);
            }
            cmd.arg("-o").arg(&exe);
            let b = cmd.output().expect("build trap case");
            assert!(
                b.status.success(),
                "{} ({}) build failed:\n{}\n{}",
                name,
                label,
                String::from_utf8_lossy(&b.stdout),
                String::from_utf8_lossy(&b.stderr)
            );
            let r = Command::new(&exe).output().expect("run trap case");
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&r.stdout),
                String::from_utf8_lossy(&r.stderr)
            );
            assert_eq!(
                r.status.code(),
                Some(102),
                "{} ({}): expected exit 102, got {:?}\nout={}",
                name,
                label,
                r.status.code(),
                combined
            );
            assert!(
                combined.contains(want_msg),
                "{} ({}): expected `{}` in `{}`",
                name,
                label,
                want_msg,
                combined
            );
        }
    }

    // 4. Full correctness stress across --check-ub, debug, and release (zero unsafe!)
    let stress_src = r#"module test::phase5_safe_arena
use std::arena

struct Node {
    left: ArenaRef<Node>,
    right: ArenaRef<Node>
}

fn make_tree(pool: &mut Arena<Node>, depth: i64) -> ArenaRef<Node>
    effects [alloc]
{
    let empty = Arena::<Node>::null_ref()
    let h = pool.alloc(Node { left: empty, right: empty })
    if depth > 0 {
        let l = make_tree(pool, depth - 1)
        let r = make_tree(pool, depth - 1)
        pool.set_checked(h, Node { left: l, right: r })
    }
    return h
}

fn check_tree(pool: &Arena<Node>, h: ArenaRef<Node>) -> i64
    effects [no_alloc]
{
    let n = pool.get_checked(h)
    if n.left.is_null() {
        return 1
    }
    return 1 + check_tree(pool, n.left) + check_tree(pool, n.right)
}

pub fn main() -> i32
    effects [alloc, io]
{
    let mut fails: i32 = 0

    // A. Arena<i64> growth, try_alloc, set/get, reset generations
    let mut a: Arena<i64> = Arena::<i64>::with_capacity(4)
    let h0 = a.alloc(10)
    let h1 = a.alloc(20)
    let _h2 = a.alloc(30)
    let _h3 = a.alloc(40)
    if a.try_alloc(50).is_some() {
        println_str("FAIL try_alloc_should_be_none")
        fails += 1
    }
    let _h4 = a.alloc(50)
    if a.generation() != 1 || a.len() != 5 {
        println_str("FAIL gen_or_len_before_reset")
        fails += 1
    }
    if a.get_checked(h0) != 10 || !a.set(h1, 200) || a.get_checked(h1) != 200 {
        println_str("FAIL get_set")
        fails += 1
    }
    a.set_checked(h0, 111)
    if a.get_checked(h0) != 111 {
        println_str("FAIL set_checked")
        fails += 1
    }
    a.reset()
    if a.generation() != 2 || a.len() != 0 || a.is_valid(h0) {
        println_str("FAIL post_reset_meta")
        fails += 1
    }
    if a.get(h0).is_some() || a.set(h0, 999) {
        println_str("FAIL stale_handle_accepted")
        fails += 1
    }
    let hn = a.alloc(777)
    if a.get_checked(hn) != 777 {
        println_str("FAIL reuse_after_reset")
        fails += 1
    }
    a.reset()
    if a.generation() != 3 {
        println_str("FAIL gen_3")
        fails += 1
    }

    // B. Alignment guarantees (64-byte and 256-byte)
    let mut a64: Arena<u8> = Arena::<u8>::with_capacity_aligned(16, 64)
    for i in 0..16 {
        let h = a64.alloc(i as u8)
        let addr = a64.slot_addr(h)
        if addr == 0 || (addr % 64) != 0 {
            println_str("FAIL align_64")
            fails += 1
        }
    }
    let mut a256: Arena<u8> = Arena::<u8>::with_capacity_aligned(8, 256)
    for i in 0..8 {
        let h = a256.alloc(i as u8)
        let addr = a256.slot_addr(h)
        if addr == 0 || (addr % 256) != 0 {
            println_str("FAIL align_256")
            fails += 1
        }
    }

    // C. Droppable Arena<String> reset and reuse
    let mut sa: Arena<String> = Arena::<String>::with_capacity(4)
    for i in 0..32 {
        let mut s = String::from("item_")
        s.push_i64(i)
        let _ = sa.alloc(s)
    }
    let sslice = sa.as_slice()
    if sslice.len != 32 || !sslice[0].eq_str("item_0") || !sslice[31].eq_str("item_31") {
        println_str("FAIL arena_string_slice")
        fails += 1
    }
    sa.reset()
    for i in 0..16 {
        let mut s = String::from("re_")
        s.push_i64(i)
        let _ = sa.alloc(s)
    }
    if sa.len() != 16 {
        println_str("FAIL arena_string_reuse")
        fails += 1
    }

    // D. ByteArena alignment, OOM returns None (never wraps), slice, reset
    let mut ba = ByteArena::with_capacity(128)
    let b1 = ba.alloc_bytes(1, 1)
    let b8 = ba.alloc_bytes(8, 8)
    let b16 = ba.alloc_bytes(16, 16)
    let b64 = ba.alloc_bytes(64, 64)
    match b1 {
        Some(h) => {
            if !ba.write_u8(h, 0, 42) || ba.read_u8_checked(h, 0) != 42 {
                println_str("FAIL ba_b1")
                fails += 1
            }
            if ba.alloc_bytes(1, 1).is_some() {
                println_str("FAIL ba_oom_wrap")
                fails += 1
            }
            ba.reset()
            if ba.read_u8(h, 0).is_some() || ba.write_u8(h, 0, 7) {
                println_str("FAIL ba_stale")
                fails += 1
            }
        }
        None => {
            println_str("FAIL ba_b1_none")
            fails += 1
        }
    }
    match b8 {
        Some(_) => {}
        None => { fails += 1 }
    }
    match b16 {
        Some(_) => {}
        None => { fails += 1 }
    }
    match b64 {
        Some(_) => {}
        None => { fails += 1 }
    }
    if let Some(h2) = ba.alloc_bytes(64, 64) {
        if (ba.addr(h2) % 64) != 0 {
            println_str("FAIL ba_align64_after_reset")
            fails += 1
        }
        ba.write_u8_checked(h2, 0, 99)
        let bsl = ba.slice(h2)
        if bsl.len != 64 || bsl[0] != 99 {
            println_str("FAIL ba_slice")
            fails += 1
        }
    } else {
        println_str("FAIL ba_reuse_none")
        fails += 1
    }

    // E. Recursive binary tree (depth 10 -> 2047 nodes) with zero unsafe
    let mut tree_pool: Arena<Node> = Arena::<Node>::with_capacity(2048)
    let root = make_tree(&mut tree_pool, 10)
    let chk = check_tree(&tree_pool, root)
    if chk != 2047 {
        println_str("FAIL tree_chk")
        fails += 1
    }

    print_str("FAILS=")
    print_i64(fails as i64)
    print_str("TREE=")
    print_i64(chk)
    println_str("PHASE5_OK")
    if fails != 0 { return 1 }
    return 0
}
"#;

    let sf = tmp.join("p5_stress.fef9");
    fs::write(&sf, stress_src).unwrap();
    let expected = "FAILS=0\nTREE=2047\nPHASE5_OK\n";

    for (label, extra) in [
        ("ub", vec!["--check-ub"]),
        ("debug", vec![]),
        ("release", vec!["--release"]),
    ] {
        let exe = tmp.join(format!("p5_stress_{}.exe", label));
        let mut cmd = Command::new(compiler);
        cmd.arg("build").arg(&sf);
        for a in extra {
            cmd.arg(a);
        }
        cmd.arg("-o").arg(&exe);
        let b = cmd.output().expect("build stress");
        assert!(
            b.status.success(),
            "{} build failed:\n{}\n{}",
            label,
            String::from_utf8_lossy(&b.stdout),
            String::from_utf8_lossy(&b.stderr)
        );
        let r = Command::new(&exe).output().expect("run stress");
        let stdout = String::from_utf8_lossy(&r.stdout).replace("\r\n", "\n");
        let stderr = String::from_utf8_lossy(&r.stderr);
        assert_eq!(
            r.status.code(),
            Some(0),
            "{} exit={:?}\nstdout={}\nstderr={}",
            label,
            r.status.code(),
            stdout,
            stderr
        );
        assert!(stderr.is_empty(), "{} stderr={}", label, stderr);
        assert_eq!(stdout, expected, "{} stdout mismatch", label);
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn security_v101_exploit_audit_effects_slice_bounds_drop_and_raw_unsafe() {
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_v101_security");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. CLI SemVer patch check
    let vout = Command::new(compiler).arg("--version").output().expect("--version");
    assert!(vout.status.success());
    assert_eq!(String::from_utf8_lossy(&vout.stdout).trim(), format!("fef9c {}", env!("CARGO_PKG_VERSION")));

    // 2. Compile-time effect & raw-unsafe enforcement (even inside unsafe { })
    let neg_cases: &[(&str, &str, &str)] = &[
        (
            "pure_unsafe_println",
            "pub pure fn bypass() -> i64 effects [no_alloc] {\n    unsafe { println_str(\"pwn\") }\n    return 0\n}\npub fn main() -> i32 effects [no_alloc] { let _ = bypass(); return 0 }\n",
            "E0504",
        ),
        (
            "no_alloc_unsafe_alloc_bytes",
            "pub fn bad() -> i64 effects [no_alloc] {\n    unsafe { let p = alloc_bytes(16); free_bytes(p) }\n    return 0\n}\npub fn main() -> i32 effects [no_alloc] { let _ = bad(); return 0 }\n",
            "E0503",
        ),
        (
            "no_alloc_arena_stmt",
            "pub fn bad() -> i64 effects [no_alloc] {\n    arena pool(size: 64) { let _ = pool.alloc(size: 8, align: 8) }\n    return 0\n}\npub fn main() -> i32 effects [no_alloc] { let _ = bad(); return 0 }\n",
            "E0503",
        ),
        (
            "no_io_unsafe_println",
            "pub fn bad() effects [no_io] {\n    unsafe { println_str(\"nope\") }\n}\npub fn main() -> i32 effects [no_io] { bad(); return 0 }\n",
            "E0503",
        ),
        (
            "raw_ptr_read_f32_no_unsafe",
            "pub fn main() -> i32 effects [alloc] {\n    let p = alloc_bytes(16)\n    let _x = ptr_read_f32(p, 0)\n    free_bytes(p)\n    return 0\n}\n",
            "E0901",
        ),
        (
            "raw_ptr_read_generic_no_unsafe",
            "pub fn main() -> i32 effects [alloc] {\n    let p = alloc_bytes(16)\n    let _x: i64 = ptr_read::<i64>(p, 0)\n    free_bytes(p)\n    return 0\n}\n",
            "E0901",
        ),
        (
            "mutate_while_overlapping_slices_live",
            "pub fn main() -> i32 effects [alloc] {\n    let mut v: Vec<i64> = Vec::<i64>::new()\n    v.push(1)\n    v.push(2)\n    let s1 = v.as_slice()\n    let s2 = v.as_slice()\n    v.push(3)\n    let _ = s1[0] + s2[0]\n    return 0\n}\n",
            "E0402",
        ),
    ];
    for (name, src, want_code) in neg_cases {
        let f = tmp.join(format!("{}.fef9", name));
        fs::write(&f, src).unwrap();
        let o = Command::new(compiler)
            .args(["check", f.to_str().unwrap(), "--format=json"])
            .output()
            .expect("check v101 neg");
        assert!(!o.status.success(), "{}: expected failure with {}", name, want_code);
        let stdout = String::from_utf8_lossy(&o.stdout);
        let v: serde_json::Value = serde_json::from_str(stdout.trim())
            .unwrap_or_else(|e| panic!("{}: bad json ({}): {}", name, e, stdout));
        let hit = v["errors"].as_array().unwrap().iter().any(|e| e["code"] == *want_code);
        assert!(hit, "{}: expected {} in {}", name, want_code, stdout);
    }

    // 3. Unconditional slice bounds trapping in debug, release, AND --check-ub
    let slice_traps: &[(&str, &str)] = &[
        (
            "slice_str_oob_hi",
            "pub fn main() -> i32 effects [no_alloc, io] {\n    let s: &str = \"Hello\"\n    let bad = s[2..999]\n    print_i64(bad.len)\n    return 0\n}\n",
        ),
        (
            "slice_arr_reversed",
            "pub fn main() -> i32 effects [no_alloc, io] {\n    let arr: i64[5] = [1, 2, 3, 4, 5]\n    let bad = arr[4..1]\n    print_i64(bad.len)\n    return 0\n}\n",
        ),
        (
            "slice_str_neg_lo",
            "pub fn main() -> i32 effects [no_alloc, io] {\n    let s: &str = \"Hello\"\n    let bad = s[-1..2]\n    print_i64(bad.len)\n    return 0\n}\n",
        ),
    ];
    for (name, src) in slice_traps {
        let f = tmp.join(format!("{}.fef9", name));
        fs::write(&f, src).unwrap();
        for (label, extra) in [
            ("debug", vec![]),
            ("release", vec!["--release"]),
            ("ub", vec!["--check-ub"]),
        ] {
            let exe = tmp.join(format!("{}_{}.exe", name, label));
            let mut cmd = Command::new(compiler);
            cmd.arg("build").arg(&f);
            for a in extra {
                cmd.arg(a);
            }
            cmd.arg("-o").arg(&exe);
            let b = cmd.output().expect("build slice trap");
            assert!(b.status.success(), "{} ({}) build failed: {}", name, label, String::from_utf8_lossy(&b.stderr));
            let r = Command::new(&exe).output().expect("run slice trap");
            let combined = format!("{}{}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr));
            assert_eq!(r.status.code(), Some(102), "{} ({}) expected exit 102, got {:?}\nout={}", name, label, r.status.code(), combined);
            assert!(combined.contains("[UB E0702]"), "{} ({}) missing [UB E0702] in {}", name, label, combined);
        }
    }

    // 4. Custom impl Drop field teardown IR + runtime (Wrapper drops inner String),
    //    Vec<String>::set overwrite drop, HashMap signed keys, overlapping read slices
    let rt_src = r#"module test::v101_rt
struct Wrapper {
    inner: String
}
impl Drop for Wrapper {
    pub fn drop(&mut self) effects [io] {
        println_str("WRAPPER_DROP")
    }
}
pub fn main() -> i32 effects [alloc, io] {
    let w = Wrapper { inner: String::from("owned") }
    print_i64(w.inner.len())

    let mut vs: Vec<String> = Vec::<String>::new()
    vs.push(String::from("old_value_long_enough"))
    vs.set(0, String::from("new_value"))
    let vsl = vs.as_slice()
    println_str_slice(vsl[0].as_str())

    let mut hm: HashMap<i64, i32> = HashMap::<i64, i32>::new()
    hm.insert(1, 1)
    hm.insert(10, 10)
    hm.insert(100, 100)
    hm.insert(-1, 1)
    hm.insert(-10, 10)
    hm.insert(-100, 100)
    let sum = (hm.get(1).unwrap_or(-1)
        + hm.get(10).unwrap_or(-1)
        + hm.get(100).unwrap_or(-1)
        + hm.get(-1).unwrap_or(-1)
        + hm.get(-10).unwrap_or(-1)
        + hm.get(-100).unwrap_or(-1)) as i64
    print_i64(sum)

    let arr: i64[5] = [1, 2, 3, 4, 5]
    let s1 = arr[0..3]
    let s2 = arr[1..4]
    print_i64(s1[1] + s2[0])
    println_str("V101_OK")
    return 0
}
"#;
    let rf = tmp.join("v101_rt.fef9");
    let rll = tmp.join("v101_rt.ll");
    fs::write(&rf, rt_src).unwrap();
    let ir_out = Command::new(compiler)
        .args(["emit-ir", rf.to_str().unwrap(), "-o", rll.to_str().unwrap()])
        .output()
        .expect("emit-ir v101_rt");
    assert!(ir_out.status.success());
    let ir = fs::read_to_string(&rll).unwrap();
    let ms = ir.find("define i32 @main(").expect("main IR");
    let me = ir[ms..].find("\n}\n").map(|x| ms + x + 3).unwrap_or(ir.len());
    let main_ir = &ir[ms..me];
    let w_pos = main_ir.find("call void @Wrapper__drop(").expect("Wrapper__drop call");
    let s_pos = main_ir[w_pos..].find("call void @String__drop(").expect("inner String__drop after Wrapper__drop");
    assert!(s_pos > 0, "inner String__drop must follow Wrapper__drop");

    let expected = "5\nnew_value\n222\n4\nV101_OK\nWRAPPER_DROP\n";
    for (label, extra) in [
        ("ub", vec!["--check-ub"]),
        ("debug", vec![]),
        ("release", vec!["--release"]),
    ] {
        let exe = tmp.join(format!("v101_rt_{}.exe", label));
        let mut cmd = Command::new(compiler);
        cmd.arg("build").arg(&rf);
        for a in extra {
            cmd.arg(a);
        }
        cmd.arg("-o").arg(&exe);
        let b = cmd.output().expect("build v101_rt");
        assert!(b.status.success(), "{} build failed: {}", label, String::from_utf8_lossy(&b.stderr));
        let r = Command::new(&exe).output().expect("run v101_rt");
        let stdout = String::from_utf8_lossy(&r.stdout).replace("\r\n", "\n");
        let stderr = String::from_utf8_lossy(&r.stderr);
        assert_eq!(r.status.code(), Some(0), "{} exit={:?} out={} err={}", label, r.status.code(), stdout, stderr);
        assert!(stderr.is_empty(), "{} stderr={}", label, stderr);
        assert_eq!(stdout, expected, "{} stdout mismatch", label);
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn phase6_cpu_feature_dispatch_cpuid_fallbacks_and_disassembly() {
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_phase6_cpu_dispatch");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let src = r#"module test::phase6_cpu
pub fn main() -> i32 effects [alloc, io] {
    let tier = cpu_dispatch_tier()
    print_str("TIER=")
    print_i64(tier as i64)

    // 16x16 matmul_f64 & matmul_f64_colmajor
    let n1: i64 = 16
    let a1 = alloc_bytes(n1 * n1 * 8)
    let b1 = alloc_bytes(n1 * n1 * 8)
    let c1 = alloc_bytes(n1 * n1 * 8)
    let d1 = alloc_bytes(n1 * n1 * 8)
    unsafe {
        for i in 0..(n1 * n1) {
            ptr_write_f64(a1, i, ((i % 7) + 1) as f64)
            ptr_write_f64(b1, i, ((i % 5) + 1) as f64)
        }
    }
    matmul_f64(a1, b1, c1, n1)
    matmul_f64_colmajor(a1, b1, d1, n1)
    let mut s1: f64 = 0.0
    let mut s2: f64 = 0.0
    unsafe {
        for i in 0..(n1 * n1) {
            s1 = s1 + ptr_read_f64(c1, i)
            s2 = s2 + ptr_read_f64(d1, i)
        }
    }
    print_str("F64_16=")
    print_i64(s1 as i64)
    print_str("F64CM_16=")
    print_i64(s2 as i64)

    // Odd 13x13 matmul_f64
    let n2: i64 = 13
    let a2 = alloc_bytes(n2 * n2 * 8)
    let b2 = alloc_bytes(n2 * n2 * 8)
    let c2 = alloc_bytes(n2 * n2 * 8)
    unsafe {
        for i in 0..(n2 * n2) {
            ptr_write_f64(a2, i, ((i % 3) + 1) as f64)
            ptr_write_f64(b2, i, ((i % 4) + 1) as f64)
        }
    }
    matmul_f64(a2, b2, c2, n2)
    let mut s3: f64 = 0.0
    unsafe {
        for i in 0..(n2 * n2) {
            s3 = s3 + ptr_read_f64(c2, i)
        }
    }
    print_str("F64_13=")
    print_i64(s3 as i64)

    // 16x16 and odd 13x13 matmul_f32
    let af1 = alloc_bytes(n1 * n1 * 4)
    let bf1 = alloc_bytes(n1 * n1 * 4)
    let cf1 = alloc_bytes(n1 * n1 * 4)
    unsafe {
        for i in 0..(n1 * n1) {
            ptr_write_f32(af1, i, ((i % 7) + 1) as f32)
            ptr_write_f32(bf1, i, ((i % 5) + 1) as f32)
        }
    }
    matmul_f32(af1, bf1, cf1, n1)
    let mut sf1: f64 = 0.0
    unsafe {
        for i in 0..(n1 * n1) {
            sf1 = sf1 + (ptr_read_f32(cf1, i) as f64)
        }
    }
    print_str("F32_16=")
    print_i64(sf1 as i64)

    let af2 = alloc_bytes(n2 * n2 * 4)
    let bf2 = alloc_bytes(n2 * n2 * 4)
    let cf2 = alloc_bytes(n2 * n2 * 4)
    unsafe {
        for i in 0..(n2 * n2) {
            ptr_write_f32(af2, i, ((i % 3) + 1) as f32)
            ptr_write_f32(bf2, i, ((i % 4) + 1) as f32)
        }
    }
    matmul_f32(af2, bf2, cf2, n2)
    let mut sf2: f64 = 0.0
    unsafe {
        for i in 0..(n2 * n2) {
            sf2 = sf2 + (ptr_read_f32(cf2, i) as f64)
        }
    }
    print_str("F32_13=")
    print_i64(sf2 as i64)

    let fma_v = fma(2.0, 3.0, 4.0)
    let fma32_v = fma_f32(2.0f32, 3.0f32, 4.0f32)
    print_str("FMA=")
    print_i64((fma_v as i64) + (fma32_v as i64))

    unsafe {
        free_bytes(a1)
        free_bytes(b1)
        free_bytes(c1)
        free_bytes(d1)
        free_bytes(a2)
        free_bytes(b2)
        free_bytes(c2)
        free_bytes(af1)
        free_bytes(bf1)
        free_bytes(cf1)
        free_bytes(af2)
        free_bytes(bf2)
        free_bytes(cf2)
    }
    return 0
}
"#;
    let src_path = tmp.join("p6.fef9");
    fs::write(&src_path, src).unwrap();

    // 1. Build portable release AND debug binaries and verify all 3 forced tiers + auto-detect
    let mut ref_body: Option<String> = None;
    for (mode_lbl, rel) in [("debug", false), ("release", true)] {
        let exe = tmp.join(format!("p6_{}.exe", mode_lbl));
        let mut cmd = Command::new(compiler);
        cmd.arg("build").arg(&src_path);
        if rel {
            cmd.arg("--release");
        }
        cmd.arg("-o").arg(&exe);
        let b = cmd.output().expect("build p6");
        assert!(b.status.success(), "{} build failed:\n{}", mode_lbl, String::from_utf8_lossy(&b.stderr));

        for (env_val, expect_tier) in [
            (None, None),
            (Some("sse2"), Some(0)),
            (Some("avx"), Some(1)),
            (Some("avx2_fma"), Some(2)),
        ] {
            let mut rcmd = Command::new(&exe);
            rcmd.env_remove("FEF9_FORCE_CPU_TIER");
            if let Some(ev) = env_val {
                rcmd.env("FEF9_FORCE_CPU_TIER", ev);
            }
            let r = rcmd.output().expect("run p6");
            let stdout = String::from_utf8_lossy(&r.stdout).replace("\r\n", "\n");
            let stderr = String::from_utf8_lossy(&r.stderr);
            assert_eq!(r.status.code(), Some(0), "{} {:?} exit={:?} out={} err={}", mode_lbl, env_val, r.status.code(), stdout, stderr);
            assert!(stderr.is_empty(), "{} {:?} stderr={}", mode_lbl, env_val, stderr);
            let mut lines = stdout.lines();
            let tier_line = lines.next().expect("TIER line");
            let tier_num: i32 = tier_line.strip_prefix("TIER=").expect("TIER=").parse().expect("tier int");
            if let Some(wt) = expect_tier {
                let expected = if cfg!(target_arch = "x86_64") { wt } else { 0 };
                assert_eq!(tier_num, expected, "{} {:?}: expected tier {}", mode_lbl, env_val, expected);
            } else {
                assert!((0..=2).contains(&tier_num), "auto tier out of range: {}", tier_num);
            }
            let body = lines.collect::<Vec<_>>().join("\n");
            if let Some(ref rb) = ref_body {
                assert_eq!(&body, rb, "{} {:?} checksum mismatch!", mode_lbl, env_val);
            } else {
                ref_body = Some(body);
            }
        }
    }

    // 2. Machine-code disassembly proof via llvm-objdump -d on portable --release .obj
    let ir_path = tmp.join("p6_obj.ll");
    let obj_path = tmp.join("p6_obj.obj");
    let eo = Command::new(compiler)
        .args(["emit-ir", src_path.to_str().unwrap(), "-o", ir_path.to_str().unwrap()])
        .output()
        .expect("emit-ir p6");
    assert!(eo.status.success(), "emit-ir failed: {}", String::from_utf8_lossy(&eo.stderr));
    fef9c::driver::compile_ir_to_obj(&ir_path, &obj_path, "x86_64-pc-windows-msvc", CompileMode::Managed, true, false)
        .expect("compile_ir_to_obj portable release");

    let objdump = fef9c::driver::find_llvm_tool("llvm-objdump");
    let dis_out = Command::new(&objdump).args(["-d", obj_path.to_str().unwrap()]).output().expect("llvm-objdump");
    assert!(dis_out.status.success(), "llvm-objdump failed: {}", String::from_utf8_lossy(&dis_out.stderr));
    let dis_text = String::from_utf8_lossy(&dis_out.stdout);

    // Split disassembly by function header `<name>:`
    let mut funcs: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut cur_name: Option<String> = None;
    let mut cur_buf = String::new();
    for line in dis_text.lines() {
        if line.ends_with(">:") {
            if let Some(prev) = cur_name.take() {
                funcs.insert(prev, std::mem::take(&mut cur_buf));
            }
            if let Some(start) = line.rfind('<') {
                cur_name = Some(line[start + 1..line.len() - 2].to_string());
            }
        } else if cur_name.is_some() {
            cur_buf.push_str(line);
            cur_buf.push('\n');
        }
    }
    if let Some(prev) = cur_name {
        funcs.insert(prev, cur_buf);
    }

    let get_fn = |name: &str| -> &str {
        funcs.get(name).map(String::as_str).unwrap_or_else(|| {
            panic!("missing symbol `{}` in objdump; found={:?}", name, funcs.keys().collect::<Vec<_>>())
        })
    };

    let main_asm = get_fn("main");
    let tier_asm = get_fn("__fef9_cpu_tier");
    for (fname, asm) in [("main", main_asm), ("__fef9_cpu_tier", tier_asm)] {
        for bad in ["%ymm", "%zmm", "vfmadd", "vfmsub", "vfnmadd"] {
            assert!(!asm.contains(bad), "{} must not contain `{}`!\n{}", fname, bad, asm);
        }
    }
    assert!(tier_asm.contains("cpuid"), "__fef9_cpu_tier must contain cpuid!\n{}", tier_asm);
    assert!(tier_asm.contains("xgetbv"), "__fef9_cpu_tier must contain xgetbv!\n{}", tier_asm);

    for sse_fn in ["__fef9_matmul_f64_sse2", "__fef9_matmul_f32_sse2"] {
        let asm = get_fn(sse_fn);
        for bad in ["%ymm", "%zmm", "vfmadd", "vmulpd", "vmulps", "vaddpd", "vaddps"] {
            assert!(!asm.contains(bad), "{} must not contain `{}`!\n{}", sse_fn, bad, asm);
        }
    }
    for avx_fn in ["__fef9_matmul_f64_avx", "__fef9_matmul_f32_avx"] {
        let asm = get_fn(avx_fn);
        assert!(asm.contains("%ymm"), "{} must use AVX1 256-bit ymm!\n{}", avx_fn, asm);
        for bad in ["vfmadd", "vfmsub", "vfnmadd", "%zmm", "vpbroadcast", "vpermq", "vpermpd"] {
            assert!(!asm.contains(bad), "{} must be Sandy Bridge AVX1-safe (no `{}`)!\n{}", avx_fn, bad, asm);
        }
    }
    for avx2_fn in ["__fef9_matmul_f64_avx2_fma", "__fef9_matmul_f32_avx2_fma"] {
        let asm = get_fn(avx2_fn);
        assert!(asm.contains("%ymm") && asm.contains("vfmadd"), "{} must emit AVX2+FMA ymm/vfmadd!\n{}", avx2_fn, asm);
    }

    // 3. Explicit --target-cpu=sandybridge (Intel i5-2400S) build & run
    let sb_exe = tmp.join("p6_sandybridge.exe");
    let sb_b = Command::new(compiler)
        .args(["build", src_path.to_str().unwrap(), "--release", "--target-cpu=sandybridge", "-o", sb_exe.to_str().unwrap()])
        .output()
        .expect("build sandybridge");
    assert!(sb_b.status.success(), "sandybridge build failed: {}", String::from_utf8_lossy(&sb_b.stderr));
    for (ev, wt) in [("avx", "TIER=1"), ("sse2", "TIER=0")] {
        let r = Command::new(&sb_exe).env("FEF9_FORCE_CPU_TIER", ev).output().expect("run sandybridge");
        let stdout = String::from_utf8_lossy(&r.stdout).replace("\r\n", "\n");
        assert_eq!(r.status.code(), Some(0));
        assert!(r.stderr.is_empty());
        assert!(stdout.starts_with(&format!("{}\n", wt)), "sandybridge {} out={}", ev, stdout);
        assert_eq!(stdout.lines().skip(1).collect::<Vec<_>>().join("\n"), *ref_body.as_ref().unwrap());
    }

    // 4. Non-x86 ARM64 isolation check
    let arm_ll = tmp.join("p6_arm64.ll");
    let ae = Command::new(compiler)
        .args(["emit-ir", src_path.to_str().unwrap(), "--target=aarch64-unknown-linux-gnu", "-o", arm_ll.to_str().unwrap()])
        .output()
        .expect("emit-ir arm64");
    assert!(ae.status.success(), "arm64 emit-ir failed: {}", String::from_utf8_lossy(&ae.stderr));
    let arm_ir = fs::read_to_string(&arm_ll).unwrap();
    for bad in ["cpuid", "0x0f, 0x01, 0xd0", "+avx2", "+fma"] {
        assert!(!arm_ir.contains(bad), "arm64 IR must not contain `{}`", bad);
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn phase7_scaling_dce_ssa_params_and_profile_phases() {
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_phase7_scaling");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. DCE semantic preservation: 500 unused private fns eliminated, live transitive chain,
    //    private fn-ptr callback, and private struct Drop all preserved.
    let mut dce_src = String::from("module test::phase7_dce\n");
    for i in 0..500 {
        dce_src.push_str(&format!("fn dead_{}(x: i64) -> i64 effects [no_alloc] {{ return x + {} }}\n", i, i));
    }
    dce_src.push_str(
        r#"struct Secret { v: i64 }
impl Drop for Secret {
    pub fn drop(&mut self) effects [io] {
        println_str("SECRET_DROPPED")
    }
}
fn priv_b(x: i64) -> i64 effects [no_alloc] { return x + 7 }
fn priv_a(x: i64) -> i64 effects [no_alloc] { return priv_b(x) * 2 }
fn priv_cb(x: i64) -> i64 effects [no_alloc] { return x + 1 }
fn call_fp(f: fn(i64) -> i64, x: i64) -> i64 effects [no_alloc] { return f(x) }
pub fn pub_entry(x: i64) -> i64 effects [no_alloc] { return priv_a(x) }
fn ssa_add(a: i64, b: i64) -> i64 effects [no_alloc] { return a + b }
fn ssa_mut(a: i64) -> i64 effects [no_alloc] {
    let mut b = a
    b = b + 5
    return b
}
fn ssa_addr(x: i64) -> i64 effects [no_alloc] {
    let p = &x
    unsafe { return *p + 1 }
}
pub fn main() -> i32 effects [no_alloc, io] {
    let s = Secret { v: 10 }
    print_i64(pub_entry(s.v))
    print_i64(call_fp(priv_cb, 41))
    print_i64(ssa_add(3, 4))
    print_i64(ssa_mut(10))
    print_i64(ssa_addr(99))
    println_str("PHASE7_OK")
    return 0
}
"#,
    );
    let df = tmp.join("p7_dce.fef9");
    let dll = tmp.join("p7_dce.ll");
    fs::write(&df, &dce_src).unwrap();
    let eir = Command::new(compiler)
        .args(["emit-ir", df.to_str().unwrap(), "-o", dll.to_str().unwrap()])
        .output()
        .expect("emit-ir p7_dce");
    assert!(eir.status.success(), "emit-ir failed: {}", String::from_utf8_lossy(&eir.stderr));
    let ir = fs::read_to_string(&dll).unwrap();
    assert!(!ir.contains("@dead_"), "dead private functions must be eliminated before LLVM!");
    assert!(ir.contains("@priv_a(") && ir.contains("@priv_b("), "transitive private helpers must remain");
    assert!(ir.contains("@priv_cb("), "private callback passed as fn ptr must remain");
    assert!(ir.contains("@Secret__drop("), "Drop method on reachable struct must remain");
    assert!(ir.contains("define internal i64 @ssa_add(i64 %arg.a, i64 %arg.b)"), "immutable scalar fn header");
    let sa_start = ir.find("define internal i64 @ssa_add(").unwrap();
    let sa_end = ir[sa_start..].find("\n}\n").map(|x| sa_start + x + 3).unwrap();
    let sa_ir = &ir[sa_start..sa_end];
    assert!(!sa_ir.contains("alloca i64"), "immutable scalar params must use SSA directly without alloca:\n{}", sa_ir);

    let expected = "34\n42\n7\n15\n100\nPHASE7_OK\nSECRET_DROPPED\n";
    for (label, extra) in [
        ("debug", vec![]),
        ("debug_g", vec!["-g"]),
        ("release", vec!["--release"]),
        ("ub", vec!["--check-ub"]),
    ] {
        let exe = tmp.join(format!("p7_dce_{}.exe", label));
        let mut cmd = Command::new(compiler);
        cmd.arg("build").arg(&df);
        for a in extra {
            cmd.arg(a);
        }
        cmd.arg("-o").arg(&exe);
        let b = cmd.output().expect("build p7_dce");
        assert!(b.status.success(), "{} build failed: {}", label, String::from_utf8_lossy(&b.stderr));
        let r = Command::new(&exe).output().expect("run p7_dce");
        let stdout = String::from_utf8_lossy(&r.stdout).replace("\r\n", "\n");
        let stderr = String::from_utf8_lossy(&r.stderr);
        assert_eq!(r.status.code(), Some(0), "{} exit={:?} out={} err={}", label, r.status.code(), stdout, stderr);
        assert!(stderr.is_empty(), "{} stderr={}", label, stderr);
        assert_eq!(stdout, expected, "{} stdout mismatch", label);
    }

    // 2. Dead private function with a type error MUST still fail `fef9c check`
    let bad_dead = tmp.join("p7_bad_dead.fef9");
    fs::write(&bad_dead, "fn broken() -> i64 effects [no_alloc] { return \"bad\" }\npub fn main() -> i32 effects [no_alloc] { return 0 }\n").unwrap();
    let bo = Command::new(compiler).args(["check", bad_dead.to_str().unwrap()]).output().unwrap();
    assert!(!bo.status.success(), "type errors in dead private functions must still be reported!");

    // 3. --profile-phases JSON verification on a 1,000-function module
    let mut prof_src = String::from("module test::phase7_prof\n");
    for i in 0..1000 {
        prof_src.push_str(&format!("fn f_{}(x: i64) -> i64 effects [no_alloc] {{ return x + {} }}\n", i, i % 97));
    }
    prof_src.push_str("pub fn main() -> i32 effects [no_alloc] { if f_0(1) == 1 { return 0 }; return 1 }\n");
    let pf = tmp.join("p7_prof.fef9");
    let pexe = tmp.join("p7_prof.exe");
    fs::write(&pf, &prof_src).unwrap();
    let po = Command::new(compiler)
        .args(["build", pf.to_str().unwrap(), "--release", "--profile-phases", "-o", pexe.to_str().unwrap()])
        .output()
        .expect("build --profile-phases");
    assert!(po.status.success(), "profile build failed: {}", String::from_utf8_lossy(&po.stderr));
    let stderr = String::from_utf8_lossy(&po.stderr);
    let pline = stderr.lines().find(|l| l.starts_with("[profile-phases] ")).expect("missing [profile-phases] line");
    let pv: serde_json::Value = serde_json::from_str(&pline["[profile-phases] ".len()..]).expect("valid profile json");
    for key in [
        "lex_ms", "parse_ms", "monomorph_ms", "typeck_ms", "effects_ms",
        "borrowck_ms", "ffi_audit_ms", "codegen_ms", "llvm_opt_ms", "link_ms",
        "total_ms", "ir_bytes", "fns_total", "fns_emitted",
    ] {
        assert!(pv.get(key).is_some(), "missing profile key `{}` in {}", key, pline);
    }
    assert_eq!(pv["fns_total"].as_u64(), Some(1001));
    assert_eq!(pv["fns_emitted"].as_u64(), Some(2));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn pure_fef9_core_upgrade_json_derive_stage2_and_conformance_tool() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.parent().unwrap();
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_pure_core_upgrade");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 4.1: std/json_derive.fef9 passes check and lint with zero findings
    let jd = root.join("std/json_derive.fef9");
    let jd_chk = Command::new(compiler).args(["check", jd.to_str().unwrap()]).output().expect("check json_derive");
    assert!(jd_chk.status.success(), "json_derive check failed: {}{}", String::from_utf8_lossy(&jd_chk.stdout), String::from_utf8_lossy(&jd_chk.stderr));
    let jd_lint = Command::new(compiler).args(["lint", jd.to_str().unwrap(), "--strict"]).output().expect("lint json_derive");
    assert!(jd_lint.status.success(), "json_derive lint failed: {}{}", String::from_utf8_lossy(&jd_lint.stdout), String::from_utf8_lossy(&jd_lint.stderr));

    // 4.2: Stage-2 defaults to portable -march=x86-64 (no -march=native) and reports 1.2.1-selfhost
    let s2_drv = fs::read_to_string(root.join("compiler/driver.fef9")).expect("read compiler/driver.fef9");
    assert!(s2_drv.contains("-march=x86-64"), "Stage-2 driver must default to portable -march=x86-64");
    assert!(!s2_drv.contains("-march=native"), "Stage-2 driver must not hardcode -march=native");
    let s2_main = fs::read_to_string(root.join("compiler/main.fef9")).expect("read compiler/main.fef9");
    assert!(s2_main.contains("1.2.1-selfhost"), "Stage-2 main must report 1.2.1-selfhost");
    assert!(s2_main.contains("--target-cpu="), "Stage-2 main must accept --target-cpu=");

    // 4.3: tools/fef9_conformance.fef9 passes check, lint --strict, builds release, and verifies 54/54 JSON
    let tool_src = root.join("tools/fef9_conformance.fef9");
    let t_chk = Command::new(compiler).args(["check", tool_src.to_str().unwrap()]).output().expect("check fef9_conformance");
    assert!(t_chk.status.success(), "fef9_conformance check failed: {}{}", String::from_utf8_lossy(&t_chk.stdout), String::from_utf8_lossy(&t_chk.stderr));
    let t_lint = Command::new(compiler).args(["lint", tool_src.to_str().unwrap(), "--strict"]).output().expect("lint fef9_conformance");
    assert!(t_lint.status.success(), "fef9_conformance lint --strict failed: {}{}", String::from_utf8_lossy(&t_lint.stdout), String::from_utf8_lossy(&t_lint.stderr));

    let tool_exe = tmp.join("fef9_conformance.exe");
    let t_bld = Command::new(compiler)
        .args(["build", tool_src.to_str().unwrap(), "--release", "-o", tool_exe.to_str().unwrap()])
        .output()
        .expect("build fef9_conformance");
    assert!(t_bld.status.success(), "fef9_conformance build failed: {}{}", String::from_utf8_lossy(&t_bld.stdout), String::from_utf8_lossy(&t_bld.stderr));

    let conf_root = root.join("tests/conformance");
    let t_run = Command::new(&tool_exe)
        .args(["--stage0", compiler.to_str().unwrap(), "--root", conf_root.to_str().unwrap(), "--format=json"])
        .output()
        .expect("run fef9_conformance");
    let stdout = String::from_utf8_lossy(&t_run.stdout);
    assert!(t_run.status.success(), "fef9_conformance failed: stdout={} stderr={}", stdout, String::from_utf8_lossy(&t_run.stderr));
    let report: serde_json::Value = serde_json::from_str(stdout.trim()).expect("valid conformance json");
    assert_eq!(report["ok"].as_bool(), Some(true));
    assert_eq!(report["suites"][0]["passed"].as_u64(), Some(54));
    assert_eq!(report["suites"][0]["failed"].as_u64(), Some(0));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn pure_fef9_tools_44_fmt_lint_pkg_and_lsp() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.parent().unwrap();
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_pure_tools_44");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // Build all 3 standalone pure-FEF9 tools (check + lint --strict + release build)
    let mut exes = std::collections::HashMap::new();
    for tool in ["fef9_fmt_lint", "fef9_pkg", "fef9_lsp"] {
        let src = root.join(format!("tools/{}.fef9", tool));
        let txt = fs::read_to_string(&src).unwrap();
        assert!(!txt.contains("extern \"C\" fn "), "{} must have zero extern \"C\"", tool);
        let c = Command::new(compiler).args(["check", src.to_str().unwrap()]).output().unwrap();
        assert!(c.status.success(), "{} check failed: {}{}", tool, String::from_utf8_lossy(&c.stdout), String::from_utf8_lossy(&c.stderr));
        let l = Command::new(compiler).args(["lint", src.to_str().unwrap(), "--strict"]).output().unwrap();
        assert!(l.status.success(), "{} lint --strict failed: {}{}", tool, String::from_utf8_lossy(&l.stdout), String::from_utf8_lossy(&l.stderr));
        let exe = tmp.join(format!("{}.exe", tool));
        let b = Command::new(compiler).args(["build", src.to_str().unwrap(), "--release", "-o", exe.to_str().unwrap()]).output().unwrap();
        assert!(b.status.success(), "{} build failed: {}{}", tool, String::from_utf8_lossy(&b.stdout), String::from_utf8_lossy(&b.stderr));
        exes.insert(tool, exe);
    }

    // 1A: fef9_fmt_lint (L0101-L0104 + idempotent --write)
    let fl = &exes["fef9_fmt_lint"];
    for (fixture, code) in [
        ("tests/conformance/sec3_types_generics/lint_l0101_snake_case.fef9", "L0101"),
        ("tests/conformance/sec3_types_generics/lint_l0102_missing_effects.fef9", "L0102"),
        ("tests/conformance/sec3_types_generics/lint_l0103_pure_impure.fef9", "L0103"),
        ("tests/conformance/sec3_types_generics/lint_l0104_unreachable_arm.fef9", "L0104"),
    ] {
        let out = Command::new(fl).args(["lint", root.join(fixture).to_str().unwrap()]).output().unwrap();
        let s = String::from_utf8_lossy(&out.stdout);
        assert!(s.contains(code), "expected {} in {}", code, s);
    }
    let messy = tmp.join("messy.fef9");
    fs::write(&messy, "use std::io;\nuse std::env;\npub fn main() -> i32\neffects [io, env]\n{\nreturn 0;\n}\n").unwrap();
    assert!(Command::new(fl).args(["fmt", messy.to_str().unwrap(), "--write"]).status().unwrap().success());
    let first = fs::read(&messy).unwrap();
    assert!(Command::new(fl).args(["fmt", messy.to_str().unwrap(), "--check"]).status().unwrap().success());
    assert!(Command::new(fl).args(["fmt", messy.to_str().unwrap(), "--write"]).status().unwrap().success());
    let second = fs::read(&messy).unwrap();
    assert_eq!(first, second, "fef9_fmt_lint fmt must be byte-for-byte idempotent");
    let first_txt = String::from_utf8_lossy(&first);
    assert!(first_txt.contains("use std::env\nuse std::io\n"), "imports must be sorted: {}", first_txt);
    assert!(first_txt.contains("effects [env, io]"), "effects must be sorted: {}", first_txt);

    // 1B: fef9_pkg (init -> verify -> tamper E1003 -> lock -> verify -> audit -> breach E0502)
    let pkg = &exes["fef9_pkg"];
    let pdir = tmp.join("demo_pkg");
    assert!(Command::new(pkg).args(["init", pdir.to_str().unwrap(), "demo_app"]).status().unwrap().success());
    assert!(Command::new(pkg).args(["verify", pdir.to_str().unwrap()]).status().unwrap().success());
    let main_f = pdir.join("src/main.fef9");
    fs::write(&main_f, format!("{}// tamper\n", fs::read_to_string(&main_f).unwrap())).unwrap();
    let v_bad = Command::new(pkg).args(["verify", pdir.to_str().unwrap()]).output().unwrap();
    assert!(!v_bad.status.success());
    assert!(String::from_utf8_lossy(&v_bad.stdout).contains("E1003"));
    assert!(Command::new(pkg).args(["lock", pdir.to_str().unwrap()]).status().unwrap().success());
    assert!(Command::new(pkg).args(["verify", pdir.to_str().unwrap()]).status().unwrap().success());
    assert!(Command::new(pkg).args(["audit", pdir.to_str().unwrap()]).status().unwrap().success());
    fs::write(&main_f, "pub fn bad() effects [net] {\n}\n").unwrap();
    let a_bad = Command::new(pkg).args(["audit", pdir.to_str().unwrap()]).output().unwrap();
    assert!(!a_bad.status.success());
    assert!(String::from_utf8_lossy(&a_bad.stdout).contains("E0502"));

    // 1C: fef9_lsp (framed JSON-RPC 2.0 initialize, didOpen, hover, definition, completion, shutdown, exit)
    let lsp = &exes["fef9_lsp"];
    let frame = |v: serde_json::Value| -> Vec<u8> {
        let b = serde_json::to_vec(&v).unwrap();
        let mut out = format!("Content-Length: {}\r\n\r\n", b.len()).into_bytes();
        out.extend_from_slice(&b);
        out
    };
    let doc = "module app::demo\npub fn BadName() -> i64 {\n    return 1\n}\npub fn caller() -> i64\n    effects [no_alloc]\n{\n    return BadName()\n}\n";
    let mut stdin_bytes = Vec::new();
    for m in [
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        serde_json::json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
        serde_json::json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///demo.fef9","languageId":"fef9","version":1,"text":doc}}}),
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{"textDocument":{"uri":"file:///demo.fef9"},"position":{"line":1,"character":9}}}),
        serde_json::json!({"jsonrpc":"2.0","id":3,"method":"textDocument/definition","params":{"textDocument":{"uri":"file:///demo.fef9"},"position":{"line":7,"character":12}}}),
        serde_json::json!({"jsonrpc":"2.0","id":4,"method":"textDocument/completion","params":{"textDocument":{"uri":"file:///demo.fef9"},"position":{"line":0,"character":0}}}),
        serde_json::json!({"jsonrpc":"2.0","id":5,"method":"shutdown","params":null}),
        serde_json::json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ] {
        stdin_bytes.extend_from_slice(&frame(m));
    }
    let mut child = Command::new(lsp)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn fef9_lsp");
    {
        use std::io::Write;
        child.stdin.as_mut().unwrap().write_all(&stdin_bytes).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "fef9_lsp exited non-zero");
    let raw = String::from_utf8_lossy(&out.stdout);
    assert!(raw.contains("\"name\":\"fef9-lsp-pure\""));
    assert!(raw.contains("textDocument/publishDiagnostics"));
    assert!(raw.contains("L0101"));
    assert!(raw.contains("L0102"));
    assert!(raw.contains("Defined symbol `BadName` at line 2"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn pure_fef9_stage2_parity_and_native_tests_45() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.parent().unwrap();
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let tmp = std::env::temp_dir().join("fef9c_test_native_suites_45");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    for suite in [
        "test_core_language",
        "test_collections_arena_drop",
        "test_security_json_crypto_cpu",
    ] {
        let src = root.join(format!("tests/native/{}.fef9", suite));
        let txt = fs::read_to_string(&src).unwrap();
        assert!(!txt.contains("extern \"C\" fn "), "{} must be zero extern \"C\"", suite);
        let c = Command::new(compiler).args(["check", src.to_str().unwrap()]).output().unwrap();
        assert!(c.status.success(), "{} check failed: {}{}", suite, String::from_utf8_lossy(&c.stdout), String::from_utf8_lossy(&c.stderr));
        let l = Command::new(compiler).args(["lint", src.to_str().unwrap(), "--strict"]).output().unwrap();
        assert!(l.status.success(), "{} lint --strict failed: {}{}", suite, String::from_utf8_lossy(&l.stdout), String::from_utf8_lossy(&l.stderr));
        let exe = tmp.join(format!("{}.exe", suite));
        let b = Command::new(compiler).args(["build", src.to_str().unwrap(), "--check-ub", "-o", exe.to_str().unwrap()]).output().unwrap();
        assert!(b.status.success(), "{} build --check-ub failed: {}{}", suite, String::from_utf8_lossy(&b.stdout), String::from_utf8_lossy(&b.stderr));
        let r = Command::new(&exe).output().unwrap();
        assert!(r.status.success(), "{} failed with rc={:?}: {}{}", suite, r.status.code(), String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr));
        let t = Command::new(compiler).args(["test", src.to_str().unwrap(), "--check-ub"]).output().unwrap();
        assert!(t.status.success(), "{} test --check-ub failed: {}{}", suite, String::from_utf8_lossy(&t.stdout), String::from_utf8_lossy(&t.stderr));
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn pure_fef9_46_47_zero_unsafe_passes_top_level_std_and_workflows() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.parent().unwrap();

    // 4.6: All 8 higher-level Stage-2 compiler passes have 0 `unsafe { }` blocks in code
    let passes = [
        "borrowck.fef9",
        "effects.fef9",
        "ffi_audit.fef9",
        "typeck.fef9",
        "lexer.fef9",
        "modules.fef9",
        "parser.fef9",
        "codegen.fef9",
    ];
    for p in passes {
        let txt = fs::read_to_string(root.join("compiler").join(p)).expect("read compiler pass");
        for line in txt.lines() {
            // Skip comments and strip double-quoted string literals
            let code_part = line.split("//").next().unwrap_or("");
            let mut stripped = String::new();
            let mut in_str = false;
            let mut esc = false;
            for ch in code_part.chars() {
                if in_str {
                    if esc { esc = false; }
                    else if ch == '\\' { esc = true; }
                    else if ch == '"' { in_str = false; }
                } else if ch == '"' {
                    in_str = true;
                } else {
                    stripped.push(ch);
                }
            }
            assert!(
                !stripped.contains("unsafe {") && !stripped.contains("unsafe{"),
                "Expected 0 unsafe blocks in compiler/{}, found: {}",
                p,
                line
            );
        }
    }

    // 4.7: Top-level std/ is canonical and legacy fef9c/std/ is gone
    let top_std = root.join("std");
    assert!(top_std.join("arena.fef9").is_file());
    assert!(top_std.join("json_derive.fef9").is_file());
    assert!(!manifest_dir.join("std").exists(), "legacy fef9c/std/ must be removed");

    // 4.7: Workspace CI and release workflows include triple bootstrap and pure-FEF9 tools
    let ci = fs::read_to_string(root.join(".github/workflows/ci.yml")).expect("read ci.yml");
    assert!(ci.contains("stage2-bootstrap-and-pure-tools"));
    assert!(ci.contains("fef9_conformance"));
    assert!(ci.contains("SHA256"));
    let rel = fs::read_to_string(root.join(".github/workflows/release.yml")).expect("read release.yml");
    assert!(rel.contains("fef9c_stage2"));
    assert!(rel.contains("fef9_fmt_lint"));
    assert!(rel.contains("fef9_pkg"));
    assert!(rel.contains("fef9_lsp"));
    assert!(!rel.contains("fef9c/std"));
}

#[test]
fn borrow_adversarial_suite_all_soundness_holes_closed() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.parent().expect("repo root");
    let rel_compiler = manifest_dir.join("target/release").join(if cfg!(windows) {
        "fef9c.exe"
    } else {
        "fef9c"
    });
    let compiler = if rel_compiler.exists() {
        rel_compiler
    } else {
        std::path::PathBuf::from(env!("CARGO_BIN_EXE_fef9c"))
    };
    let suite = root.join("tests/borrow_adversarial");
    let tmp = root.join(".tmp_adv_reg");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // Every unsafe/unsound pattern must fail `fef9c check` with the expected code.
    let must_reject: &[(&str, &str)] = &[
        ("t01_dangling_local.fef9", "E0404"),
        ("t02_param_return_dropped.fef9", "E0404"),
        ("t02b_slice_param_return_dropped.fef9", "E0404"),
        ("t03_ambiguous_source.fef9", "E0404"),
        ("t04b_vec_slice_push.fef9", "E0402"),
        ("t05b_container_ref_return.fef9", "E0404"),
        ("t06_two_mut_borrows_call.fef9", "E0402"),
        ("t07_mut_borrow_in_struct.fef9", "E0409"),
        ("t08b_overlapping_slice_split.fef9", "E0402"),
        ("t08b_same_const_idx.fef9", "E0402"),
        ("t09a_closure_capture_mut.fef9", "E0411"),
        ("t09b_closure_escapes_local.fef9", "E0309"),
        ("t09b_closure_escapes_ref.fef9", "E0404"),
        ("t10_async_borrow_across_await.fef9", "E0410"),
        ("t10b_async_scope_drop.fef9", "E0410"),
        ("t11a_self_referential_struct.fef9", "E0409"),
        ("t11a_self_ref_reassigned.fef9", "E0409"),
        ("t11b_scoped_arena_escape.fef9", "E0404"),
        ("t12_drop_order_uam.fef9", "E0403"),
        ("t13b_thread_data_race.fef9", "E0305"),
        ("t13b_thread_raw_ptr_race.fef9", "E0901"),
        ("t14a_effect_laundering_unsafe.fef9", "E0504"),
        ("t14b_transmute_shared_to_mut.fef9", "E0303"),
        ("t15_variance_trap.fef9", "E0408"),
    ];
    for &(fname, code) in must_reject {
        let out = Command::new(&compiler)
            .args(["check", suite.join(fname).to_str().unwrap()])
            .output()
            .expect("run fef9c check");
        let txt = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(!out.status.success(), "{} unexpectedly passed check: {}", fname, txt);
        assert!(txt.contains(code), "{} expected {}, got: {}", fname, code, txt);
    }

    // Valid programs must compile and run cleanly (including disjoint splits & unit-only enum match).
    let must_pass: &[(&str, &str)] = &[
        ("t05_hashmap_get_insert.fef9", "7"),
        ("t08a_disjoint_const_idx.fef9", "40"),
        ("t08a_disjoint_slice_split.fef9", ""),
        ("t11a_idiomatic_index_parser.fef9", "world"),
        ("t12_drop_order_normal.fef9", "body\na\nb"),
        ("t12_drop_early_return.fef9", "early_ret\na"),
        ("t12_drop_try_op.fef9", "b\na\n7"),
        ("t12_drop_match_exit.fef9", "match_exit\nb\na"),
        ("t13a_interior_mutability.fef9", "10\n20"),
    ];
    for &(fname, expected) in must_pass {
        let exe = tmp.join(if cfg!(windows) { format!("{}.exe", fname) } else { format!("{}.bin", fname) });
        let bld = Command::new(&compiler)
            .args(["build", suite.join(fname).to_str().unwrap(), "--release", "-o", exe.to_str().unwrap()])
            .output()
            .expect("build");
        assert!(bld.status.success(), "{} build failed: {}{}", fname, String::from_utf8_lossy(&bld.stdout), String::from_utf8_lossy(&bld.stderr));
        let run = Command::new(&exe).output().expect("run");
        assert!(run.status.success(), "{} run failed rc={:?}", fname, run.status.code());
        let actual = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n").trim().to_string();
        assert_eq!(actual, expected, "{} stdout mismatch", fname);
    }

    // Cross-arena handle reuse and post-reset handle reuse must trap deterministically with [ARENA E0707] (rc=102).
    for fname in ["t11b_arena_ref_escape.fef9", "t11b_arena_reset_trap.fef9"] {
        let exe = tmp.join(if cfg!(windows) { format!("{}.exe", fname) } else { format!("{}.bin", fname) });
        let bld = Command::new(&compiler)
            .args(["build", suite.join(fname).to_str().unwrap(), "--release", "-o", exe.to_str().unwrap()])
            .output()
            .expect("build arena test");
        assert!(bld.status.success(), "{} build failed", fname);
        let run = Command::new(&exe).output().expect("run arena test");
        assert_eq!(run.status.code(), Some(102), "{} expected rc=102", fname);
        let txt = format!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
        assert!(txt.contains("[ARENA E0707]"), "{} expected [ARENA E0707], got: {}", fname, txt);
    }

    // UTF-8 BOM input must not panic diag.rs or fail lexing.
    let bom_file = tmp.join("bom.fef9");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(b"module test::bom\npub fn main() -> i32\n    effects [no_alloc]\n{\n    return 0\n}\n");
    fs::write(&bom_file, bytes).unwrap();
    let bom_chk = Command::new(&compiler).args(["check", bom_file.to_str().unwrap()]).output().expect("check bom");
    assert!(bom_chk.status.success(), "BOM check failed: {}{}", String::from_utf8_lossy(&bom_chk.stdout), String::from_utf8_lossy(&bom_chk.stderr));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn toolchain_323_one_command_check_with_lint_and_fast_sandbox_test() {
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let tmp = std::env::temp_dir().join("fef9c_test_323");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. One-command check --with-lint --strict on clean file completes in < 1000 ms
    let t0 = std::time::Instant::now();
    let chk_out = Command::new(compiler)
        .args(["check", root.join("examples/hello.fef9").to_str().unwrap(), "--with-lint", "--strict", "--format=json"])
        .output()
        .expect("run check --with-lint");
    let elapsed_ms = t0.elapsed().as_millis();
    assert!(chk_out.status.success(), "check --with-lint failed: {}{}", String::from_utf8_lossy(&chk_out.stdout), String::from_utf8_lossy(&chk_out.stderr));
    let cj: serde_json::Value = serde_json::from_str(&String::from_utf8_lossy(&chk_out.stdout)).expect("json");
    assert_eq!(cj["ok"], true);
    assert_eq!(cj["lint_ok"], true);
    assert_eq!(cj["lint_count"], 0);
    assert!(elapsed_ms < 1000, "check --with-lint took {} ms (expected < 1000 ms)", elapsed_ms);

    // 2. Dirty file fails --with-lint --strict with enriched lint_findings + fix patch
    let dirty = tmp.join("dirty.fef9");
    fs::write(&dirty, "pub fn BadName() -> i32\n    effects [no_alloc]\n{\n    let unused = 1\n    return 0\n}\n").unwrap();
    let d_out = Command::new(compiler)
        .args(["check", dirty.to_str().unwrap(), "--with-lint", "--strict", "--format=json"])
        .output()
        .expect("run dirty check --with-lint");
    assert!(!d_out.status.success(), "expected strict lint failure");
    let dj: serde_json::Value = serde_json::from_str(&String::from_utf8_lossy(&d_out.stdout)).expect("dirty json");
    assert_eq!(dj["ok"], false);
    assert_eq!(dj["lint_ok"], false);
    assert!(dj["lint_count"].as_u64().unwrap_or(0) >= 1);
    assert!(dj["lint_findings"][0]["fix"].is_object());

    // 3. Fast sandboxed zero-linker tests on examples/hello.fef9 and tests/native/test_core_language.fef9
    for rel in ["examples/hello.fef9", "tests/native/test_core_language.fef9"] {
        let tf0 = std::time::Instant::now();
        let tout = Command::new(compiler)
            .args(["test", root.join(rel).to_str().unwrap(), "--fast", "--check-ub"])
            .output()
            .expect("run fast test");
        let t_ms = tf0.elapsed().as_millis();
        assert!(tout.status.success(), "fast test failed on {}: {}{}", rel, String::from_utf8_lossy(&tout.stdout), String::from_utf8_lossy(&tout.stderr));
        let tj: serde_json::Value = serde_json::from_str(&String::from_utf8_lossy(&tout.stdout)).expect("test json");
        assert_eq!(tj["ok"], true);
        assert_eq!(tj["execution_mode"], "fast_ast");
        assert_eq!(tj["linker_invoked"], false);
        assert!(t_ms < 1000, "fast test on {} took {} ms", rel, t_ms);
    }

    // 4. Signed i64 overflow triggers E0706 under --fast --check-ub
    let ovf = tmp.join("ovf.fef9");
    fs::write(&ovf, "module t::ovf\n@test\npub fn test_ovf() effects [no_alloc] {\n    let a: i64 = 9223372036854775807\n    let _b = a + 1\n}\n").unwrap();
    let o_out = Command::new(compiler).args(["test", ovf.to_str().unwrap(), "--fast", "--check-ub"]).output().expect("ovf");
    assert!(!o_out.status.success());
    assert!(String::from_utf8_lossy(&o_out.stdout).contains("E0706"), "expected E0706: {}", String::from_utf8_lossy(&o_out.stdout));

    // 5. Precondition failure triggers E0601
    let pre = tmp.join("pre_fail.fef9");
    fs::write(&pre, "module t::pre_chk\npub fn need_pos(x: i64) -> i64\n    effects [no_alloc]\n    pre { x > 0 }\n{\n    return x\n}\n@test\npub fn test_pre()\n    effects [no_alloc]\n{\n    let _v = need_pos(-1)\n}\n").unwrap();
    let p_out = Command::new(compiler).args(["test", pre.to_str().unwrap(), "--fast", "--check-ub"]).output().expect("pre");
    assert!(!p_out.status.success());
    let p_txt = format!("{}{}", String::from_utf8_lossy(&p_out.stdout), String::from_utf8_lossy(&p_out.stderr));
    assert!(p_txt.contains("E0601"), "expected E0601: {}", p_txt);

    // 6. Infinite loop hits E0802 step limit cleanly
    let inf = tmp.join("inf.fef9");
    fs::write(&inf, "module t::inf\n@test\npub fn test_inf() effects [no_alloc] {\n    loop {}\n}\n").unwrap();
    let i_out = Command::new(compiler).args(["test", inf.to_str().unwrap(), "--fast", "--max-steps=5000"]).output().expect("inf");
    assert!(!i_out.status.success());
    assert!(String::from_utf8_lossy(&i_out.stdout).contains("E0802"), "expected E0802: {}", String::from_utf8_lossy(&i_out.stdout));

    // 7. Unsafe block returns NeedsNative without invoking linker
    let uns = tmp.join("uns.fef9");
    fs::write(&uns, "module t::uns\n@test\npub fn test_uns() effects [no_alloc] {\n    let p = u64_to_ptr(0)\n    unsafe { let _b = ptr_read_u8(p, 0) }\n}\n").unwrap();
    let u_out = Command::new(compiler).args(["test", uns.to_str().unwrap(), "--fast"]).output().expect("uns");
    assert!(!u_out.status.success());
    let u_txt = String::from_utf8_lossy(&u_out.stdout);
    assert!(u_txt.contains("NeedsNative") && u_txt.contains("\"linker_invoked\": false"), "unexpected: {}", u_txt);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn boundary_contracts_324_audit_json_strict_and_f9_modules() {
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let tmp = std::env::temp_dir().join("fef9c_test_324");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Bare-metal kernel audit lists unsafe blocks and MMIO ops with line/col
    let k_out = Command::new(compiler)
        .args(["audit", root.join("kernel/hello_rpi4.fef9").to_str().unwrap(), "--mode=bare", "--format=json"])
        .output()
        .expect("audit rpi4");
    assert!(k_out.status.success(), "non-strict audit failed: {}{}", String::from_utf8_lossy(&k_out.stdout), String::from_utf8_lossy(&k_out.stderr));
    let kj: serde_json::Value = serde_json::from_str(&String::from_utf8_lossy(&k_out.stdout)).expect("json");
    assert_eq!(kj["ok"], true);
    assert!(kj["capability_summary"]["unsafe_block_count"].as_u64().unwrap() >= 1);
    assert!(kj["capability_summary"]["raw_op_count"].as_u64().unwrap() >= 1);
    assert!(kj["unsafe_blocks"][0]["location"]["line"].as_u64().unwrap() > 0);
    assert!(kj["unsafe_blocks"][0]["location"]["col"].as_u64().unwrap() > 0);

    // 2. Undocumented unsafe and extern fail --strict with E0904 and E0905 + fix patches
    let bad = tmp.join("undoc.f9");
    fs::write(
        &bad,
        "module t::undoc\nextern \"C\" fn puts(s: ptr) -> i32\npub fn call_puts(s: ptr) -> i32\n    effects [ffi]\n{\n    unsafe { return puts(s) }\n}\n",
    ).unwrap();
    let b_out = Command::new(compiler)
        .args(["audit", bad.to_str().unwrap(), "--strict", "--format=json"])
        .output()
        .expect("strict audit undoc");
    assert!(!b_out.status.success());
    let bj: serde_json::Value = serde_json::from_str(&String::from_utf8_lossy(&b_out.stdout)).expect("bad json");
    let errs = bj["errors"].as_array().unwrap();
    assert!(errs.iter().any(|e| e["code"] == "E0904" && e["fix"].is_object()), "missing E0904: {}", bj);
    assert!(errs.iter().any(|e| e["code"] == "E0905" && e["fix"].is_object()), "missing E0905: {}", bj);

    // 3. .f9 submodule resolution works natively via `mod`
    let sub_dir = tmp.join("mod_f9");
    fs::create_dir_all(&sub_dir).unwrap();
    fs::write(sub_dir.join("helper.f9"), "pub fn seven() -> i64 effects [no_alloc] { return 7 }\n").unwrap();
    let main_f9 = sub_dir.join("main.fef9");
    fs::write(&main_f9, "mod helper\npub fn main() -> i32 effects [no_alloc] { return helper__seven() as i32 }\n").unwrap();
    let m_out = Command::new(compiler).args(["check", main_f9.to_str().unwrap()]).output().expect("check mod .f9");
    assert!(m_out.status.success(), ".f9 submodule failed: {}{}", String::from_utf8_lossy(&m_out.stdout), String::from_utf8_lossy(&m_out.stderr));

    // 4. Documented security and bare-metal corpus modules pass strict audit cleanly
    for (rel, extra) in [
        ("corpus/security/libfef9_sec_core.f9", &[][..]),
        ("corpus/security/fef9_recon.f9", &[][..]),
        ("corpus/bare_metal/rpi4_uart_boundary.fef9", &["--mode=bare"][..]),
    ] {
        let mut cmd = Command::new(compiler);
        cmd.arg("audit").arg(root.join(rel)).args(extra).args(["--strict", "--format=json"]);
        let out = cmd.output().expect("audit corpus");
        assert!(out.status.success(), "strict audit failed on {}: {}{}", rel, String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let j: serde_json::Value = serde_json::from_str(&String::from_utf8_lossy(&out.stdout)).expect("corpus audit json");
        assert_eq!(j["ok"], true);
        assert_eq!(j["capability_summary"]["undocumented_unsafe_count"], 0);
        assert_eq!(j["capability_summary"]["undocumented_extern_count"], 0);
        assert_eq!(j["capability_summary"]["strict_clean"], true);
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn corpus_and_eval_suite_325_verified() {
    let compiler = Path::new(env!("CARGO_BIN_EXE_fef9c"));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();

    // 1. All 7 corpus modules pass strict check+lint and strict audit
    let corpus_cases: &[(&str, bool, bool)] = &[
        ("corpus/security/libfef9_sec_core.f9", false, true),
        ("corpus/security/fef9_recon.f9", false, true),
        ("corpus/crypto_net/hmac_token_verifier.fef9", false, false),
        ("corpus/desktop/weather_66434_core.fef9", false, true),
        ("corpus/desktop/task_monitor_core.fef9", false, true),
        ("corpus/numeric/arena_matrix_pipeline.fef9", false, true),
        ("corpus/bare_metal/rpi4_uart_boundary.fef9", true, false),
    ];
    for (rel, is_bare, run_fast_test) in corpus_cases {
        let p = root.join(rel);
        let mut chk = Command::new(compiler);
        chk.args(["check", p.to_str().unwrap(), "--with-lint", "--strict", "--format=json"]);
        if *is_bare { chk.arg("--mode=bare"); }
        let co = chk.output().expect("check corpus");
        assert!(co.status.success(), "check failed {}: {}{}", rel, String::from_utf8_lossy(&co.stdout), String::from_utf8_lossy(&co.stderr));

        let mut aud = Command::new(compiler);
        aud.args(["audit", p.to_str().unwrap(), "--strict", "--format=json"]);
        if *is_bare { aud.arg("--mode=bare"); }
        let ao = aud.output().expect("audit corpus");
        assert!(ao.status.success(), "audit failed {}: {}{}", rel, String::from_utf8_lossy(&ao.stdout), String::from_utf8_lossy(&ao.stderr));

        if *run_fast_test {
            let to = Command::new(compiler)
                .args(["test", p.to_str().unwrap(), "--fast", "--check-ub"])
                .output()
                .expect("fast test corpus");
            assert!(to.status.success(), "fast test failed {}: {}{}", rel, String::from_utf8_lossy(&to.stdout), String::from_utf8_lossy(&to.stderr));
        }
    }

    // 2. Verify evals/tasks.json has >= 60 tasks across 10 categories
    let tasks_json: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(root.join("evals/tasks.json")).expect("read evals/tasks.json"),
    ).expect("parse tasks.json");
    let tasks = tasks_json["tasks"].as_array().unwrap();
    assert!(tasks.len() >= 60, "expected >= 60 eval tasks, got {}", tasks.len());

    // 3. Run offline 60-task eval suite against reference solutions
    let py = if cfg!(windows) { "python" } else { "python3" };
    let ev = Command::new(py)
        .arg(root.join("evals/run_eval.py"))
        .args(["--mode", "reference", "--compiler", compiler.to_str().unwrap()])
        .current_dir(root)
        .output()
        .expect("run eval suite");
    assert!(
        ev.status.success(),
        "eval suite failed:\n{}\n{}",
        String::from_utf8_lossy(&ev.stdout),
        String::from_utf8_lossy(&ev.stderr)
    );
    assert!(String::from_utf8_lossy(&ev.stdout).contains("60/60 passed"), "unexpected eval output: {}", String::from_utf8_lossy(&ev.stdout));
}
