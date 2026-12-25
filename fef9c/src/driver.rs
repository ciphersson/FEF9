use std::path::{Path, PathBuf};
use std::process::Command;
use crate::codegen::CompileMode;

#[derive(Debug, Clone)]
pub struct BuildConfig {
    pub ir_path: PathBuf,
    pub output_bin: PathBuf,
    pub target_triple: String,
    pub mode: CompileMode,
    pub release: bool,
    pub linker_script: Option<PathBuf>,
    pub raw_bin_out: Option<PathBuf>,
    pub extra_libs: Vec<String>,
    pub gui_subsystem: bool,
    pub debug_info: bool,
}

pub fn find_llvm_tool(name: &str) -> PathBuf {
    let exe_name = if cfg!(windows) && !name.ends_with(".exe") {
        format!("{}.exe", name)
    } else {
        name.to_string()
    };
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(&exe_name);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    let llvm_bin = Path::new(r"C:\Program Files\LLVM\bin").join(&exe_name);
    if llvm_bin.exists() {
        return llvm_bin;
    }
    PathBuf::from(exe_name)
}

pub fn find_rust_objcopy() -> PathBuf {
    if let Ok(out) = Command::new("rustc").args(["--print", "sysroot"]).output() {
        if out.status.success() {
            let sysroot = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let candidate = Path::new(&sysroot)
                .join("lib")
                .join("rustlib")
                .join("x86_64-pc-windows-msvc")
                .join("bin")
                .join("rust-objcopy.exe");
            if candidate.exists() {
                return candidate;
            }
        }
    }
    find_llvm_tool("llvm-objcopy")
}

pub fn target_default_libs(target_triple: &str) -> &'static [&'static str] {
    if target_triple.contains("windows") {
        &[]
    } else if target_triple.contains("linux") {
        &["pthread", "m", "dl"]
    } else if target_triple.contains("apple") || target_triple.contains("darwin") {
        &["pthread", "m"]
    } else {
        &[]
    }
}

fn apply_unix_sysroot(cmd: &mut Command, target_triple: &str) {
    if let Ok(sr) = std::env::var("FEF9_SYSROOT") {
        if !sr.is_empty() {
            if target_triple.contains("apple") || target_triple.contains("darwin") {
                cmd.arg("-isysroot").arg(sr);
            } else {
                cmd.arg(format!("--sysroot={}", sr));
            }
            return;
        }
    }
    if target_triple.contains("apple") || target_triple.contains("darwin") {
        if let Ok(sdk) = std::env::var("SDKROOT") {
            if !sdk.is_empty() {
                cmd.arg("-isysroot").arg(sdk);
            }
        }
    }
}

pub struct NativeBuildTimings {
    pub llvm_opt_ms: f64,
    pub link_ms: f64,
}

pub fn build_native_timed(
    cfg: &BuildConfig,
    target_cpu: Option<&str>,
) -> Result<NativeBuildTimings, String> {
    let obj_path = cfg.ir_path.with_extension("prof.o");
    let t_opt = std::time::Instant::now();
    compile_ir_to_obj_with_cpu(
        &cfg.ir_path,
        &obj_path,
        &cfg.target_triple,
        cfg.mode,
        cfg.release,
        cfg.debug_info,
        target_cpu,
    )?;
    let llvm_opt_ms = t_opt.elapsed().as_secs_f64() * 1000.0;

    let mut libs = cfg.extra_libs.clone();
    if cfg.mode == CompileMode::Managed && cfg.target_triple.contains("windows") {
        if let Ok(ir_text) = std::fs::read_to_string(&cfg.ir_path) {
            for (needle, lib) in [
                ("BCryptGenRandom", "bcrypt"),
                ("WSAStartup", "ws2_32"),
                ("WinHttpOpen", "winhttp"),
            ] {
                if ir_text.contains(needle) && !libs.iter().any(|l| l.eq_ignore_ascii_case(lib)) {
                    libs.push(lib.to_string());
                }
            }
        }
    }

    let t_link = std::time::Instant::now();
    let link_res = if cfg.mode == CompileMode::Bare {
        let ld_tool = find_llvm_tool("ld.lld");
        let mut ld = Command::new(&ld_tool);
        if let Some(script) = &cfg.linker_script {
            ld.arg("-T").arg(script);
        }
        ld.arg("-nostdlib")
            .arg("-o")
            .arg(&cfg.output_bin)
            .arg(&obj_path);
        run_cmd(&mut ld, "ld.lld")
    } else {
        link_objects(
            std::slice::from_ref(&obj_path),
            &cfg.output_bin,
            &cfg.target_triple,
            cfg.mode,
            &libs,
            cfg.gui_subsystem,
        )
    };
    let link_ms = t_link.elapsed().as_secs_f64() * 1000.0;
    let _ = std::fs::remove_file(&obj_path);
    link_res?;
    if let Some(raw_out) = &cfg.raw_bin_out {
        let objcopy = find_rust_objcopy();
        let mut oc = Command::new(&objcopy);
        oc.args(["-O", "binary"])
            .arg(&cfg.output_bin)
            .arg(raw_out);
        run_cmd(&mut oc, "rust-objcopy")?;
    }
    Ok(NativeBuildTimings { llvm_opt_ms, link_ms })
}

