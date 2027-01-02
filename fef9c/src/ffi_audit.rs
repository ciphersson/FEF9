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

#[derive(Debug, Clone, Serialize)]
pub struct BoundaryLocation {
    pub file: String,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditedExtern {
    pub name: String,
    pub params: usize,
    pub ret_type: String,
    pub is_variadic: bool,
    pub location: BoundaryLocation,
    pub documented: bool,
    pub contract_comment: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditedUnsafeBlock {
    pub function: String,
    pub is_pub: bool,
    pub declared_effects: Vec<String>,
    pub has_pre_contract: bool,
    pub location: BoundaryLocation,
    pub documented: bool,
    pub safety_comment: Option<String>,
    pub raw_ops_inside: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditedRawOp {
    pub function: String,
    pub op: String,
    pub kind: &'static str,
    pub in_unsafe: bool,
    pub location: BoundaryLocation,
}

#[derive(Debug, Clone, Serialize)]
pub struct CapabilitySummary {
    pub total_fns: usize,
    pub safe_fns: usize,
    pub unsafe_fns: usize,
    pub unsafe_block_count: usize,
    pub extern_count: usize,
    pub raw_op_count: usize,
    pub effects_used: Vec<String>,
    pub undocumented_unsafe_count: usize,
    pub undocumented_extern_count: usize,
    pub strict_clean: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct BoundaryAuditReport {
    pub schema_version: &'static str,
    pub tool: &'static str,
    pub file: String,
    pub mode: &'static str,
    pub strict: bool,
    pub ok: bool,
    pub capability_summary: CapabilitySummary,
    pub extern_imports: Vec<AuditedExtern>,
    pub unsafe_blocks: Vec<AuditedUnsafeBlock>,
    pub raw_ops: Vec<AuditedRawOp>,
    pub errors: Vec<serde_json::Value>,
}

fn byte_to_line_col_1based(src: &str, byte_pos: usize) -> (usize, usize) {
    let clamped = byte_pos.min(src.len());
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, ch) in src.char_indices() {
        if i >= clamped {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

fn skip_str_or_comment_bytes(bytes: &[u8], i: usize) -> Option<usize> {
    let n = bytes.len();
    if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'/' {
        let mut j = i + 2;
        while j < n && bytes[j] != b'\n' {
            j += 1;
        }
        return Some(j);
    }
    if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'*' {
        let mut j = i + 2;
        while j + 1 < n && !(bytes[j] == b'*' && bytes[j + 1] == b'/') {
            j += 1;
        }
        return Some((j + 2).min(n));
    }
    if bytes[i] == b'"' {
        let mut j = i + 1;
        while j < n {
            if bytes[j] == b'\\' && j + 1 < n {
                j += 2;
                continue;
            }
            if bytes[j] == b'"' {
                return Some(j + 1);
            }
            j += 1;
        }
        return Some(n);
    }
    None
}

fn is_ident_b(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn find_boundary_comment(src: &str, byte_pos: usize, prefixes: &[&str]) -> Option<String> {
    let (line, _) = byte_to_line_col_1based(src, byte_pos);
    if line <= 1 {
        return None;
    }
    let lines: Vec<&str> = src.lines().collect();
    let mut idx = (line - 2).min(lines.len().saturating_sub(1));
    loop {
        let t = lines[idx].trim();
        if let Some(body) = t.strip_prefix("//") {
            let trimmed = body.trim();
            let upper = trimmed.to_ascii_uppercase();
            if prefixes.iter().any(|p| upper.starts_with(p)) {
                return Some(trimmed.to_string());
            }
            if idx == 0 {
                break;
            }
            idx -= 1;
            continue;
        }
        break;
    }
    None
}

fn classify_raw_op(name: &str, extern_names: &HashSet<&str>) -> Option<&'static str> {
    if extern_names.contains(name) {
        return Some("extern_c");
    }
    if matches!(name, "mmio_read32" | "mmio_write32" | "mmio_read8" | "mmio_write8" | "dsb" | "wfe") {
        return Some("mmio");
    }
    if matches!(name, "alloc_bytes" | "free_bytes" | "realloc_bytes") {
        return Some("alloc_raw");
    }
    if RAW_HW_INTRINSICS.contains(&name)
        || matches!(name, "u64_to_ptr" | "ptr_to_u64")
        || name.starts_with("ptr_read__")
        || name.starts_with("ptr_write__")
        || name.starts_with("drop_in_place__")
    {
        return Some("raw_ptr");
    }
    None
}

fn find_matching_brace_bytes(bytes: &[u8], open_pos: usize) -> usize {
    let mut depth = 0i32;
    let mut i = open_pos;
    while i < bytes.len() {
        if let Some(next) = skip_str_or_comment_bytes(bytes, i) {
            i = next;
            continue;
        }
        if bytes[i] == b'{' {
            depth += 1;
        } else if bytes[i] == b'}' {
            depth -= 1;
            if depth == 0 {
                return i;
            }
        }
        i += 1;
    }
    bytes.len()
}

pub fn audit_boundaries(
    program: &Program,
    file: &str,
    source: &str,
    mode: crate::codegen::CompileMode,
    strict: bool,
) -> BoundaryAuditReport {
    let src = source.strip_prefix('\u{feff}').unwrap_or(source);
    let bytes = src.as_bytes();
    let extern_names: HashSet<&str> = program.extern_fns.iter().map(|e| e.name.as_str()).collect();
    let all_fns = program.all_functions();
    let fn_map: BTreeMap<&str, &crate::FnDecl> = all_fns.iter().map(|f| (f.name.as_str(), *f)).collect();

    let mut effects_set = std::collections::BTreeSet::new();
    for f in &all_fns {
        for e in &f.effects {
            effects_set.insert(e.clone());
        }
    }

    // 1. Audit `extern "C" fn` declarations with exact locations and doc comments
    let mut extern_locs: BTreeMap<String, usize> = BTreeMap::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(next) = skip_str_or_comment_bytes(bytes, i) {
            i = next;
            continue;
        }
        if bytes[i..].starts_with(b"extern") && (i == 0 || !is_ident_b(bytes[i - 1])) {
            let mut j = i + 6;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() { j += 1; }
            if bytes[j..].starts_with(b"\"C\"") {
                j += 3;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() { j += 1; }
                if bytes[j..].starts_with(b"fn") && (j + 2 >= bytes.len() || !is_ident_b(bytes[j + 2])) {
                    j += 2;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() { j += 1; }
                    let ns = j;
                    while j < bytes.len() && is_ident_b(bytes[j]) { j += 1; }
                    if j > ns {
                        let name = &src[ns..j];
                        extern_locs.entry(name.to_string()).or_insert(i);
                    }
                    i = j;
                    continue;
                }
            }
        }
        i += 1;
    }

    let mut extern_imports = Vec::new();
    let mut raw_errors: Vec<serde_json::Value> = Vec::new();
    let mut undocumented_extern_count = 0usize;
    for ex in &program.extern_fns {
        let pos = extern_locs.get(&ex.name).copied().unwrap_or(0);
        let (line, col) = byte_to_line_col_1based(src, pos);
        let comment = find_boundary_comment(src, pos, &["FFI:", "SAFETY:", "CONTRACT:"]);
        let documented = comment.is_some();
        if !documented {
            undocumented_extern_count += 1;
            if strict && extern_locs.contains_key(&ex.name) {
                raw_errors.push(serde_json::json!({
                    "code": "E0905",
                    "severity": "error",
                    "stage": "ffi_audit",
                    "symbol": ex.name,
                    "span": { "file": file, "start": pos, "end": pos + 6, "line": line, "col": col },
                    "message": format!("Undocumented `extern \"C\" fn {}` (add `// FFI: ...` or `// SAFETY: ...` immediately above)", ex.name),
                }));
            }
        }
        extern_imports.push(AuditedExtern {
            name: ex.name.clone(),
            params: ex.params.len(),
            ret_type: ex.ret_type.to_fef9(),
            is_variadic: ex.is_variadic,
            location: BoundaryLocation { file: file.into(), line, col },
            documented,
            contract_comment: comment,
        });
    }

    // 2. Scan function bodies for `unsafe { ... }` blocks and raw operations
    let mut fn_spans: Vec<(String, usize, usize)> = Vec::new();
    i = 0;
    while i < bytes.len() {
        if let Some(next) = skip_str_or_comment_bytes(bytes, i) {
            i = next;
            continue;
        }
        if bytes[i..].starts_with(b"fn")
            && (i == 0 || !is_ident_b(bytes[i - 1]))
            && (i + 2 >= bytes.len() || !is_ident_b(bytes[i + 2]))
        {
            let line_start = src[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
            if src[line_start..i].trim_start().starts_with("extern") {
                i += 2;
                continue;
            }
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() { j += 1; }
            let ns = j;
            while j < bytes.len() && is_ident_b(bytes[j]) { j += 1; }
            if j > ns {
                let fname = src[ns..j].to_string();
                let mut k = j;
                while k < bytes.len() {
                    if let Some(next) = skip_str_or_comment_bytes(bytes, k) {
                        k = next;
                        continue;
                    }
                    if bytes[k] == b'{' {
                        let look = src[j..k].trim_end();
                        if look.ends_with("pre") || look.contains("post(") {
                            let end_c = find_matching_brace_bytes(bytes, k);
                            k = end_c.saturating_add(1);
                            continue;
                        }
                        let end_b = find_matching_brace_bytes(bytes, k);
                        fn_spans.push((fname, k, end_b));
                        i = end_b.saturating_add(1);
                        break;
                    }
                    k += 1;
                }
                if k >= bytes.len() {
                    i = j;
                }
                continue;
            }
        }
        i += 1;
    }

    let mut unsafe_blocks = Vec::new();
    let mut raw_ops = Vec::new();
    let mut unsafe_fn_names: HashSet<String> = HashSet::new();
    let mut undocumented_unsafe_count = 0usize;

    for (fname, f_start, f_end) in &fn_spans {
        let mut active_unsafe_idx: Option<usize> = None;
        let mut active_unsafe_end: usize = 0;
        let mut p = *f_start;
        while p < *f_end && p < bytes.len() {
            if let Some(idx) = active_unsafe_idx {
                if p > active_unsafe_end {
                    active_unsafe_idx = None;
                } else {
                    let _ = idx;
                }
            }
            if let Some(next) = skip_str_or_comment_bytes(bytes, p) {
                p = next;
                continue;
            }
            if active_unsafe_idx.is_none()
                && bytes[p..].starts_with(b"unsafe")
                && (p == 0 || !is_ident_b(bytes[p - 1]))
                && (p + 6 >= bytes.len() || !is_ident_b(bytes[p + 6]))
            {
                let mut q = p + 6;
                while q < *f_end && bytes[q].is_ascii_whitespace() { q += 1; }
                if q < *f_end && bytes[q] == b'{' {
                    let u_end = find_matching_brace_bytes(bytes, q);
                    let (line, col) = byte_to_line_col_1based(src, p);
                    let comment = find_boundary_comment(src, p, &["SAFETY:", "CONTRACT:", "FFI:"]);
                    let documented = comment.is_some();
                    if !documented {
                        undocumented_unsafe_count += 1;
                        if strict {
                            raw_errors.push(serde_json::json!({
                                "code": "E0904",
                                "severity": "error",
                                "stage": "ffi_audit",
                                "symbol": fname,
                                "span": { "file": file, "start": p, "end": p + 6, "line": line, "col": col },
                                "message": format!("Undocumented `unsafe {{ ... }}` block in `{}` (add `// SAFETY: ...` immediately above)", fname),
                            }));
                        }
                    }
                    let decl = fn_map.get(fname.as_str()).copied();
                    unsafe_fn_names.insert(fname.clone());
                    let idx = unsafe_blocks.len();
                    unsafe_blocks.push(AuditedUnsafeBlock {
                        function: fname.clone(),
                        is_pub: decl.map(|d| d.is_pub).unwrap_or(false),
                        declared_effects: decl.map(|d| d.effects.clone()).unwrap_or_default(),
                        has_pre_contract: decl.map(|d| !d.pre_conds.is_empty()).unwrap_or(false),
                        location: BoundaryLocation { file: file.into(), line, col },
                        documented,
                        safety_comment: comment,
                        raw_ops_inside: Vec::new(),
                    });
                    active_unsafe_idx = Some(idx);
                    active_unsafe_end = u_end;
                    p = q.saturating_add(1);
                    continue;
                }
            }
            if is_ident_b(bytes[p]) && (p == 0 || !is_ident_b(bytes[p - 1])) {
                let id_start = p;
                while p < *f_end && is_ident_b(bytes[p]) { p += 1; }
                let ident = &src[id_start..p];
                let mut ws = p;
                while ws < *f_end && bytes[ws].is_ascii_whitespace() { ws += 1; }
                if ws < *f_end && bytes[ws] == b'(' {
                    if let Some(kind) = classify_raw_op(ident, &extern_names) {
                        let in_unsafe = if let Some(idx) = active_unsafe_idx {
                            if id_start <= active_unsafe_end {
                                let ops = &mut unsafe_blocks[idx].raw_ops_inside;
                                if !ops.iter().any(|s| s == ident) {
                                    ops.push(ident.to_string());
                                }
                                true
                            } else {
                                active_unsafe_idx = None;
                                false
                            }
                        } else {
                            false
                        };
                        let (line, col) = byte_to_line_col_1based(src, id_start);
                        raw_ops.push(AuditedRawOp {
                            function: fname.clone(),
                            op: ident.to_string(),
                            kind,
                            in_unsafe,
                            location: BoundaryLocation { file: file.into(), line, col },
                        });
                    }
                }
                continue;
            }
            p += 1;
        }
    }

    // 3. Reuse E0901 / E0902 semantic audit errors
    for e in audit_program(program) {
        raw_errors.push(serde_json::to_value(e).unwrap());
    }
    let errors = crate::diag::enrich_diagnostics(raw_errors, file, src);
    let total_fns = all_fns.len();
    let unsafe_fns = unsafe_fn_names.len();
    let safe_fns = total_fns.saturating_sub(unsafe_fns);
    let strict_clean = errors.is_empty() && undocumented_unsafe_count == 0 && undocumented_extern_count == 0;
    let mode_str = match mode {
        crate::codegen::CompileMode::Bare => "bare",
        crate::codegen::CompileMode::Managed => "managed",
    };

    BoundaryAuditReport {
        schema_version: "1.0",
        tool: concat!("fef9-audit ", env!("CARGO_PKG_VERSION")),
        file: file.into(),
        mode: mode_str,
        strict,
        ok: errors.is_empty(),
        capability_summary: CapabilitySummary {
            total_fns,
            safe_fns,
            unsafe_fns,
            unsafe_block_count: unsafe_blocks.len(),
            extern_count: extern_imports.len(),
            raw_op_count: raw_ops.len(),
            effects_used: effects_set.into_iter().collect(),
            undocumented_unsafe_count,
            undocumented_extern_count,
            strict_clean,
        },
        extern_imports,
        unsafe_blocks,
        raw_ops,
        errors,
    }
}
