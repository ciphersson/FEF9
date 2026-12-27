use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use serde::{Deserialize, Serialize};
use crate::{Expr, Program, Stmt};

const RAW_HW_INTRINSICS: &[&str] = &[
    "mmio_read32", "mmio_write32", "mmio_read8", "mmio_write8",
    "mem_read64", "mem_write64", "mem_read32", "mem_write32",
    "mem_read16", "mem_write16", "mem_read8", "mem_write8",
    "ptr_read_u8", "ptr_write_u8", "ptr_read_u32", "ptr_write_u32",
    "ptr_read_u64", "ptr_write_u64", "ptr_read_f64", "ptr_write_f64",
    "ptr_read_f32", "ptr_write_f32", "ptr_read", "ptr_write", "drop_in_place",
    "memcpy_bytes", "memcmp_bytes", "realloc_bytes",
    "dsb", "wfe",
];

#[derive(Debug, Clone, Serialize)]
pub struct FfiCallSite {
    pub caller: String,
    pub target_symbol: String,
    pub in_unsafe_block: bool,
    pub caller_has_ffi_effect: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiAuditError {
    pub code: &'static str,
    pub severity: &'static str,
    pub stage: &'static str,
    pub symbol: String,
    pub message: String,
}

pub fn audit_ffi_calls(sites: &[FfiCallSite]) -> Vec<FfiAuditError> {
    let mut errors = Vec::new();
    for s in sites {
        if !s.in_unsafe_block {
            errors.push(FfiAuditError {
                code: "E0901",
                severity: "error",
                stage: "ffi_audit",
                symbol: s.caller.clone(),
                message: format!("`{}` must call `{}` inside `unsafe`", s.caller, s.target_symbol),
            });
        }
        if !s.caller_has_ffi_effect {
            errors.push(FfiAuditError {
                code: "E0902",
                severity: "error",
                stage: "ffi_audit",
                symbol: s.caller.clone(),
                message: format!("`{}` must declare `effects [ffi]` for `{}`", s.caller, s.target_symbol),
            });
        }
    }
    errors
}

pub fn audit_program(program: &Program) -> Vec<FfiAuditError> {
    let extern_names: HashSet<&str> = program.extern_fns.iter().map(|e| e.name.as_str()).collect();
    let hw_names: HashSet<&str> = RAW_HW_INTRINSICS.iter().copied().collect();
    let mut sites = Vec::new();
    let mut errors = Vec::new();

    for f in program.all_functions() {
        let has_ffi = f.effects.iter().any(|e| e == "ffi");
        walk_stmts(
            &f.name,
            &f.stmts,
            false,
            has_ffi,
            &extern_names,
            &hw_names,
            &mut sites,
            &mut errors,
        );
    }
    errors.extend(audit_ffi_calls(&sites));
    errors
}

#[allow(clippy::too_many_arguments)]
fn walk_stmts(
    caller: &str,
    stmts: &[Stmt],
    in_unsafe: bool,
    has_ffi: bool,
    extern_names: &HashSet<&str>,
    hw_names: &HashSet<&str>,
    sites: &mut Vec<FfiCallSite>,
    errors: &mut Vec<FfiAuditError>,
) {
    for s in stmts {
        match s {
            Stmt::Unsafe(body) => {
                walk_stmts(caller, body, true, has_ffi, extern_names, hw_names, sites, errors);
            }
            Stmt::Let { value, .. } => {
                walk_expr(caller, value, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
            Stmt::Assign { target, value, .. } => {
                walk_expr(caller, target, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
                walk_expr(caller, value, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
            Stmt::Expr(e) | Stmt::Return(Some(e)) => {
                walk_expr(caller, e, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
            Stmt::If { cond, then_body, else_body } => {
                walk_expr(caller, cond, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
                walk_stmts(caller, then_body, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
                walk_stmts(caller, else_body, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
            Stmt::While { cond, body } => {
                walk_expr(caller, cond, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
                walk_stmts(caller, body, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
            Stmt::Loop { body } | Stmt::Arena { body, .. } => {
                walk_stmts(caller, body, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
            Stmt::For { start, end, body, .. } => {
                walk_expr(caller, start, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
                walk_expr(caller, end, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
                walk_stmts(caller, body, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
            Stmt::Match { expr, arms } => {
                walk_expr(caller, expr, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
                for a in arms {
                    if let crate::Pattern::Literal(ref p) = a.pat {
                        walk_expr(caller, p, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
                    }
                    if let Some(ref g) = a.guard {
                        walk_expr(caller, g, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
                    }
                    walk_stmts(caller, &a.body, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
                }
            }
            Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_expr(
    caller: &str,
    expr: &Expr,
    in_unsafe: bool,
    has_ffi: bool,
    extern_names: &HashSet<&str>,
    hw_names: &HashSet<&str>,
    sites: &mut Vec<FfiCallSite>,
    errors: &mut Vec<FfiAuditError>,
) {
    match expr {
        Expr::Call { callee, args, .. } => {
            if extern_names.contains(callee.as_str()) {
                sites.push(FfiCallSite {
                    caller: caller.into(),
                    target_symbol: callee.clone(),
                    in_unsafe_block: in_unsafe,
                    caller_has_ffi_effect: has_ffi,
                });
            } else if (hw_names.contains(callee.as_str())
                || callee.starts_with("ptr_read__")
                || callee.starts_with("ptr_write__")
                || callee.starts_with("drop_in_place__"))
                && !in_unsafe
            {
                errors.push(FfiAuditError {
                    code: "E0901",
                    severity: "error",
                    stage: "ffi_audit",
                    symbol: caller.into(),
                    message: format!("`{}` must call raw intrinsic `{}` inside `unsafe`", caller, callee),
                });
            } else if callee == "ptr_to_u64"
                && !in_unsafe
                && args.iter().any(|(_, a)| matches!(a, Expr::Unary { op: "&" | "&mut", .. }))
            {
                errors.push(FfiAuditError {
                    code: "E0901",
                    severity: "error",
                    stage: "ffi_audit",
                    symbol: caller.into(),
                    message: format!(
                        "`{}` must wrap `ptr_to_u64(&...)` in `unsafe {{ ... }}` (taking raw address of a reference)",
                        caller
                    ),
                });
            }
            for (_, a) in args {
                walk_expr(caller, a, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            walk_expr(caller, receiver, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            for (_, a) in args {
                walk_expr(caller, a, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
        }
        Expr::Binary { lhs, rhs, .. } => {
            walk_expr(caller, lhs, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            walk_expr(caller, rhs, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
        }
        Expr::Unary { operand, .. } => {
            walk_expr(caller, operand, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
        }
        Expr::Cast { expr, .. } | Expr::Try(expr) | Expr::Await(expr) => {
            walk_expr(caller, expr, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
        }
        Expr::Field { base, .. } => {
            walk_expr(caller, base, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
        }
        Expr::Index { base, index } => {
            walk_expr(caller, base, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            walk_expr(caller, index, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
        }
        Expr::Slice { base, start, end } => {
            walk_expr(caller, base, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            if let Some(s) = start {
                walk_expr(caller, s, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
            if let Some(e) = end {
                walk_expr(caller, e, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
        }
        Expr::MultiIndex { base, row, col } => {
            walk_expr(caller, base, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            walk_expr(caller, row, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            walk_expr(caller, col, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                walk_expr(caller, v, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
        }
        Expr::EnumLit { tuple_args, struct_fields, .. } => {
            for a in tuple_args {
                walk_expr(caller, a, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
            for (_, v) in struct_fields {
                walk_expr(caller, v, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
        }
        Expr::Match { expr, arms } => {
            walk_expr(caller, expr, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            for a in arms {
                if let crate::Pattern::Literal(ref p) = a.pat {
                    walk_expr(caller, p, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
                }
                if let Some(ref g) = a.guard {
                    walk_expr(caller, g, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
                }
                walk_stmts(caller, &a.body, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
        }
        Expr::Closure { body, .. } => {
            walk_stmts(caller, body, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
        }
        Expr::ArrayLit(items) => {
            for it in items {
                walk_expr(caller, it, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
            }
        }
        Expr::ArrayRepeat { value, .. } => {
            walk_expr(caller, value, in_unsafe, has_ffi, extern_names, hw_names, sites, errors);
        }
        _ => {}
    }
}

/// Pure-Rust SHA-256 (FIPS 180-4) for reproducible lockfiles with zero extra dependencies.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1); d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c); h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e); h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g); h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{:08x}", word));
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockEntry {
    pub version: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lockfile {
    pub schema_version: String,
    pub compiler: String,
    pub packages: BTreeMap<String, LockEntry>,
}

impl Default for Lockfile {
    fn default() -> Self {
        Self::new()
    }
}

impl Lockfile {
    pub fn new() -> Self {
        Self {
            schema_version: "1.0".into(),
            compiler: "fef9c 0.4.0".into(),
            packages: BTreeMap::new(),
        }
    }

    pub fn pin(&mut self, name: &str, version: &str, sha256: &str) {
        self.packages.insert(
            name.into(),
            LockEntry {
                version: version.into(),
                sha256: sha256.into(),
            },
        );
    }

    pub fn from_files(files: &[String]) -> Result<Self, String> {
        let mut lf = Self::new();
        for f in files {
            let p = Path::new(f);
            let bytes = fs::read(p).map_err(|e| format!("Failed to read `{}`: {}", f, e))?;
            let hash = sha256_hex(&bytes);
            let label = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(f.as_str())
                .to_string();
            lf.pin(&label, "0.1.0", &hash);
        }
        Ok(lf)
    }

    pub fn from_json(s: &str) -> Result<Self, String> {
        serde_json::from_str(s).map_err(|e| format!("Invalid lockfile JSON: {}", e))
    }

    pub fn verify_files(&self, files: &[String]) -> Vec<FfiAuditError> {
        let mut errors = Vec::new();
        for f in files {
            let p = Path::new(f);
            let label = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(f.as_str())
                .to_string();
            let bytes = match fs::read(p) {
                Ok(b) => b,
                Err(e) => {
                    errors.push(FfiAuditError {
                        code: "E0903",
                        severity: "error",
                        stage: "lockfile",
                        symbol: label,
                        message: format!("Failed to read locked source `{}`: {}", f, e),
                    });
                    continue;
                }
            };
            let actual = sha256_hex(&bytes);
            match self.packages.get(&label) {
                Some(entry) if entry.sha256 == actual => {}
                Some(entry) => errors.push(FfiAuditError {
                    code: "E0903",
                    severity: "error",
                    stage: "lockfile",
                    symbol: label.clone(),
                    message: format!(
                        "SHA-256 mismatch for `{}` (expected {}, got {})",
                        label,
                        &entry.sha256[..entry.sha256.len().min(12)],
                        &actual[..actual.len().min(12)]
                    ),
                }),
                None => errors.push(FfiAuditError {
                    code: "E0903",
                    severity: "error",
                    stage: "lockfile",
                    symbol: label.clone(),
                    message: format!("Unpinned source file `{}` missing from fef9.lock.json", label),
                }),
            }
        }
        errors
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap()
    }
}