pub fn build_native(cfg: &BuildConfig) -> Result<(), String> {
    build_native_with_cpu(cfg, None)
}

pub fn build_native_with_cpu(cfg: &BuildConfig, target_cpu: Option<&str>) -> Result<(), String> {
    let clang = find_llvm_tool("clang");

    if cfg.mode == CompileMode::Managed && cfg.target_triple.contains("windows") {
        let mut cmd = Command::new(&clang);
        if cfg.release {
            let march = target_cpu.unwrap_or("x86-64");
            cmd.args(["-O3", &format!("-march={}", march), "-ffp-contract=fast", "-fno-math-errno"]);
        } else {
            cmd.arg("-O0");
        }
        if cfg.debug_info {
            cmd.args(["-g", "-gcodeview"]);
        }
        cmd.arg("-Wno-override-module")
            .arg(&cfg.ir_path)
            .arg("-o")
            .arg(&cfg.output_bin);
        if cfg.debug_info {
            cmd.arg("-Wl,/DEBUG");
        }
        for lib in &cfg.extra_libs {
            cmd.arg(format!("-l{}", lib));
        }
        if let Ok(ir_text) = std::fs::read_to_string(&cfg.ir_path) {
            for (needle, lib) in [
                ("BCryptGenRandom", "bcrypt"),
                ("WSAStartup", "ws2_32"),
                ("WinHttpOpen", "winhttp"),
            ] {
                if ir_text.contains(needle) && !cfg.extra_libs.iter().any(|l| l.eq_ignore_ascii_case(lib)) {
                    cmd.arg(format!("-l{}", lib));
                }
            }
        }
        if cfg.gui_subsystem {
            cmd.arg("-Wl,/SUBSYSTEM:WINDOWS,/ENTRY:mainCRTStartup");
        }
        run_cmd(&mut cmd, "clang")?;
        return Ok(());
    }

    if cfg.mode == CompileMode::Bare {
        let obj_path = cfg.ir_path.with_extension("o");
        let mut cc = Command::new(&clang);
        cc.arg(format!("--target={}", cfg.target_triple))
            .arg("-ffreestanding");
        if cfg.release {
            cc.arg("-O2");
            if cfg.target_triple.starts_with("aarch64") {
                cc.arg("-mcpu=cortex-a72");
            }
        } else {
            cc.arg("-O0");
        }
        if cfg.debug_info {
            cc.args(["-g", "-gdwarf-5"]);
        }
        cc.arg("-Wno-override-module")
            .arg("-c")
            .arg(&cfg.ir_path)
            .arg("-o")
            .arg(&obj_path);
        run_cmd(&mut cc, "clang")?;

        let ld_tool = find_llvm_tool("ld.lld");
        let mut ld = Command::new(&ld_tool);
        if let Some(script) = &cfg.linker_script {
            ld.arg("-T").arg(script);
        }
        ld.arg("-nostdlib")
            .arg("-o")
            .arg(&cfg.output_bin)
            .arg(&obj_path);
        run_cmd(&mut ld, "ld.lld")?;

        if let Some(raw_out) = &cfg.raw_bin_out {
            let objcopy = find_rust_objcopy();
            let mut oc = Command::new(&objcopy);
            oc.args(["-O", "binary"])
                .arg(&cfg.output_bin)
                .arg(raw_out);
            run_cmd(&mut oc, "rust-objcopy")?;
        }
        return Ok(());
    }

    let mut cmd = Command::new(&clang);
    cmd.arg(format!("--target={}", cfg.target_triple));
    if cfg.release {
        if cfg.target_triple.starts_with("x86_64") {
            let march = target_cpu.unwrap_or("x86-64");
            cmd.arg(format!("-march={}", march));
        } else if cfg.target_triple.starts_with("aarch64") {
            if let Some(cpu) = target_cpu {
                cmd.arg(format!("-mcpu={}", cpu));
            }
        }
        cmd.args(["-O3", "-ffp-contract=fast", "-fno-math-errno"]);
    } else {
        cmd.arg("-O0");
    }
    if cfg.debug_info {
        cmd.args(["-g", "-gdwarf-5"]);
    }
    if cfg.target_triple.contains("linux") {
        cmd.arg("-fPIE");
    } else if cfg.target_triple.contains("apple") || cfg.target_triple.contains("darwin") {
        cmd.arg("-fPIC");
    }
    apply_unix_sysroot(&mut cmd, &cfg.target_triple);
    cmd.arg("-Wno-override-module")
        .arg(&cfg.ir_path)
        .arg("-o")
        .arg(&cfg.output_bin);
    for lib in &cfg.extra_libs {
        cmd.arg(format!("-l{}", lib));
    }
    for lib in target_default_libs(&cfg.target_triple) {
        if !cfg.extra_libs.iter().any(|l| l == lib) {
            cmd.arg(format!("-l{}", lib));
        }
    }
    run_cmd(&mut cmd, "clang")
}

