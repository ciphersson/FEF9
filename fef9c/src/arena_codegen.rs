use std::fmt::Write;

#[derive(Debug, Clone)]
pub struct ArenaSpec { pub name: String, pub capacity_bytes: usize, pub default_align: usize }

pub fn emit_arena_llvm_ir(spec: &ArenaSpec) -> String {
    let mask = spec.default_align - 1;
    let inv_mask = !(mask as u64);
    let mut ir = String::new();
    writeln!(ir, "; Scoped Arena Codegen (Milestone 2.7)\n%struct.Arena_{n} = type {{ ptr, i64, i64 }}\n", n = spec.name).unwrap();
    writeln!(ir, "define ptr @arena_{n}_alloc(ptr noalias %arena, i64 %req) nounwind {{", n = spec.name).unwrap();
    writeln!(ir, "  %base = load ptr, ptr %arena, align 8\n  %cp = getelementptr inbounds %struct.Arena_{n}, ptr %arena, i32 0, i32 1\n  %cur = load i64, ptr %cp, align 8", n = spec.name).unwrap();
    writeln!(ir, "  %pad = add i64 %cur, {}\n  %al = and i64 %pad, {}\n  %nx = add i64 %al, %req\n  store i64 %nx, ptr %cp, align 8", mask, inv_mask).unwrap();
    writeln!(ir, "  %out = getelementptr inbounds i8, ptr %base, i64 %al\n  ret ptr %out\n}}").unwrap();
    ir
}