pub fn compile_ir_to_obj(
    ir_path: &Path,
    obj_path: &Path,
    target_triple: &str,
    mode: CompileMode,
    release: bool,
    debug_info: bool,
) -> Result<(), String> {
    compile_ir_to_obj_with_cpu(ir_path, obj_path, target_triple, mode, release, debug_info, None)
}

pub fn compile_ir_to_obj_with_cpu(
    ir_path: &Path,
    obj_path: &Path,
    target_triple: &str,
    mode: CompileMode,
    release: bool,
    debug_info: bool,
    target_cpu: Option<&str>,
) -> Result<(), String> {
    let clang = find_llvm_tool("clang");
    let mut cmd = Command::new(&clang);
    if mode == CompileMode::Bare {
        cmd.arg(format!("--target={}", target_triple)).arg("-ffreestanding");
        if release {
            cmd.arg("-O2");
            if target_triple.starts_with("aarch64") {
                cmd.arg("-mcpu=cortex-a72");
            }
        } else {
            cmd.arg("-O0");
        }
    } else if target_triple.contains("windows") {
        if release {
            let march = target_cpu.unwrap_or("x86-64");
            cmd.args(["-O3", &format!("-march={}", march), "-ffp-contract=fast", "-fno-math-errno"]);
        } else {
            cmd.arg("-O0");
        }
    } else {
        cmd.arg(format!("--target={}", target_triple))
            .arg("-fPIC");
        if release {
            if target_triple.starts_with("x86_64") {
                let march = target_cpu.unwrap_or("x86-64");
                cmd.arg(format!("-march={}", march));
            } else if target_triple.starts_with("aarch64") {
                if let Some(cpu) = target_cpu {
                    cmd.arg(format!("-mcpu={}", cpu));
                }
            }
            cmd.args(["-O3", "-ffp-contract=fast", "-fno-math-errno"]);
        } else {
            cmd.arg("-O0");
        }
        apply_unix_sysroot(&mut cmd, target_triple);
    }
    if debug_info {
        if mode == CompileMode::Managed && target_triple.contains("windows") {
            cmd.args(["-g", "-gcodeview"]);
        } else {
            cmd.args(["-g", "-gdwarf-5"]);
        }
    }
    cmd.arg("-Wno-override-module")
        .arg("-c")
        .arg(ir_path)
        .arg("-o")
        .arg(obj_path);
    run_cmd(&mut cmd, "clang")
}

pub fn link_objects(
    objs: &[PathBuf],
    output_bin: &Path,
    target_triple: &str,
    mode: CompileMode,
    extra_libs: &[String],
    gui_subsystem: bool,
) -> Result<(), String> {
    if mode == CompileMode::Bare {
        let ld_tool = find_llvm_tool("ld.lld");
        let mut ld = Command::new(&ld_tool);
        ld.arg("-nostdlib").arg("-o").arg(output_bin);
        for o in objs {
            ld.arg(o);
        }
        return run_cmd(&mut ld, "ld.lld");
    }
    let clang = find_llvm_tool("clang");
    let mut cmd = Command::new(&clang);
    if !target_triple.contains("windows") {
        cmd.arg(format!("--target={}", target_triple));
        apply_unix_sysroot(&mut cmd, target_triple);
    }
    for o in objs {
        cmd.arg(o);
    }
    cmd.arg("-o").arg(output_bin);
    for lib in extra_libs {
        cmd.arg(format!("-l{}", lib));
    }
    if !target_triple.contains("windows") {
        for lib in target_default_libs(target_triple) {
            if !extra_libs.iter().any(|l| l == lib) {
                cmd.arg(format!("-l{}", lib));
            }
        }
    }
    if gui_subsystem && target_triple.contains("windows") {
        cmd.arg("-Wl,/SUBSYSTEM:WINDOWS,/ENTRY:mainCRTStartup");
    }
    run_cmd(&mut cmd, "clang")
}

fn run_cmd(cmd: &mut Command, name: &str) -> Result<(), String> {
    let out = cmd
        .output()
        .map_err(|e| format!("Failed to invoke `{}`: {}", name, e))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        return Err(format!(
            "`{}` exited with {}\n{}\n{}",
            name, out.status, stdout, stderr
        ));
    }
    Ok(())
}
