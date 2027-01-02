use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use crate::comptime::{ComptimeEvaluator, ComptimeExpr, ComptimeFn, ComptimeStmt, ConstValue};
use crate::debuginfo::{DebugFormat, DebugInfoBuilder};
use crate::layout::{ComputedLayout, FieldType, StructField, StructRepr, compute_struct_layout};
use crate::monomorph::monomorphize_program;
use crate::{EnumDecl, Expr, FnDecl, MatchArm, Pattern, Program, Stmt, StructDecl, TypeExpr, VariantPayload};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileMode {
    Managed,
    Bare,
}

#[derive(Clone)]
struct LocalVar {
    ptr_reg: String,
    ty: TypeExpr,
    is_ssa_val: bool,
}

#[derive(Clone)]
struct FnInfo {
    params: Vec<(String, TypeExpr)>,
    ret_type: TypeExpr,
    is_variadic: bool,
}

#[derive(Clone)]
struct ArenaInfo {
    base_reg: String,
    cursor_ptr: String,
    cap_reg: String,
}

#[derive(Clone)]
struct DropEntry {
    name: String,
    slot_ptr: String,
    ty: TypeExpr,
    flag_ptr: String,
}

const AARCH64_RPI4_BOOT_ASM: &str = r#"module asm ".section .text.boot, \22ax\22"
module asm ".global _start"
module asm "_start:"
module asm "    mrs x0, mpidr_el1"
module asm "    and x0, x0, #3"
module asm "    cbnz x0, .Lpark"
module asm "    mrs x0, CurrentEL"
module asm "    and x0, x0, #0xC"
module asm "    cmp x0, #0xC"
module asm "    b.eq .Lel3"
module asm "    cmp x0, #0x8"
module asm "    b.eq .Lel2"
module asm "    b .Lel1"
module asm ".Lel3:"
module asm "    mov x0, #0x5b1"
module asm "    msr scr_el3, x0"
module asm "    mov x0, #0x3c9"
module asm "    msr spsr_el3, x0"
module asm "    adr x0, .Lel2"
module asm "    msr elr_el3, x0"
module asm "    eret"
module asm ".Lel2:"
module asm "    mrs x0, cnthctl_el2"
module asm "    orr x0, x0, #3"
module asm "    msr cnthctl_el2, x0"
module asm "    msr cntvoff_el2, xzr"
module asm "    mov x0, #(1 << 31)"
module asm "    msr hcr_el2, x0"
module asm "    msr cptr_el2, xzr"
module asm "    mov x0, #0x3c5"
module asm "    msr spsr_el2, x0"
module asm "    adr x0, .Lel1"
module asm "    msr elr_el2, x0"
module asm "    eret"
module asm ".Lel1:"
module asm "    mov x0, #(3 << 20)"
module asm "    msr cpacr_el1, x0"
module asm "    isb"
module asm "    adrp x0, __stack_top"
module asm "    add x0, x0, :lo12:__stack_top"
module asm "    mov sp, x0"
module asm "    adrp x0, __bss_start"
module asm "    add x0, x0, :lo12:__bss_start"
module asm "    adrp x1, __bss_end"
module asm "    add x1, x1, :lo12:__bss_end"
module asm ".Lbss_loop:"
module asm "    cmp x0, x1"
module asm "    b.hs .Lbss_done"
module asm "    str xzr, [x0], #8"
module asm "    b .Lbss_loop"
module asm ".Lbss_done:"
module asm "    bl kernel_main"
module asm ".Lpark:"
module asm "    wfe"
module asm "    b .Lpark"
module asm ".section .text"
"#;

const CPU_DISPATCH_ATTRS_X86_IR: &str = r#"attributes #20 = { noinline nounwind "target-features"="-avx,-avx2,-fma" }
attributes #21 = { noinline nounwind "target-features"="+avx,-avx2,-fma" }
attributes #22 = { noinline nounwind "target-features"="+avx2,+fma" }
"#;

const CPU_DISPATCH_X86_MANAGED_IR: &str = r#"@__fef9_cpu_tier_cache = internal global i32 -1, align 4
@.str.fef9_force_cpu = private unnamed_addr constant [20 x i8] c"FEF9_FORCE_CPU_TIER\00", align 1

define internal i32 @__fef9_cpu_tier() #20 {
entry:
  %cached = load i32, ptr @__fef9_cpu_tier_cache, align 4
  %is_cached = icmp sge i32 %cached, 0
  br i1 %is_cached, label %ret_cached, label %probe
ret_cached:
  ret i32 %cached
probe:
  %r0 = call { i32, i32, i32, i32 } asm sideeffect "cpuid", "={ax},={bx},={cx},={dx},{ax},{cx},~{dirflag},~{fpsr},~{flags}"(i32 0, i32 0)
  %max_leaf = extractvalue { i32, i32, i32, i32 } %r0, 0
  %r1 = call { i32, i32, i32, i32 } asm sideeffect "cpuid", "={ax},={bx},={cx},={dx},{ax},{cx},~{dirflag},~{fpsr},~{flags}"(i32 1, i32 0)
  %ecx1 = extractvalue { i32, i32, i32, i32 } %r1, 2
  %osxsave_bit = and i32 %ecx1, 134217728
  %avx_bit = and i32 %ecx1, 268435456
  %has_ox = icmp ne i32 %osxsave_bit, 0
  %has_avx_cpu = icmp ne i32 %avx_bit, 0
  %can_xgetbv = and i1 %has_ox, %has_avx_cpu
  br i1 %can_xgetbv, label %check_xcr0, label %check_override_0
check_xcr0:
  %xg = call { i32, i32 } asm sideeffect ".byte 0x0f, 0x01, 0xd0", "={ax},={dx},{cx},~{dirflag},~{fpsr},~{flags}"(i32 0)
  %xcr0_lo = extractvalue { i32, i32 } %xg, 0
  %xcr0_bits = and i32 %xcr0_lo, 6
  %xcr0_ok = icmp eq i32 %xcr0_bits, 6
  br i1 %xcr0_ok, label %have_avx, label %check_override_0
have_avx:
  %fma_bit = and i32 %ecx1, 4096
  %has_fma = icmp ne i32 %fma_bit, 0
  %has_leaf7 = icmp uge i32 %max_leaf, 7
  %try_avx2 = and i1 %has_fma, %has_leaf7
  br i1 %try_avx2, label %check_avx2, label %check_override_1
check_avx2:
  %r7 = call { i32, i32, i32, i32 } asm sideeffect "cpuid", "={ax},={bx},={cx},={dx},{ax},{cx},~{dirflag},~{fpsr},~{flags}"(i32 7, i32 0)
  %ebx7 = extractvalue { i32, i32, i32, i32 } %r7, 1
  %avx2_bit = and i32 %ebx7, 32
  %has_avx2 = icmp ne i32 %avx2_bit, 0
  %hw_t2 = select i1 %has_avx2, i32 2, i32 1
  br label %check_override
check_override_0:
  br label %check_override
check_override_1:
  br label %check_override
check_override:
  %hw_tier = phi i32 [ 0, %check_override_0 ], [ 1, %check_override_1 ], [ %hw_t2, %check_avx2 ]
  %envp = call ptr @getenv(ptr @.str.fef9_force_cpu)
  %has_env = icmp ne ptr %envp, null
  br i1 %has_env, label %parse_env, label %store_and_ret
parse_env:
  %b0 = load i8, ptr %envp, align 1
  %is_0 = icmp eq i8 %b0, 48
  %is_s = icmp eq i8 %b0, 115
  %want_0 = or i1 %is_0, %is_s
  br i1 %want_0, label %clamp_0, label %check_1
clamp_0:
  br label %clamp_done
check_1:
  %is_1 = icmp eq i8 %b0, 49
  br i1 %is_1, label %clamp_1, label %check_2
clamp_1:
  br label %clamp_done
check_2:
  %is_2 = icmp eq i8 %b0, 50
  br i1 %is_2, label %clamp_2, label %check_a
clamp_2:
  br label %clamp_done
check_a:
  %is_a = icmp eq i8 %b0, 97
  br i1 %is_a, label %check_avx_str, label %no_override
check_avx_str:
  %p1 = getelementptr inbounds i8, ptr %envp, i64 1
  %p2 = getelementptr inbounds i8, ptr %envp, i64 2
  %p3 = getelementptr inbounds i8, ptr %envp, i64 3
  %b1 = load i8, ptr %p1, align 1
  %b2 = load i8, ptr %p2, align 1
  %b3 = load i8, ptr %p3, align 1
  %is_v = icmp eq i8 %b1, 118
  %is_x = icmp eq i8 %b2, 120
  %is_vx = and i1 %is_v, %is_x
  br i1 %is_vx, label %check_avx_tail, label %no_override
check_avx_tail:
  %is_nul = icmp eq i8 %b3, 0
  br i1 %is_nul, label %clamp_1_s, label %check_avx2_d
clamp_1_s:
  br label %clamp_done
check_avx2_d:
  %is_d2 = icmp eq i8 %b3, 50
  br i1 %is_d2, label %clamp_2_s, label %no_override
clamp_2_s:
  br label %clamp_done
no_override:
  br label %clamp_done
clamp_done:
  %req = phi i32 [ 0, %clamp_0 ], [ 1, %clamp_1 ], [ 2, %clamp_2 ], [ 1, %clamp_1_s ], [ 2, %clamp_2_s ], [ %hw_tier, %no_override ]
  %lt_hw = icmp slt i32 %req, %hw_tier
  %clamped = select i1 %lt_hw, i32 %req, i32 %hw_tier
  br label %store_and_ret
store_and_ret:
  %eff = phi i32 [ %hw_tier, %check_override ], [ %clamped, %clamp_done ]
  store i32 %eff, ptr @__fef9_cpu_tier_cache, align 4
  ret i32 %eff
}
"#;

const CPU_DISPATCH_X86_BARE_IR: &str = r#"@__fef9_cpu_tier_cache = internal global i32 -1, align 4

define internal i32 @__fef9_cpu_tier() #20 {
entry:
  %cached = load i32, ptr @__fef9_cpu_tier_cache, align 4
  %is_cached = icmp sge i32 %cached, 0
  br i1 %is_cached, label %ret_cached, label %probe
ret_cached:
  ret i32 %cached
probe:
  %r0 = call { i32, i32, i32, i32 } asm sideeffect "cpuid", "={ax},={bx},={cx},={dx},{ax},{cx},~{dirflag},~{fpsr},~{flags}"(i32 0, i32 0)
  %max_leaf = extractvalue { i32, i32, i32, i32 } %r0, 0
  %r1 = call { i32, i32, i32, i32 } asm sideeffect "cpuid", "={ax},={bx},={cx},={dx},{ax},{cx},~{dirflag},~{fpsr},~{flags}"(i32 1, i32 0)
  %ecx1 = extractvalue { i32, i32, i32, i32 } %r1, 2
  %osxsave_bit = and i32 %ecx1, 134217728
  %avx_bit = and i32 %ecx1, 268435456
  %has_ox = icmp ne i32 %osxsave_bit, 0
  %has_avx_cpu = icmp ne i32 %avx_bit, 0
  %can_xgetbv = and i1 %has_ox, %has_avx_cpu
  br i1 %can_xgetbv, label %check_xcr0, label %store_0
check_xcr0:
  %xg = call { i32, i32 } asm sideeffect ".byte 0x0f, 0x01, 0xd0", "={ax},={dx},{cx},~{dirflag},~{fpsr},~{flags}"(i32 0)
  %xcr0_lo = extractvalue { i32, i32 } %xg, 0
  %xcr0_bits = and i32 %xcr0_lo, 6
  %xcr0_ok = icmp eq i32 %xcr0_bits, 6
  br i1 %xcr0_ok, label %have_avx, label %store_0
have_avx:
  %fma_bit = and i32 %ecx1, 4096
  %has_fma = icmp ne i32 %fma_bit, 0
  %has_leaf7 = icmp uge i32 %max_leaf, 7
  %try_avx2 = and i1 %has_fma, %has_leaf7
  br i1 %try_avx2, label %check_avx2, label %store_1
check_avx2:
  %r7 = call { i32, i32, i32, i32 } asm sideeffect "cpuid", "={ax},={bx},={cx},={dx},{ax},{cx},~{dirflag},~{fpsr},~{flags}"(i32 7, i32 0)
  %ebx7 = extractvalue { i32, i32, i32, i32 } %r7, 1
  %avx2_bit = and i32 %ebx7, 32
  %has_avx2 = icmp ne i32 %avx2_bit, 0
  %hw_t2 = select i1 %has_avx2, i32 2, i32 1
  store i32 %hw_t2, ptr @__fef9_cpu_tier_cache, align 4
  ret i32 %hw_t2
store_0:
  store i32 0, ptr @__fef9_cpu_tier_cache, align 4
  ret i32 0
store_1:
  store i32 1, ptr @__fef9_cpu_tier_cache, align 4
  ret i32 1
}
"#;

const CPU_DISPATCH_PORTABLE_IR: &str = r#"define internal i32 @__fef9_cpu_tier() nounwind {
entry:
  ret i32 0
}
"#;

const SIMD_MATMUL_DISPATCH_X86_IR: &str = r#"define internal void @__fef9_matmul_f64_simd(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) #20 {
entry:
  %tier = call i32 @__fef9_cpu_tier()
  switch i32 %tier, label %sse2 [
    i32 2, label %avx2_fma
    i32 1, label %avx
  ]
avx2_fma:
  call void @__fef9_matmul_f64_avx2_fma(ptr %a, ptr %b, ptr %out, i64 %n)
  ret void
avx:
  call void @__fef9_matmul_f64_avx(ptr %a, ptr %b, ptr %out, i64 %n)
  ret void
sse2:
  call void @__fef9_matmul_f64_sse2(ptr %a, ptr %b, ptr %out, i64 %n)
  ret void
}

define internal void @__fef9_matmul_f64_sse2(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) #20 {
entry:
  %jj = alloca i64, align 8
  %kk = alloca i64, align 8
  %ii = alloca i64, align 8
  %j = alloca i64, align 8
  %k = alloca i64, align 8
  %i = alloca i64, align 8
  store i64 0, ptr %jj, align 8
  br label %jj.cond
jj.cond:
  %jjv = load i64, ptr %jj, align 8
  %jjc = icmp slt i64 %jjv, %n
  br i1 %jjc, label %jj.body, label %done
jj.body:
  %jj64 = add i64 %jjv, 64
  %jend_c = icmp slt i64 %jj64, %n
  %jend = select i1 %jend_c, i64 %jj64, i64 %n
  store i64 0, ptr %kk, align 8
  br label %kk.cond
kk.cond:
  %kkv = load i64, ptr %kk, align 8
  %kkc = icmp slt i64 %kkv, %n
  br i1 %kkc, label %kk.body, label %jj.step
kk.body:
  %kk64 = add i64 %kkv, 64
  %kend_c = icmp slt i64 %kk64, %n
  %kend = select i1 %kend_c, i64 %kk64, i64 %n
  store i64 0, ptr %ii, align 8
  br label %ii.cond
ii.cond:
  %iiv = load i64, ptr %ii, align 8
  %iic = icmp slt i64 %iiv, %n
  br i1 %iic, label %ii.body, label %kk.step
ii.body:
  %ii64 = add i64 %iiv, 64
  %iend_c = icmp slt i64 %ii64, %n
  %iend = select i1 %iend_c, i64 %ii64, i64 %n
  store i64 %jjv, ptr %j, align 8
  br label %j.cond
j.cond:
  %jv = load i64, ptr %j, align 8
  %jc = icmp slt i64 %jv, %jend
  br i1 %jc, label %j.body, label %ii.step
j.body:
  %jn = mul i64 %jv, %n
  store i64 %kkv, ptr %k, align 8
  br label %k.cond
k.cond:
  %kv = load i64, ptr %k, align 8
  %kc = icmp slt i64 %kv, %kend
  br i1 %kc, label %k.body, label %j.step
k.body:
  %kn = mul i64 %kv, %n
  %bi = add i64 %jn, %kv
  %bp = getelementptr inbounds double, ptr %b, i64 %bi
  %bs = load double, ptr %bp, align 8
  store i64 %iiv, ptr %i, align 8
  br label %i.cond
i.cond:
  %iv = load i64, ptr %i, align 8
  %ic = icmp slt i64 %iv, %iend
  br i1 %ic, label %i.body, label %k.step
i.body:
  %ai = add i64 %kn, %iv
  %oi = add i64 %jn, %iv
  %ap = getelementptr inbounds double, ptr %a, i64 %ai
  %op = getelementptr inbounds double, ptr %out, i64 %oi
  %av = load double, ptr %ap, align 8
  %ov = load double, ptr %op, align 8
  %prod = fmul double %av, %bs
  %sum = fadd double %ov, %prod
  store double %sum, ptr %op, align 8
  %inext = add i64 %iv, 1
  store i64 %inext, ptr %i, align 8
  br label %i.cond
k.step:
  %knext = add i64 %kv, 1
  store i64 %knext, ptr %k, align 8
  br label %k.cond
j.step:
  %jnext = add i64 %jv, 1
  store i64 %jnext, ptr %j, align 8
  br label %j.cond
ii.step:
  %iinext = add i64 %iiv, 64
  store i64 %iinext, ptr %ii, align 8
  br label %ii.cond
kk.step:
  %kknext = add i64 %kkv, 64
  store i64 %kknext, ptr %kk, align 8
  br label %kk.cond
jj.step:
  %jjnext = add i64 %jjv, 64
  store i64 %jjnext, ptr %jj, align 8
  br label %jj.cond
done:
  ret void
}
"#;

const SIMD_MATMUL_F32_DISPATCH_X86_IR: &str = r#"define internal void @__fef9_matmul_f32_simd(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) #20 {
entry:
  %tier = call i32 @__fef9_cpu_tier()
  switch i32 %tier, label %sse2 [
    i32 2, label %avx2_fma
    i32 1, label %avx
  ]
avx2_fma:
  call void @__fef9_matmul_f32_avx2_fma(ptr %a, ptr %b, ptr %out, i64 %n)
  ret void
avx:
  call void @__fef9_matmul_f32_avx(ptr %a, ptr %b, ptr %out, i64 %n)
  ret void
sse2:
  call void @__fef9_matmul_f32_sse2(ptr %a, ptr %b, ptr %out, i64 %n)
  ret void
}

define internal void @__fef9_matmul_f32_sse2(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) #20 {
entry:
  %i = alloca i64, align 8
  %k = alloca i64, align 8
  %j = alloca i64, align 8
  store i64 0, ptr %i, align 8
  br label %si.cond
si.cond:
  %siv = load i64, ptr %i, align 8
  %sic = icmp slt i64 %siv, %n
  br i1 %sic, label %si.body, label %done
si.body:
  %sin = mul i64 %siv, %n
  store i64 0, ptr %k, align 8
  br label %sk.cond
sk.cond:
  %skv = load i64, ptr %k, align 8
  %skc = icmp slt i64 %skv, %n
  br i1 %skc, label %sk.body, label %si.step
sk.body:
  %skn = mul i64 %skv, %n
  %sai = add i64 %sin, %skv
  %sap = getelementptr inbounds float, ptr %a, i64 %sai
  %sas = load float, ptr %sap, align 4
  store i64 0, ptr %j, align 8
  br label %sj.cond
sj.cond:
  %sjv = load i64, ptr %j, align 8
  %sjc = icmp slt i64 %sjv, %n
  br i1 %sjc, label %sj.body, label %sk.step
sj.body:
  %sbi = add i64 %skn, %sjv
  %soi = add i64 %sin, %sjv
  %sbp = getelementptr inbounds float, ptr %b, i64 %sbi
  %sop = getelementptr inbounds float, ptr %out, i64 %soi
  %sbv = load float, ptr %sbp, align 4
  %sov = load float, ptr %sop, align 4
  %sp = fmul float %sas, %sbv
  %ss = fadd float %sov, %sp
  store float %ss, ptr %sop, align 4
  %sjn = add i64 %sjv, 1
  store i64 %sjn, ptr %j, align 8
  br label %sj.cond
sk.step:
  %sknx = add i64 %skv, 1
  store i64 %sknx, ptr %k, align 8
  br label %sk.cond
si.step:
  %sinx = add i64 %siv, 1
  store i64 %sinx, ptr %i, align 8
  br label %si.cond
done:
  ret void
}
"#;

const SIMD_MATMUL_HELPER_IR: &str = r#"define internal void @__fef9_matmul_f64_simd(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) nounwind {
entry:
  %jj = alloca i64, align 8
  %kk = alloca i64, align 8
  %ii = alloca i64, align 8
  %j = alloca i64, align 8
  %i = alloca i64, align 8
  %k = alloca i64, align 8
  %c0s = alloca <4 x double>, align 32
  %c1s = alloca <4 x double>, align 32
  %c2s = alloca <4 x double>, align 32
  %c3s = alloca <4 x double>, align 32
  %n4 = and i64 %n, -4
  %rem = and i64 %n, 3
  %has_rem = icmp ne i64 %rem, 0
  br i1 %has_rem, label %scalar.entry, label %tile.entry

tile.entry:
  store i64 0, ptr %jj, align 8
  br label %jj.cond
jj.cond:
  %jjv = load i64, ptr %jj, align 8
  %jjc = icmp slt i64 %jjv, %n4
  br i1 %jjc, label %jj.body, label %done
jj.body:
  %jj64 = add i64 %jjv, 64
  %jend_c = icmp slt i64 %jj64, %n4
  %jend = select i1 %jend_c, i64 %jj64, i64 %n4
  store i64 0, ptr %kk, align 8
  br label %kk.cond
kk.cond:
  %kkv = load i64, ptr %kk, align 8
  %kkc = icmp slt i64 %kkv, %n
  br i1 %kkc, label %kk.body, label %jj.step
kk.body:
  %kk64 = add i64 %kkv, 64
  %kend_c = icmp slt i64 %kk64, %n
  %kend = select i1 %kend_c, i64 %kk64, i64 %n
  store i64 0, ptr %ii, align 8
  br label %ii.cond
ii.cond:
  %iiv = load i64, ptr %ii, align 8
  %iic = icmp slt i64 %iiv, %n4
  br i1 %iic, label %ii.body, label %kk.step
ii.body:
  %ii64 = add i64 %iiv, 64
  %iend_c = icmp slt i64 %ii64, %n4
  %iend = select i1 %iend_c, i64 %ii64, i64 %n4
  store i64 %jjv, ptr %j, align 8
  br label %j.cond
j.cond:
  %jv = load i64, ptr %j, align 8
  %jc = icmp slt i64 %jv, %jend
  br i1 %jc, label %j.body, label %ii.step
j.body:
  %j0n = mul i64 %jv, %n
  %j1 = add i64 %jv, 1
  %j1n = mul i64 %j1, %n
  %j2 = add i64 %jv, 2
  %j2n = mul i64 %j2, %n
  %j3 = add i64 %jv, 3
  %j3n = mul i64 %j3, %n
  store i64 %iiv, ptr %i, align 8
  br label %i.cond
i.cond:
  %iv = load i64, ptr %i, align 8
  %ic = icmp slt i64 %iv, %iend
  br i1 %ic, label %i.body, label %j.step
i.body:
  %oi0 = add i64 %j0n, %iv
  %oi1 = add i64 %j1n, %iv
  %oi2 = add i64 %j2n, %iv
  %oi3 = add i64 %j3n, %iv
  %op0 = getelementptr inbounds double, ptr %out, i64 %oi0
  %op1 = getelementptr inbounds double, ptr %out, i64 %oi1
  %op2 = getelementptr inbounds double, ptr %out, i64 %oi2
  %op3 = getelementptr inbounds double, ptr %out, i64 %oi3
  %cv0 = load <4 x double>, ptr %op0, align 8
  %cv1 = load <4 x double>, ptr %op1, align 8
  %cv2 = load <4 x double>, ptr %op2, align 8
  %cv3 = load <4 x double>, ptr %op3, align 8
  store <4 x double> %cv0, ptr %c0s, align 32
  store <4 x double> %cv1, ptr %c1s, align 32
  store <4 x double> %cv2, ptr %c2s, align 32
  store <4 x double> %cv3, ptr %c3s, align 32
  store i64 %kkv, ptr %k, align 8
  br label %k.cond
k.cond:
  %kv = load i64, ptr %k, align 8
  %kc = icmp slt i64 %kv, %kend
  br i1 %kc, label %k.body, label %i.store
k.body:
  %kn = mul i64 %kv, %n
  %ai = add i64 %kn, %iv
  %ap = getelementptr inbounds double, ptr %a, i64 %ai
  %av = load <4 x double>, ptr %ap, align 8
  %bi0 = add i64 %j0n, %kv
  %bi1 = add i64 %j1n, %kv
  %bi2 = add i64 %j2n, %kv
  %bi3 = add i64 %j3n, %kv
  %bp0 = getelementptr inbounds double, ptr %b, i64 %bi0
  %bp1 = getelementptr inbounds double, ptr %b, i64 %bi1
  %bp2 = getelementptr inbounds double, ptr %b, i64 %bi2
  %bp3 = getelementptr inbounds double, ptr %b, i64 %bi3
  %bs0 = load double, ptr %bp0, align 8
  %bs1 = load double, ptr %bp1, align 8
  %bs2 = load double, ptr %bp2, align 8
  %bs3 = load double, ptr %bp3, align 8
  %bt0 = insertelement <4 x double> poison, double %bs0, i32 0
  %bv0 = shufflevector <4 x double> %bt0, <4 x double> poison, <4 x i32> zeroinitializer
  %bt1 = insertelement <4 x double> poison, double %bs1, i32 0
  %bv1 = shufflevector <4 x double> %bt1, <4 x double> poison, <4 x i32> zeroinitializer
  %bt2 = insertelement <4 x double> poison, double %bs2, i32 0
  %bv2 = shufflevector <4 x double> %bt2, <4 x double> poison, <4 x i32> zeroinitializer
  %bt3 = insertelement <4 x double> poison, double %bs3, i32 0
  %bv3 = shufflevector <4 x double> %bt3, <4 x double> poison, <4 x i32> zeroinitializer
  %r0 = load <4 x double>, ptr %c0s, align 32
  %r1 = load <4 x double>, ptr %c1s, align 32
  %r2 = load <4 x double>, ptr %c2s, align 32
  %r3 = load <4 x double>, ptr %c3s, align 32
  %f0 = call <4 x double> @llvm.fmuladd.v4f64(<4 x double> %av, <4 x double> %bv0, <4 x double> %r0)
  %f1 = call <4 x double> @llvm.fmuladd.v4f64(<4 x double> %av, <4 x double> %bv1, <4 x double> %r1)
  %f2 = call <4 x double> @llvm.fmuladd.v4f64(<4 x double> %av, <4 x double> %bv2, <4 x double> %r2)
  %f3 = call <4 x double> @llvm.fmuladd.v4f64(<4 x double> %av, <4 x double> %bv3, <4 x double> %r3)
  store <4 x double> %f0, ptr %c0s, align 32
  store <4 x double> %f1, ptr %c1s, align 32
  store <4 x double> %f2, ptr %c2s, align 32
  store <4 x double> %f3, ptr %c3s, align 32
  %knext = add i64 %kv, 1
  store i64 %knext, ptr %k, align 8
  br label %k.cond
i.store:
  %s0 = load <4 x double>, ptr %c0s, align 32
  %s1 = load <4 x double>, ptr %c1s, align 32
  %s2 = load <4 x double>, ptr %c2s, align 32
  %s3 = load <4 x double>, ptr %c3s, align 32
  store <4 x double> %s0, ptr %op0, align 8
  store <4 x double> %s1, ptr %op1, align 8
  store <4 x double> %s2, ptr %op2, align 8
  store <4 x double> %s3, ptr %op3, align 8
  %inext = add i64 %iv, 4
  store i64 %inext, ptr %i, align 8
  br label %i.cond
j.step:
  %jnext = add i64 %jv, 4
  store i64 %jnext, ptr %j, align 8
  br label %j.cond
ii.step:
  %iinext = add i64 %iiv, 64
  store i64 %iinext, ptr %ii, align 8
  br label %ii.cond
kk.step:
  %kknext = add i64 %kkv, 64
  store i64 %kknext, ptr %kk, align 8
  br label %kk.cond
jj.step:
  %jjnext = add i64 %jjv, 64
  store i64 %jjnext, ptr %jj, align 8
  br label %jj.cond

scalar.entry:
  store i64 0, ptr %j, align 8
  br label %sj.cond
sj.cond:
  %sjv = load i64, ptr %j, align 8
  %sjc = icmp slt i64 %sjv, %n
  br i1 %sjc, label %sj.body, label %done
sj.body:
  %sjn = mul i64 %sjv, %n
  store i64 0, ptr %k, align 8
  br label %sk.cond
sk.cond:
  %skv = load i64, ptr %k, align 8
  %skc = icmp slt i64 %skv, %n
  br i1 %skc, label %sk.body, label %sj.step
sk.body:
  %skn = mul i64 %skv, %n
  %sbi = add i64 %sjn, %skv
  %sbp = getelementptr inbounds double, ptr %b, i64 %sbi
  %sbs = load double, ptr %sbp, align 8
  store i64 0, ptr %i, align 8
  br label %si.cond
si.cond:
  %siv = load i64, ptr %i, align 8
  %sic = icmp slt i64 %siv, %n
  br i1 %sic, label %si.body, label %sk.step
si.body:
  %sai = add i64 %skn, %siv
  %soi = add i64 %sjn, %siv
  %sap = getelementptr inbounds double, ptr %a, i64 %sai
  %sop = getelementptr inbounds double, ptr %out, i64 %soi
  %sav = load double, ptr %sap, align 8
  %sov = load double, ptr %sop, align 8
  %sp = fmul double %sav, %sbs
  %ss = fadd double %sov, %sp
  store double %ss, ptr %sop, align 8
  %sinext = add i64 %siv, 1
  store i64 %sinext, ptr %i, align 8
  br label %si.cond
sk.step:
  %sknext = add i64 %skv, 1
  store i64 %sknext, ptr %k, align 8
  br label %sk.cond
sj.step:
  %sjnext = add i64 %sjv, 1
  store i64 %sjnext, ptr %j, align 8
  br label %sj.cond

done:
  ret void
}
"#;

const RSQRT_X86_HELPER_IR: &str = r#"declare <4 x float> @llvm.x86.sse.rsqrt.ss(<4 x float>)

define internal double @__fef9_rsqrt_f64(double %x) nounwind alwaysinline {
entry:
  %xf = fptrunc double %x to float
  %v0 = insertelement <4 x float> poison, float %xf, i32 0
  %rv = call <4 x float> @llvm.x86.sse.rsqrt.ss(<4 x float> %v0)
  %rf = extractelement <4 x float> %rv, i32 0
  %y0 = fpext float %rf to double
  %xh = fmul double %x, 5.000000e-01
  %y0sq = fmul double %y0, %y0
  %t0 = fmul double %xh, %y0sq
  %d0 = fsub double 1.500000e+00, %t0
  %y1 = fmul double %y0, %d0
  %y1sq = fmul double %y1, %y1
  %t1 = fmul double %xh, %y1sq
  %d1 = fsub double 1.500000e+00, %t1
  %y2 = fmul double %y1, %d1
  %y2sq = fmul double %y2, %y2
  %t2 = fmul double %xh, %y2sq
  %d2 = fsub double 1.500000e+00, %t2
  %y3 = fmul double %y2, %d2
  ret double %y3
}
"#;

const RSQRT_PORTABLE_HELPER_IR: &str = r#"define internal double @__fef9_rsqrt_f64(double %x) nounwind alwaysinline {
entry:
  %s = call double @llvm.sqrt.f64(double %x)
  %r = fdiv double 1.000000e+00, %s
  ret double %r
}
"#;

const FILE_IO_HELPERS_IR: &str = r#"define internal i64 @__fef9_file_size(ptr %path) nounwind {
entry:
  %fp = call ptr @fopen(ptr %path, ptr @.str.fef9_rb)
  %isnull = icmp eq ptr %fp, null
  br i1 %isnull, label %fail, label %ok
fail:
  ret i64 -1
ok:
  %s1 = call i32 @fseek(ptr %fp, i64 0, i32 2)
  %sz = call i64 @ftell(ptr %fp)
  %cl = call i32 @fclose(ptr %fp)
  ret i64 %sz
}

define internal ptr @__fef9_file_read_all(ptr %path, ptr %out_len) nounwind {
entry:
  store i64 0, ptr %out_len, align 8
  %fp = call ptr @fopen(ptr %path, ptr @.str.fef9_rb)
  %isnull = icmp eq ptr %fp, null
  br i1 %isnull, label %fail, label %open_ok
fail:
  ret ptr null
open_ok:
  %s1 = call i32 @fseek(ptr %fp, i64 0, i32 2)
  %sz = call i64 @ftell(ptr %fp)
  %s2 = call i32 @fseek(ptr %fp, i64 0, i32 0)
  %bad = icmp slt i64 %sz, 0
  br i1 %bad, label %bad_sz, label %alloc
bad_sz:
  %cl0 = call i32 @fclose(ptr %fp)
  ret ptr null
alloc:
  %asz = add i64 %sz, 1
  %buf = call ptr @malloc(i64 %asz)
  %bnull = icmp eq ptr %buf, null
  br i1 %bnull, label %bad_sz, label %check_read
check_read:
  %gt0 = icmp sgt i64 %sz, 0
  br i1 %gt0, label %do_read, label %finish_zero
do_read:
  %nr = call i64 @fread(ptr %buf, i64 1, i64 %sz, ptr %fp)
  %cl1 = call i32 @fclose(ptr %fp)
  %np = getelementptr inbounds i8, ptr %buf, i64 %nr
  store i8 0, ptr %np, align 1
  store i64 %nr, ptr %out_len, align 8
  ret ptr %buf
finish_zero:
  %cl2 = call i32 @fclose(ptr %fp)
  store i8 0, ptr %buf, align 1
  store i64 0, ptr %out_len, align 8
  ret ptr %buf
}

define internal i32 @__fef9_file_write_all(ptr %path, ptr %buf, i64 %len) nounwind {
entry:
  %fp = call ptr @fopen(ptr %path, ptr @.str.fef9_wb)
  %isnull = icmp eq ptr %fp, null
  br i1 %isnull, label %fail, label %ok
fail:
  ret i32 -1
ok:
  %nw = call i64 @fwrite(ptr %buf, i64 1, i64 %len, ptr %fp)
  %cl = call i32 @fclose(ptr %fp)
  %match = icmp eq i64 %nw, %len
  %rc = select i1 %match, i32 0, i32 -1
  ret i32 %rc
}
"#;

const I128_DIV_HELPERS_IR: &str = r#"define internal { i128, i128 } @__fef9_udivrem_i128(i128 %n, i128 %d) nounwind {
entry:
  %dz = icmp eq i128 %d, 0
  br i1 %dz, label %divzero, label %loop.init
divzero:
  ret { i128, i128 } zeroinitializer
loop.init:
  %q = alloca i128, align 8
  %r = alloca i128, align 8
  %i = alloca i32, align 4
  store i128 0, ptr %q, align 8
  store i128 0, ptr %r, align 8
  store i32 127, ptr %i, align 4
  br label %loop.cond
loop.cond:
  %iv = load i32, ptr %i, align 4
  %cont = icmp sge i32 %iv, 0
  br i1 %cont, label %loop.body, label %loop.done
loop.body:
  %rv0 = load i128, ptr %r, align 8
  %rv1 = shl i128 %rv0, 1
  %iv128 = zext i32 %iv to i128
  %nsh = lshr i128 %n, %iv128
  %nbit = and i128 %nsh, 1
  %rv2 = or i128 %rv1, %nbit
  %ge = icmp uge i128 %rv2, %d
  br i1 %ge, label %do.sub, label %no.sub
do.sub:
  %rv3 = sub i128 %rv2, %d
  store i128 %rv3, ptr %r, align 8
  %qv0 = load i128, ptr %q, align 8
  %qbit = shl i128 1, %iv128
  %qv1 = or i128 %qv0, %qbit
  store i128 %qv1, ptr %q, align 8
  br label %loop.step
no.sub:
  store i128 %rv2, ptr %r, align 8
  br label %loop.step
loop.step:
  %inext = sub i32 %iv, 1
  store i32 %inext, ptr %i, align 4
  br label %loop.cond
loop.done:
  %qf = load i128, ptr %q, align 8
  %rf = load i128, ptr %r, align 8
  %p0 = insertvalue { i128, i128 } poison, i128 %qf, 0
  %p1 = insertvalue { i128, i128 } %p0, i128 %rf, 1
  ret { i128, i128 } %p1
}

define internal i128 @__fef9_udiv_i128(i128 %n, i128 %d) nounwind {
  %p = call { i128, i128 } @__fef9_udivrem_i128(i128 %n, i128 %d)
  %q = extractvalue { i128, i128 } %p, 0
  ret i128 %q
}

define internal i128 @__fef9_urem_i128(i128 %n, i128 %d) nounwind {
  %p = call { i128, i128 } @__fef9_udivrem_i128(i128 %n, i128 %d)
  %r = extractvalue { i128, i128 } %p, 1
  ret i128 %r
}

define internal i128 @__fef9_sdiv_i128(i128 %n, i128 %d) nounwind {
  %ns = icmp slt i128 %n, 0
  %ds = icmp slt i128 %d, 0
  %nneg = sub i128 0, %n
  %dneg = sub i128 0, %d
  %na = select i1 %ns, i128 %nneg, i128 %n
  %da = select i1 %ds, i128 %dneg, i128 %d
  %q = call i128 @__fef9_udiv_i128(i128 %na, i128 %da)
  %rneg = xor i1 %ns, %ds
  %qneg = sub i128 0, %q
  %res = select i1 %rneg, i128 %qneg, i128 %q
  ret i128 %res
}

define internal i128 @__fef9_srem_i128(i128 %n, i128 %d) nounwind {
  %ns = icmp slt i128 %n, 0
  %ds = icmp slt i128 %d, 0
  %nneg = sub i128 0, %n
  %dneg = sub i128 0, %d
  %na = select i1 %ns, i128 %nneg, i128 %n
  %da = select i1 %ds, i128 %dneg, i128 %d
  %r = call i128 @__fef9_urem_i128(i128 %na, i128 %da)
  %rneg = sub i128 0, %r
  %res = select i1 %ns, i128 %rneg, i128 %r
  ret i128 %res
}
"#;

const FNV1A_HASH_HELPER_IR: &str = r#"define internal i64 @__fef9_fnv1a_bytes(ptr %data, i64 %len) nounwind {
entry:
  %h = alloca i64, align 8
  %i = alloca i64, align 8
  store i64 -3750763034362895579, ptr %h, align 8
  store i64 0, ptr %i, align 8
  br label %cond
cond:
  %iv = load i64, ptr %i, align 8
  %ok = icmp slt i64 %iv, %len
  br i1 %ok, label %body, label %done
body:
  %ep = getelementptr inbounds i8, ptr %data, i64 %iv
  %b = load i8, ptr %ep, align 1
  %b64 = zext i8 %b to i64
  %hv = load i64, ptr %h, align 8
  %x = xor i64 %hv, %b64
  %m = mul i64 %x, 1099511628211
  store i64 %m, ptr %h, align 8
  %nx = add i64 %iv, 1
  store i64 %nx, ptr %i, align 8
  br label %cond
done:
  %res = load i64, ptr %h, align 8
  ret i64 %res
}
"#;

const PRINT_I128_HELPERS_IR: &str = r#"define internal void @__fef9_print_u128(i128 %val) nounwind {
entry:
  %buf = alloca [48 x i8], align 1
  %pos = alloca i64, align 8
  %cur = alloca i128, align 8
  %p47 = getelementptr inbounds [48 x i8], ptr %buf, i64 0, i64 47
  store i8 0, ptr %p47, align 1
  store i64 47, ptr %pos, align 8
  store i128 %val, ptr %cur, align 8
  %is_z = icmp eq i128 %val, 0
  br i1 %is_z, label %zero, label %loop
zero:
  %p46 = getelementptr inbounds [48 x i8], ptr %buf, i64 0, i64 46
  store i8 48, ptr %p46, align 1
  store i64 46, ptr %pos, align 8
  br label %print
loop:
  %cv = load i128, ptr %cur, align 8
  %done = icmp eq i128 %cv, 0
  br i1 %done, label %print, label %step
step:
  %pair = call { i128, i128 } @__fef9_udivrem_i128(i128 %cv, i128 10)
  %q = extractvalue { i128, i128 } %pair, 0
  %r = extractvalue { i128, i128 } %pair, 1
  %r8 = trunc i128 %r to i8
  %ch = add i8 %r8, 48
  %pv = load i64, ptr %pos, align 8
  %np = sub i64 %pv, 1
  %ep = getelementptr inbounds [48 x i8], ptr %buf, i64 0, i64 %np
  store i8 %ch, ptr %ep, align 1
  store i64 %np, ptr %pos, align 8
  store i128 %q, ptr %cur, align 8
  br label %loop
print:
  %fp = load i64, ptr %pos, align 8
  %sp = getelementptr inbounds [48 x i8], ptr %buf, i64 0, i64 %fp
  call i32 @puts(ptr %sp)
  ret void
}

define internal void @__fef9_print_i128(i128 %val) nounwind {
entry:
  %neg = icmp slt i128 %val, 0
  br i1 %neg, label %is_neg, label %is_pos
is_pos:
  call void @__fef9_print_u128(i128 %val)
  ret void
is_neg:
  %buf = alloca [48 x i8], align 1
  %pos = alloca i64, align 8
  %cur = alloca i128, align 8
  %p47 = getelementptr inbounds [48 x i8], ptr %buf, i64 0, i64 47
  store i8 0, ptr %p47, align 1
  store i64 47, ptr %pos, align 8
  %abs = sub i128 0, %val
  store i128 %abs, ptr %cur, align 8
  br label %loop
loop:
  %cv = load i128, ptr %cur, align 8
  %done = icmp eq i128 %cv, 0
  br i1 %done, label %sign, label %step
step:
  %pair = call { i128, i128 } @__fef9_udivrem_i128(i128 %cv, i128 10)
  %q = extractvalue { i128, i128 } %pair, 0
  %r = extractvalue { i128, i128 } %pair, 1
  %r8 = trunc i128 %r to i8
  %ch = add i8 %r8, 48
  %pv = load i64, ptr %pos, align 8
  %np = sub i64 %pv, 1
  %ep = getelementptr inbounds [48 x i8], ptr %buf, i64 0, i64 %np
  store i8 %ch, ptr %ep, align 1
  store i64 %np, ptr %pos, align 8
  store i128 %q, ptr %cur, align 8
  br label %loop
sign:
  %pv2 = load i64, ptr %pos, align 8
  %np2 = sub i64 %pv2, 1
  %ep2 = getelementptr inbounds [48 x i8], ptr %buf, i64 0, i64 %np2
  store i8 45, ptr %ep2, align 1
  call i32 @puts(ptr %ep2)
  ret void
}
"#;

const SIMD_MATMUL_F32_HELPER_IR: &str = r#"define internal void @__fef9_matmul_f32_simd(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) nounwind {
entry:
  %i = alloca i64, align 8
  %k = alloca i64, align 8
  %j = alloca i64, align 8
  %rem = and i64 %n, 7
  %has_rem = icmp ne i64 %rem, 0
  store i64 0, ptr %i, align 8
  br i1 %has_rem, label %si.cond, label %vi.cond
vi.cond:
  %iv = load i64, ptr %i, align 8
  %ic = icmp slt i64 %iv, %n
  br i1 %ic, label %vi.body, label %done
vi.body:
  %in = mul i64 %iv, %n
  store i64 0, ptr %k, align 8
  br label %vk.cond
vk.cond:
  %kv = load i64, ptr %k, align 8
  %kc = icmp slt i64 %kv, %n
  br i1 %kc, label %vk.body, label %vi.step
vk.body:
  %kn = mul i64 %kv, %n
  %ai = add i64 %in, %kv
  %ap = getelementptr inbounds float, ptr %a, i64 %ai
  %as = load float, ptr %ap, align 4
  %at = insertelement <8 x float> poison, float %as, i32 0
  %av = shufflevector <8 x float> %at, <8 x float> poison, <8 x i32> zeroinitializer
  store i64 0, ptr %j, align 8
  br label %vj.cond
vj.cond:
  %jv = load i64, ptr %j, align 8
  %jc = icmp slt i64 %jv, %n
  br i1 %jc, label %vj.body, label %vk.step
vj.body:
  %bi = add i64 %kn, %jv
  %oi = add i64 %in, %jv
  %bp = getelementptr inbounds float, ptr %b, i64 %bi
  %op = getelementptr inbounds float, ptr %out, i64 %oi
  %bv = load <8 x float>, ptr %bp, align 4
  %ov = load <8 x float>, ptr %op, align 4
  %nv = call <8 x float> @llvm.fmuladd.v8f32(<8 x float> %av, <8 x float> %bv, <8 x float> %ov)
  store <8 x float> %nv, ptr %op, align 4
  %jn = add i64 %jv, 8
  store i64 %jn, ptr %j, align 8
  br label %vj.cond
vk.step:
  %knx = add i64 %kv, 1
  store i64 %knx, ptr %k, align 8
  br label %vk.cond
vi.step:
  %inx = add i64 %iv, 1
  store i64 %inx, ptr %i, align 8
  br label %vi.cond
si.cond:
  %siv = load i64, ptr %i, align 8
  %sic = icmp slt i64 %siv, %n
  br i1 %sic, label %si.body, label %done
si.body:
  %sin = mul i64 %siv, %n
  store i64 0, ptr %k, align 8
  br label %sk.cond
sk.cond:
  %skv = load i64, ptr %k, align 8
  %skc = icmp slt i64 %skv, %n
  br i1 %skc, label %sk.body, label %si.step
sk.body:
  %skn = mul i64 %skv, %n
  %sai = add i64 %sin, %skv
  %sap = getelementptr inbounds float, ptr %a, i64 %sai
  %sas = load float, ptr %sap, align 4
  store i64 0, ptr %j, align 8
  br label %sj.cond
sj.cond:
  %sjv = load i64, ptr %j, align 8
  %sjc = icmp slt i64 %sjv, %n
  br i1 %sjc, label %sj.body, label %sk.step
sj.body:
  %sbi = add i64 %skn, %sjv
  %soi = add i64 %sin, %sjv
  %sbp = getelementptr inbounds float, ptr %b, i64 %sbi
  %sop = getelementptr inbounds float, ptr %out, i64 %soi
  %sbv = load float, ptr %sbp, align 4
  %sov = load float, ptr %sop, align 4
  %sp = fmul float %sas, %sbv
  %ss = fadd float %sov, %sp
  store float %ss, ptr %sop, align 4
  %sjn = add i64 %sjv, 1
  store i64 %sjn, ptr %j, align 8
  br label %sj.cond
sk.step:
  %sknx = add i64 %skv, 1
  store i64 %sknx, ptr %k, align 8
  br label %sk.cond
si.step:
  %sinx = add i64 %siv, 1
  store i64 %sinx, ptr %i, align 8
  br label %si.cond
done:
  ret void
}
"#;

pub struct LlvmEmitter {
    target_triple: String,
    mode: CompileMode,
    emit_debug: bool,
    check_ub: bool,
    release: bool,
    fp_contract_fast: bool,
    program_has_main: bool,
    source_file: Option<PathBuf>,
    source_text: Option<String>,
    dbg: Option<DebugInfoBuilder>,
    dbg_scope_stack: Vec<usize>,
    dbg_cur_line: usize,
    dbg_fn_end_line: usize,
    dbg_block_depth: usize,
    dbg_last_loc: Option<usize>,
    only_module: Option<String>,
    header: String,
    strings: Vec<(String, String)>,
    str_pool: HashMap<String, String>,
    str_lens: HashMap<String, usize>,
    body: String,
    fn_allocas: String,
    next_reg: usize,
    next_lbl: usize,
    locals: HashMap<String, LocalVar>,
    arenas: HashMap<String, ArenaInfo>,
    globals: HashMap<String, TypeExpr>,
    consts: HashMap<String, i64>,
    enums: HashMap<String, i64>,
    tagged_enums: HashMap<String, EnumDecl>,
    structs: HashMap<String, StructDecl>,
    packed_layouts: HashMap<String, ComputedLayout>,
    drop_fns: HashMap<String, String>,
    drop_scopes: Vec<Vec<DropEntry>>,
    fn_sigs: HashMap<String, FnInfo>,
    comptime_fns: HashSet<String>,
    comptime_eval: ComptimeEvaluator,
    extern_declared: HashSet<String>,
    loop_stack: Vec<(String, String, usize)>,
    cur_ret_ty: TypeExpr,
    cur_post_conds: Vec<(Option<String>, Expr)>,
    cur_fn_name: String,
    errors: Vec<String>,
    uses_printf: bool,
    uses_puts: bool,
    uses_calloc: bool,
    uses_malloc: bool,
    uses_realloc: bool,
    uses_memcpy: bool,
    uses_memcmp: bool,
    uses_strlen: bool,
    uses_free: bool,
    uses_exit: bool,
    uses_trap: bool,
    uses_fmuladd: bool,
    uses_fmuladd_f32: bool,
    uses_cpu_dispatch: bool,
    uses_rsqrt: bool,
    uses_file_io: bool,
    uses_i128_div: bool,
    uses_print_i128: bool,
    uses_str_hash: bool,
    uses_ub_runtime: bool,
    uses_concurrency: bool,
    uses_os_time: bool,
    uses_os_fs: bool,
    uses_os_io: bool,
    uses_os_env: bool,
    uses_os_proc: bool,
    uses_os_rand: bool,
    uses_os_net: bool,
    uses_os_tls: bool,
    uses_math_intrinsics: HashSet<&'static str>,
    uses_math_f32_intrinsics: HashSet<&'static str>,
    uses_ovf_intrinsics: HashSet<&'static str>,
}

impl LlvmEmitter {
    pub fn new(target_triple: &str, mode: CompileMode) -> Self {
        Self {
            target_triple: target_triple.to_string(),
            mode,
            emit_debug: false,
            check_ub: false,
            release: false,
            fp_contract_fast: false,
            program_has_main: false,
            source_file: None,
            source_text: None,
            dbg: None,
            dbg_scope_stack: Vec::new(),
            dbg_cur_line: 1,
            dbg_fn_end_line: usize::MAX,
            dbg_block_depth: 0,
            dbg_last_loc: None,
            only_module: None,
            header: String::new(),
            strings: Vec::new(),
            str_pool: HashMap::new(),
            str_lens: HashMap::new(),
            body: String::new(),
            fn_allocas: String::new(),
            next_reg: 0,
            next_lbl: 0,
            locals: HashMap::new(),
            arenas: HashMap::new(),
            globals: HashMap::new(),
            consts: HashMap::new(),
            enums: HashMap::new(),
            tagged_enums: HashMap::new(),
            structs: HashMap::new(),
            packed_layouts: HashMap::new(),
            drop_fns: HashMap::new(),
            drop_scopes: Vec::new(),
            fn_sigs: HashMap::new(),
            comptime_fns: HashSet::new(),
            comptime_eval: ComptimeEvaluator::new(10_000),
            extern_declared: HashSet::new(),
            loop_stack: Vec::new(),
            cur_ret_ty: TypeExpr::Void,
            cur_post_conds: Vec::new(),
            cur_fn_name: String::new(),
            errors: Vec::new(),
            uses_printf: false,
            uses_puts: false,
            uses_calloc: false,
            uses_malloc: false,
            uses_realloc: false,
            uses_memcpy: false,
            uses_memcmp: false,
            uses_strlen: false,
            uses_free: false,
            uses_exit: false,
            uses_trap: false,
            uses_fmuladd: false,
            uses_fmuladd_f32: false,
            uses_cpu_dispatch: false,
            uses_rsqrt: false,
            uses_file_io: false,
            uses_i128_div: false,
            uses_print_i128: false,
            uses_str_hash: false,
            uses_ub_runtime: false,
            uses_concurrency: false,
            uses_os_time: false,
            uses_os_fs: false,
            uses_os_io: false,
            uses_os_env: false,
            uses_os_proc: false,
            uses_os_rand: false,
            uses_os_net: false,
            uses_os_tls: false,
            uses_math_intrinsics: HashSet::new(),
            uses_math_f32_intrinsics: HashSet::new(),
            uses_ovf_intrinsics: HashSet::new(),
        }
    }

    pub fn with_module_unit(mut self, mod_name: &str) -> Self {
        self.only_module = Some(mod_name.to_string());
        self
    }

    fn record_ice(&mut self, msg: String) {
        self.errors.push(msg);
    }

    fn emit_alloca(&mut self, reg: &str, llvm_ty: &str, align: usize) {
        writeln!(self.fn_allocas, "  {} = alloca {}, align {}", reg, llvm_ty, align).unwrap();
    }

    pub fn with_debug(mut self, enabled: bool) -> Self {
        self.emit_debug = enabled;
        self
    }

    pub fn with_source_file(mut self, path: &Path) -> Self {
        self.source_file = Some(path.to_path_buf());
        self.source_text = std::fs::read_to_string(path).ok();
        self
    }

    fn attach_dbg_to_new_lines(&mut self, start_byte: usize, loc_id: usize) {
        if start_byte >= self.body.len() {
            return;
        }
        let tail = self.body[start_byte..].to_string();
        let trailing_nl = tail.ends_with('\n');
        let mut rebuilt = String::with_capacity(tail.len() + 64);
        let lines: Vec<&str> = tail.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            let is_instr = line.starts_with("  ")
                && !trimmed.is_empty()
                && !trimmed.starts_with("#dbg_")
                && !trimmed.starts_with(';')
                && !trimmed.ends_with(':')
                && !trimmed.contains(", !dbg !")
                && !trimmed.contains("!dbg !")
                && trimmed != "{"
                && trimmed != "}";
            if is_instr {
                rebuilt.push_str(line);
                let _ = write!(rebuilt, ", !dbg !{}", loc_id);
            } else {
                rebuilt.push_str(line);
            }
            if idx + 1 < lines.len() || trailing_nl {
                rebuilt.push('\n');
            }
        }
        self.body.truncate(start_byte);
        self.body.push_str(&rebuilt);
    }

    fn find_fn_source_span(&self, full_name: &str) -> (usize, usize) {
        let short = full_name.split("__").last().unwrap_or(full_name);
        let Some(ref text) = self.source_text else {
            return (1, usize::MAX);
        };
        let lines: Vec<&str> = text.lines().collect();
        let pat = format!("fn {}", short);
        for (idx, line) in lines.iter().enumerate() {
            if let Some(pos) = line.find(&pat) {
                let after = pos + pat.len();
                let valid_before = pos == 0
                    || !line[..pos]
                        .chars()
                        .last()
                        .map(|c| c.is_ascii_alphanumeric() || c == '_')
                        .unwrap_or(false);
                let valid_after = line[after..]
                    .chars()
                    .next()
                    .map(|c| !c.is_ascii_alphanumeric() && c != '_')
                    .unwrap_or(true);
                if valid_before && valid_after {
                    let mut depth = 0i32;
                    let mut opened = false;
                    let mut end = lines.len();
                    for (j, ln) in lines.iter().enumerate().skip(idx) {
                        for ch in ln.chars() {
                            if ch == '{' {
                                depth += 1;
                                opened = true;
                            } else if ch == '}' {
                                depth -= 1;
                                if opened && depth <= 0 {
                                    end = j + 1;
                                    break;
                                }
                            }
                        }
                        if opened && depth <= 0 {
                            break;
                        }
                    }
                    return (idx + 1, end);
                }
            }
        }
        (1, lines.len().max(1))
    }

    fn advance_dbg_line(&mut self, stmt: &Stmt) -> usize {
        let cur = self.dbg_cur_line.max(1);
        let Some(ref text) = self.source_text else {
            self.dbg_cur_line = cur + 1;
            return cur;
        };
        let lines: Vec<&str> = text.lines().collect();
        let needle = match stmt {
            Stmt::Let { name, .. } => format!("let {}", name),
            Stmt::If { .. } => "if ".to_string(),
            Stmt::While { .. } => "while ".to_string(),
            Stmt::For { var, .. } => format!("for {}", var),
            Stmt::Loop { .. } => "loop".to_string(),
            Stmt::Match { .. } => "match ".to_string(),
            Stmt::Return(_) => "return".to_string(),
            Stmt::Break => "break".to_string(),
            Stmt::Continue => "continue".to_string(),
            Stmt::Arena { name, .. } => format!("arena {}", name),
            Stmt::Unsafe(_) => "unsafe".to_string(),
            Stmt::Assign { target, .. } => {
                if let Expr::Ident(n) = target {
                    n.clone()
                } else {
                    "=".to_string()
                }
            }
            Stmt::Expr(Expr::Call { callee, .. }) => format!("{}(", callee),
            Stmt::Expr(Expr::MethodCall { method, .. }) => format!(".{}(", method),
            Stmt::Expr(_) => String::new(),
        };
        let alt_let_mut = match stmt {
            Stmt::Let { name, is_mut: true, .. } => Some(format!("let mut {}", name)),
            _ => None,
        };
        let end = self.dbg_fn_end_line.min(lines.len());
        let search_start = cur.saturating_sub(1);
        if !needle.is_empty() && search_start < end {
            for idx in search_start..end {
                let ln = lines[idx].trim();
                let hit = ln.contains(&needle)
                    || alt_let_mut.as_ref().map(|a| ln.contains(a)).unwrap_or(false);
                if hit {
                    self.dbg_cur_line = idx + 1;
                    return idx + 1;
                }
            }
        }
        self.dbg_cur_line = cur.min(end.max(1));
        self.dbg_cur_line
    }

    pub fn with_ub_checks(mut self, enabled: bool) -> Self {
        self.check_ub = enabled;
        self
    }

    pub fn with_release(mut self, enabled: bool) -> Self {
        self.release = enabled;
        self
    }

    pub fn with_fp_contract_fast(mut self, enabled: bool) -> Self {
        self.fp_contract_fast = enabled;
        self
    }

    fn emit_ub_trap(&mut self, cond_i1: &str, code: &str, msg: &str) {
        let ok_lbl = self.fresh_label("ub.ok");
        let fail_lbl = self.fresh_label("ub.fail");
        writeln!(self.body, "  br i1 {}, label %{}, label %{}\n{}:", cond_i1, fail_lbl, ok_lbl, fail_lbl).unwrap();
        if self.mode == CompileMode::Managed {
            self.uses_puts = true;
            self.uses_exit = true;
            let full = format!("[UB {}] {} in `{}`", code, msg, self.cur_fn_name);
            let (sg, _) = self.intern_string(&full);
            writeln!(self.body, "  call i32 @puts(ptr {})\n  call void @exit(i32 102)\n  unreachable", sg).unwrap();
        } else {
            self.uses_trap = true;
            writeln!(self.body, "  call void @llvm.trap()\n  unreachable").unwrap();
        }
        writeln!(self.body, "{}:", ok_lbl).unwrap();
    }

    fn try_fold_comptime_call(&mut self, callee: &str, args: &[(Option<String>, Expr)]) -> Option<i64> {
        if !self.comptime_fns.contains(callee) {
            return None;
        }
        let mut cargs = Vec::with_capacity(args.len());
        for (_, a) in args {
            let v = match a {
                Expr::Int(n) => Some(*n),
                Expr::Ident(id) => self.consts.get(id).copied(),
                _ => None,
            }?;
            cargs.push(ConstValue::Int(v));
        }
        match self.comptime_eval.eval_entry(callee, cargs) {
            Ok(ConstValue::Int(res)) => Some(res),
            _ => None,
        }
    }

    fn fresh_reg(&mut self, prefix: &str) -> String {
        let r = format!("%{}.{}", prefix, self.next_reg);
        self.next_reg += 1;
        r
    }

    fn fresh_label(&mut self, prefix: &str) -> String {
        let l = format!("{}.{}", prefix, self.next_lbl);
        self.next_lbl += 1;
        l
    }

    fn intern_string(&mut self, s: &str) -> (String, usize) {
        if let Some(name) = self.str_pool.get(s) {
            return (name.clone(), s.len() + 1);
        }
        let name = format!("@.str.{}", self.strings.len());
        self.str_pool.insert(s.to_string(), name.clone());
        self.str_lens.insert(name.clone(), s.len());
        self.strings.push((name.clone(), s.to_string()));
        (name, s.len() + 1)
    }

    fn eval_const_int(&self, expr: &Expr) -> i64 {
        match expr {
            Expr::Int(v) => *v,
            Expr::Char(b) => *b as i64,
            Expr::Bool(b) => if *b { 1 } else { 0 },
            Expr::Ident(n) => self.consts.get(n).copied().unwrap_or(0),
            Expr::Path { base, member } => {
                self.enums.get(&format!("{}::{}", base, member)).copied().unwrap_or(0)
            }
            Expr::Unary { op: "-", operand } => self.eval_const_int(operand).wrapping_neg(),
            Expr::Unary { op: "~", operand } => !self.eval_const_int(operand),
            Expr::Unary { op: "!", operand } => if self.eval_const_int(operand) == 0 { 1 } else { 0 },
            Expr::Cast { expr, .. } => self.eval_const_int(expr),
            Expr::Binary { op, lhs, rhs } => {
                let l = self.eval_const_int(lhs);
                let r = self.eval_const_int(rhs);
                match *op {
                    "+" => l.wrapping_add(r),
                    "-" => l.wrapping_sub(r),
                    "*" | "@" => l.wrapping_mul(r),
                    "/" => if r != 0 { l.wrapping_div(r) } else { 0 },
                    "%" => if r != 0 { l.wrapping_rem(r) } else { 0 },
                    "&" => l & r,
                    "|" => l | r,
                    "^" => l ^ r,
                    "<<" => l.wrapping_shl(r as u32),
                    ">>" => ((l as u64).wrapping_shr(r as u32)) as i64,
                    _ => 0,
                }
            }
            _ => 0,
        }
    }

    pub fn emit_program(self, program: &Program) -> String {
        match self.emit_program_checked(program) {
            Ok(ir) => ir,
            Err(errs) => {
                let mut out = String::from("; fef9c codegen errors:\n");
                for e in errs {
                    writeln!(out, ";   ICE: {}", e).unwrap();
                }
                out
            }
        }
    }

    pub fn emit_program_checked(mut self, program: &Program) -> Result<String, Vec<String>> {
        let concrete_owned;
        let program = if needs_monomorph(program) {
            match monomorphize_program(program) {
                Ok(p) => {
                    concrete_owned = p;
                    &concrete_owned
                }
                Err(merrs) => {
                    return Err(merrs.into_iter().map(|e| format!("{}: {}", e.code, e.message)).collect());
                }
            }
        } else {
            program
        };
        writeln!(self.header, "; Generated by fef9c {} (LLVM 20 Backend)", env!("CARGO_PKG_VERSION")).unwrap();
        writeln!(self.header, "; Mode: {:?}", self.mode).unwrap();
        writeln!(self.header, "target triple = \"{}\"\n", self.target_triple).unwrap();

        let all_fns = program.all_functions();
        let has_kernel_main = all_fns.iter().any(|f| f.name == "kernel_main");
        if self.mode == CompileMode::Bare && self.target_triple.starts_with("aarch64") && has_kernel_main {
            writeln!(self.header, "{}", AARCH64_RPI4_BOOT_ASM).unwrap();
        }

        for e in &program.enums {
            if e.is_tagged_union() {
                self.tagged_enums.insert(e.name.clone(), e.clone());
            } else {
                let mut next_val = 0i64;
                for v in &e.variants {
                    let val = v.value.unwrap_or(next_val);
                    self.enums.insert(format!("{}::{}", e.name, v.name), val);
                    next_val = val + 1;
                }
                // Define unit-only enums as scalar i64 so by-value params/loads stay valid LLVM IR.
                writeln!(self.header, "%struct.{} = type i64", e.name).unwrap();
            }
        }

        for c in &program.consts {
            let v = self.eval_const_int(&c.value);
            self.consts.insert(c.name.clone(), v);
        }

        for s in &program.structs {
            self.structs.insert(s.name.clone(), s.clone());
        }
        // Emit tagged-union enum LLVM struct definitions: %struct.<E> = type { i64, [N x i8] }
        let mut tagged_names: Vec<String> = self.tagged_enums.keys().cloned().collect();
        tagged_names.sort();
        for ename in &tagged_names {
            let edecl = self.tagged_enums.get(ename).unwrap();
            let pay_bytes = enum_max_payload_bytes(edecl, &self.structs, &self.tagged_enums);
            if pay_bytes > 0 {
                writeln!(self.header, "%struct.{} = type {{ i64, [{} x i8] }}", ename, pay_bytes).unwrap();
            } else {
                writeln!(self.header, "%struct.{} = type {{ i64 }}", ename).unwrap();
            }
        }
        if !tagged_names.is_empty() {
            writeln!(self.header).unwrap();
        }
        for s in &program.structs {
            if is_bitpacked_struct(s) {
                let raw_fields: Vec<StructField> = s
                    .fields
                    .iter()
                    .filter_map(|f| {
                        let ft = type_expr_to_layout_field(&f.ty)?;
                        Some(StructField { name: f.name.clone(), ty: ft })
                    })
                    .collect();
                let layout = compute_struct_layout(&s.name, StructRepr::Packed, &raw_fields);
                let byte_len = layout.total_bytes.max(1);
                writeln!(
                    self.header,
                    "; @packed bitfield struct `{}`: {} bits ({} bytes)",
                    s.name, layout.total_bits, byte_len
                )
                .unwrap();
                writeln!(self.header, "%struct.{} = type [{} x i8]", s.name, byte_len).unwrap();
                self.packed_layouts.insert(s.name.clone(), layout);
            } else {
                let fields_ir = s.fields.iter().map(|f| f.ty.to_llvm()).collect::<Vec<_>>().join(", ");
                if s.is_packed {
                    writeln!(self.header, "%struct.{} = type <{{ {} }}>", s.name, fields_ir).unwrap();
                } else {
                    writeln!(self.header, "%struct.{} = type {{ {} }}", s.name, fields_ir).unwrap();
                }
            }
        }
        if !program.structs.is_empty() {
            writeln!(self.header).unwrap();
        }

        for st in &program.statics {
            self.globals.insert(st.name.clone(), st.ty.clone());
            let llvm_ty = st.ty.to_llvm();
            let kw = if st.is_mut { "global" } else { "constant" };
            let init = match &st.value {
                Some(e) if st.ty.is_int() || st.ty == TypeExpr::Bool => {
                    format!("{}", self.eval_const_int(e))
                }
                _ => "zeroinitializer".to_string(),
            };
            writeln!(self.header, "@{} = internal {} {} {}, align 8", st.name, kw, llvm_ty, init).unwrap();
        }
        if !program.statics.is_empty() {
            writeln!(self.header).unwrap();
        }

        for ef in &program.extern_fns {
            self.extern_declared.insert(ef.name.clone());
            self.fn_sigs.insert(
                ef.name.clone(),
                FnInfo {
                    params: ef.params.clone(),
                    ret_type: ef.ret_type.clone(),
                    is_variadic: ef.is_variadic,
                },
            );
            let mut ps: Vec<String> = ef.params.iter().map(|(_, t)| t.to_llvm()).collect();
            if ef.is_variadic {
                ps.push("...".into());
            }
            writeln!(self.header, "declare {} @{}({})", ef.ret_type.to_llvm(), ef.name, ps.join(", ")).unwrap();
        }

        for f in &all_fns {
            if let Some(sname) = f.name.strip_suffix("__drop") {
                self.drop_fns.insert(sname.to_string(), f.name.clone());
            }
            self.fn_sigs.insert(
                f.name.clone(),
                FnInfo {
                    params: f.params.clone(),
                    ret_type: f.ret_type.clone(),
                    is_variadic: false,
                },
            );
            // Register eligible pure integer functions for comptime constant folding!
            if f.is_pure
                && f.pre_conds.is_empty()
                && f.post_conds.is_empty()
                && f.ret_type.is_int()
                && f.params.iter().all(|(_, t)| t.is_int())
            {
                if let Some(cf) = convert_to_comptime_fn(f) {
                    self.comptime_eval.register_fn(cf);
                    self.comptime_fns.insert(f.name.clone());
                }
            }
        }

        if self.emit_debug {
            if self.source_file.is_none() {
                if let Some(sf) = program.source_files.first() {
                    let p = PathBuf::from(sf);
                    self.source_text = std::fs::read_to_string(&p).ok();
                    self.source_file = Some(p);
                }
            }
            let fmt = if self.mode == CompileMode::Managed && self.target_triple.contains("windows") {
                DebugFormat::CodeView
            } else {
                DebugFormat::Dwarf
            };
            let (fname, dir) = match self.source_file.as_ref() {
                Some(p) => {
                    let f = p.file_name().and_then(|s| s.to_str()).unwrap_or("module.fef9").to_string();
                    let d = p.parent().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).unwrap_or(".").to_string();
                    (f, d)
                }
                None => ("module.fef9".to_string(), ".".to_string()),
            };
            self.dbg = Some(DebugInfoBuilder::new(&fname, &dir, fmt));
        }

        let only_mod_owned = self.only_module.clone();
        let reachable_opt: Option<HashSet<String>> = if only_mod_owned.is_none() {
            Some(compute_reachable_fns(program, &all_fns))
        } else {
            None
        };
        let emitted_est = reachable_opt
            .as_ref()
            .map(|s| s.len())
            .unwrap_or(all_fns.len())
            .min(30_000);
        self.body.reserve(emitted_est.saturating_mul(128));
        self.program_has_main = self.mode == CompileMode::Managed && all_fns.iter().any(|f| f.name == "main");
        for f in &all_fns {
            if let Some(ref target_mod) = only_mod_owned {
                let owner = program.fn_module.get(&f.name).map(String::as_str).unwrap_or("root");
                if owner != target_mod {
                    let is_c_main = self.mode == CompileMode::Managed && f.name == "main";
                    let ret_t = if is_c_main { TypeExpr::I32 } else { f.ret_type.clone() };
                    let ps: Vec<String> = f.params.iter().map(|(_, t)| t.to_llvm()).collect();
                    writeln!(self.header, "declare {} @{}({})", ret_t.to_llvm(), f.name, ps.join(", ")).unwrap();
                    continue;
                }
            } else if let Some(ref reachable) = reachable_opt {
                if !reachable.contains(&f.name) {
                    continue;
                }
            }
            self.emit_fn(f);
        }

        let mut out = self.header;
        if self.mode == CompileMode::Managed {
            let mut emitted_decls: HashSet<String> = self.extern_declared.clone();
            let mut decl_once = |buf: &mut String, name: &str, line: &str| {
                if emitted_decls.insert(name.to_string()) {
                    writeln!(buf, "{}", line).unwrap();
                }
            };
            let ub_rt = self.check_ub && self.mode == CompileMode::Managed && self.uses_ub_runtime;
            let conc_rt = self.mode == CompileMode::Managed && self.uses_concurrency;
            let plat = TargetPlatform::from_triple(&self.target_triple);
            let is_win = plat == TargetPlatform::Windows;
            let is_mac = plat == TargetPlatform::MacOs;

            if self.uses_printf {
                decl_once(&mut out, "printf", "declare i32 @printf(ptr, ...)");
            }
            if self.uses_puts || ub_rt {
                decl_once(&mut out, "puts", "declare i32 @puts(ptr)");
            }
            if self.uses_calloc || ub_rt || conc_rt || self.uses_os_fs || self.uses_os_env || self.uses_os_proc || self.uses_os_net || self.uses_os_tls {
                decl_once(&mut out, "calloc", "declare ptr @calloc(i64, i64)");
            }
            if self.uses_malloc || self.uses_file_io || ub_rt || self.uses_os_fs {
                decl_once(&mut out, "malloc", "declare ptr @malloc(i64)");
            }
            if self.uses_realloc || self.uses_os_fs || self.uses_os_proc || self.uses_os_env || self.uses_os_tls {
                decl_once(&mut out, "realloc", "declare ptr @realloc(ptr, i64)");
            }
            if self.uses_memcpy || ub_rt || self.uses_os_fs || self.uses_os_proc || self.uses_os_env || self.uses_os_net {
                decl_once(&mut out, "llvm.memcpy.p0.p0.i64", "declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)");
            }
            if ub_rt || self.uses_os_net {
                decl_once(&mut out, "llvm.memset.p0.i64", "declare void @llvm.memset.p0.i64(ptr, i8, i64, i1)");
            }
            if self.uses_memcmp {
                decl_once(&mut out, "memcmp", "declare i32 @memcmp(ptr, ptr, i64)");
            }
            if self.uses_strlen || self.uses_os_fs || self.uses_os_env || self.uses_os_net || self.uses_os_tls {
                decl_once(&mut out, "strlen", "declare i64 @strlen(ptr)");
            }
            if self.uses_free || conc_rt || self.uses_os_fs || self.uses_os_env || self.uses_os_proc || self.uses_os_net || self.uses_os_tls {
                decl_once(&mut out, "free", "declare void @free(ptr)");
            }
            if self.uses_str_hash {
                writeln!(out, "\n{}", FNV1A_HASH_HELPER_IR).unwrap();
            }
            if self.uses_exit || ub_rt || self.uses_os_proc {
                decl_once(&mut out, "exit", "declare void @exit(i32) noreturn");
            }
            if ub_rt {
                writeln!(out, "\n{}", render_ub_runtime_ir()).unwrap();
            }
            if conc_rt {
                if is_win {
                    decl_once(&mut out, "CreateThread", "declare dllimport ptr @CreateThread(ptr, i64, ptr, ptr, i32, ptr)");
                    decl_once(&mut out, "WaitForSingleObject", "declare dllimport i32 @WaitForSingleObject(ptr, i32)");
                    decl_once(&mut out, "CloseHandle", "declare dllimport i32 @CloseHandle(ptr)");
                    decl_once(&mut out, "Sleep", "declare dllimport void @Sleep(i32)");
                    decl_once(&mut out, "SwitchToThread", "declare dllimport i32 @SwitchToThread()");
                    decl_once(&mut out, "InitializeSRWLock", "declare dllimport void @InitializeSRWLock(ptr)");
                    decl_once(&mut out, "AcquireSRWLockExclusive", "declare dllimport void @AcquireSRWLockExclusive(ptr)");
                    decl_once(&mut out, "ReleaseSRWLockExclusive", "declare dllimport void @ReleaseSRWLockExclusive(ptr)");
                    decl_once(&mut out, "AcquireSRWLockShared", "declare dllimport void @AcquireSRWLockShared(ptr)");
                    decl_once(&mut out, "ReleaseSRWLockShared", "declare dllimport void @ReleaseSRWLockShared(ptr)");
                } else {
                    decl_once(&mut out, "pthread_create", "declare i32 @pthread_create(ptr, ptr, ptr, ptr)");
                    decl_once(&mut out, "pthread_join", "declare i32 @pthread_join(ptr, ptr)");
                    decl_once(&mut out, "pthread_mutex_init", "declare i32 @pthread_mutex_init(ptr, ptr)");
                    decl_once(&mut out, "pthread_mutex_lock", "declare i32 @pthread_mutex_lock(ptr)");
                    decl_once(&mut out, "pthread_mutex_unlock", "declare i32 @pthread_mutex_unlock(ptr)");
                    decl_once(&mut out, "pthread_mutex_destroy", "declare i32 @pthread_mutex_destroy(ptr)");
                    decl_once(&mut out, "pthread_rwlock_init", "declare i32 @pthread_rwlock_init(ptr, ptr)");
                    decl_once(&mut out, "pthread_rwlock_rdlock", "declare i32 @pthread_rwlock_rdlock(ptr)");
                    decl_once(&mut out, "pthread_rwlock_wrlock", "declare i32 @pthread_rwlock_wrlock(ptr)");
                    decl_once(&mut out, "pthread_rwlock_unlock", "declare i32 @pthread_rwlock_unlock(ptr)");
                    decl_once(&mut out, "pthread_rwlock_destroy", "declare i32 @pthread_rwlock_destroy(ptr)");
                    decl_once(&mut out, "sched_yield", "declare i32 @sched_yield()");
                    decl_once(&mut out, "usleep", "declare i32 @usleep(i32)");
                }
                writeln!(out, "\n{}", render_concurrency_runtime_ir(plat)).unwrap();
            }
            if self.uses_file_io || self.uses_os_fs || self.uses_os_proc || (self.uses_os_env && plat == TargetPlatform::Linux) {
                decl_once(&mut out, "fopen", "declare ptr @fopen(ptr, ptr)");
                decl_once(&mut out, "fread", "declare i64 @fread(ptr, i64, i64, ptr)");
                decl_once(&mut out, "fwrite", "declare i64 @fwrite(ptr, i64, i64, ptr)");
                decl_once(&mut out, "fclose", "declare i32 @fclose(ptr)");
            }
            if self.uses_file_io {
                decl_once(&mut out, "fseek", "declare i32 @fseek(ptr, i64, i32)");
                decl_once(&mut out, "ftell", "declare i64 @ftell(ptr)");
                writeln!(out, "@.str.fef9_rb = private unnamed_addr constant [3 x i8] c\"rb\\00\", align 1").unwrap();
                writeln!(out, "@.str.fef9_wb = private unnamed_addr constant [3 x i8] c\"wb\\00\", align 1").unwrap();
                writeln!(out, "\n{}", FILE_IO_HELPERS_IR).unwrap();
            }
            if self.uses_os_time {
                if is_win {
                    decl_once(&mut out, "QueryPerformanceCounter", "declare dllimport i32 @QueryPerformanceCounter(ptr)");
                    decl_once(&mut out, "QueryPerformanceFrequency", "declare dllimport i32 @QueryPerformanceFrequency(ptr)");
                    decl_once(&mut out, "Sleep", "declare dllimport void @Sleep(i32)");
                    decl_once(&mut out, "_time64", "declare i64 @_time64(ptr)");
                } else {
                    decl_once(&mut out, "clock_gettime", "declare i32 @clock_gettime(i32, ptr)");
                    decl_once(&mut out, "time", "declare i64 @time(ptr)");
                    decl_once(&mut out, "usleep", "declare i32 @usleep(i32)");
                }
                writeln!(out, "\n{}", render_os_time_ir(plat)).unwrap();
            }
            if self.uses_os_fs {
                decl_once(&mut out, "fflush", "declare i32 @fflush(ptr)");
                decl_once(&mut out, "remove", "declare i32 @remove(ptr)");
                if is_win {
                    decl_once(&mut out, "_fseeki64", "declare i32 @_fseeki64(ptr, i64, i32)");
                    decl_once(&mut out, "_ftelli64", "declare i64 @_ftelli64(ptr)");
                    decl_once(&mut out, "GetFileAttributesA", "declare dllimport i32 @GetFileAttributesA(ptr)");
                    decl_once(&mut out, "CreateDirectoryA", "declare dllimport i32 @CreateDirectoryA(ptr, ptr)");
                    decl_once(&mut out, "FindFirstFileA", "declare dllimport ptr @FindFirstFileA(ptr, ptr)");
                    decl_once(&mut out, "FindNextFileA", "declare dllimport i32 @FindNextFileA(ptr, ptr)");
                    decl_once(&mut out, "FindClose", "declare dllimport i32 @FindClose(ptr)");
                } else {
                    decl_once(&mut out, "fseeko", "declare i32 @fseeko(ptr, i64, i32)");
                    decl_once(&mut out, "ftello", "declare i64 @ftello(ptr)");
                    decl_once(&mut out, "access", "declare i32 @access(ptr, i32)");
                    decl_once(&mut out, "mkdir", "declare i32 @mkdir(ptr, i32)");
                    decl_once(&mut out, "opendir", "declare ptr @opendir(ptr)");
                    decl_once(&mut out, "readdir", "declare ptr @readdir(ptr)");
                    decl_once(&mut out, "closedir", "declare i32 @closedir(ptr)");
                }
                writeln!(out, "\n{}", render_os_fs_ir(plat)).unwrap();
            }
            if self.uses_os_io {
                if is_win {
                    decl_once(&mut out, "GetStdHandle", "declare dllimport ptr @GetStdHandle(i32)");
                    decl_once(&mut out, "WriteFile", "declare dllimport i32 @WriteFile(ptr, ptr, i32, ptr, ptr)");
                    decl_once(&mut out, "ReadFile", "declare dllimport i32 @ReadFile(ptr, ptr, i32, ptr, ptr)");
                } else {
                    decl_once(&mut out, "write", "declare i64 @write(i32, ptr, i64)");
                    decl_once(&mut out, "read", "declare i64 @read(i32, ptr, i64)");
                }
                writeln!(out, "\n{}", render_os_io_ir(plat)).unwrap();
            }
            if self.uses_os_env {
                if is_win {
                    decl_once(&mut out, "GetEnvironmentVariableA", "declare dllimport i32 @GetEnvironmentVariableA(ptr, ptr, i32)");
                    decl_once(&mut out, "SetEnvironmentVariableA", "declare dllimport i32 @SetEnvironmentVariableA(ptr, ptr)");
                    decl_once(&mut out, "GetCurrentDirectoryA", "declare dllimport i32 @GetCurrentDirectoryA(i32, ptr)");
                    decl_once(&mut out, "GetTempPathA", "declare dllimport i32 @GetTempPathA(i32, ptr)");
                    decl_once(&mut out, "GetCommandLineA", "declare dllimport ptr @GetCommandLineA()");
                } else {
                    decl_once(&mut out, "getenv", "declare ptr @getenv(ptr)");
                    decl_once(&mut out, "setenv", "declare i32 @setenv(ptr, ptr, i32)");
                    decl_once(&mut out, "getcwd", "declare ptr @getcwd(ptr, i64)");
                }
                writeln!(out, "\n{}", render_os_env_ir(plat)).unwrap();
            }
            if self.uses_os_proc {
                if is_win {
                    decl_once(&mut out, "_popen", "declare ptr @_popen(ptr, ptr)");
                    decl_once(&mut out, "_pclose", "declare i32 @_pclose(ptr)");
                } else {
                    decl_once(&mut out, "popen", "declare ptr @popen(ptr, ptr)");
                    decl_once(&mut out, "pclose", "declare i32 @pclose(ptr)");
                }
                writeln!(out, "\n{}", render_os_proc_ir(plat)).unwrap();
            }
            if self.uses_os_rand {
                if is_win {
                    decl_once(&mut out, "BCryptGenRandom", "declare dllimport i32 @BCryptGenRandom(ptr, ptr, i32, i32)");
                } else if is_mac {
                    decl_once(&mut out, "arc4random_buf", "declare void @arc4random_buf(ptr, i64)");
                } else {
                    decl_once(&mut out, "getrandom", "declare i64 @getrandom(ptr, i64, i32)");
                }
                writeln!(out, "\n{}", render_os_rand_ir(plat)).unwrap();
            }
            if self.uses_os_net {
                if is_win {
                    decl_once(&mut out, "WSAStartup", "declare dllimport i32 @WSAStartup(i16, ptr)");
                    decl_once(&mut out, "socket", "declare dllimport i64 @socket(i32, i32, i32)");
                    decl_once(&mut out, "setsockopt", "declare dllimport i32 @setsockopt(i64, i32, i32, ptr, i32)");
                    decl_once(&mut out, "bind", "declare dllimport i32 @bind(i64, ptr, i32)");
                    decl_once(&mut out, "listen", "declare dllimport i32 @listen(i64, i32)");
                    decl_once(&mut out, "getsockname", "declare dllimport i32 @getsockname(i64, ptr, ptr)");
                    decl_once(&mut out, "accept", "declare dllimport i64 @accept(i64, ptr, ptr)");
                    decl_once(&mut out, "connect", "declare dllimport i32 @connect(i64, ptr, i32)");
                    decl_once(&mut out, "recv", "declare dllimport i32 @recv(i64, ptr, i32, i32)");
                    decl_once(&mut out, "send", "declare dllimport i32 @send(i64, ptr, i32, i32)");
                    decl_once(&mut out, "sendto", "declare dllimport i32 @sendto(i64, ptr, i32, i32, ptr, i32)");
                    decl_once(&mut out, "recvfrom", "declare dllimport i32 @recvfrom(i64, ptr, i32, i32, ptr, ptr)");
                    decl_once(&mut out, "closesocket", "declare dllimport i32 @closesocket(i64)");
                    decl_once(&mut out, "htons", "declare dllimport i16 @htons(i16)");
                    decl_once(&mut out, "ntohs", "declare dllimport i16 @ntohs(i16)");
                    decl_once(&mut out, "inet_addr", "declare dllimport i32 @inet_addr(ptr)");
                    decl_once(&mut out, "inet_ntoa", "declare dllimport ptr @inet_ntoa(i32)");
                    decl_once(&mut out, "getaddrinfo", "declare dllimport i32 @getaddrinfo(ptr, ptr, ptr, ptr)");
                    decl_once(&mut out, "freeaddrinfo", "declare dllimport void @freeaddrinfo(ptr)");
                } else {
                    decl_once(&mut out, "socket", "declare i32 @socket(i32, i32, i32)");
                    decl_once(&mut out, "setsockopt", "declare i32 @setsockopt(i32, i32, i32, ptr, i32)");
                    decl_once(&mut out, "bind", "declare i32 @bind(i32, ptr, i32)");
                    decl_once(&mut out, "listen", "declare i32 @listen(i32, i32)");
                    decl_once(&mut out, "getsockname", "declare i32 @getsockname(i32, ptr, ptr)");
                    decl_once(&mut out, "accept", "declare i32 @accept(i32, ptr, ptr)");
                    decl_once(&mut out, "connect", "declare i32 @connect(i32, ptr, i32)");
                    decl_once(&mut out, "recv", "declare i64 @recv(i32, ptr, i64, i32)");
                    decl_once(&mut out, "send", "declare i64 @send(i32, ptr, i64, i32)");
                    decl_once(&mut out, "sendto", "declare i64 @sendto(i32, ptr, i64, i32, ptr, i32)");
                    decl_once(&mut out, "recvfrom", "declare i64 @recvfrom(i32, ptr, i64, i32, ptr, ptr)");
                    decl_once(&mut out, "close", "declare i32 @close(i32)");
                    decl_once(&mut out, "inet_addr", "declare i32 @inet_addr(ptr)");
                    decl_once(&mut out, "inet_ntoa", "declare ptr @inet_ntoa(i32)");
                    decl_once(&mut out, "getaddrinfo", "declare i32 @getaddrinfo(ptr, ptr, ptr, ptr)");
                    decl_once(&mut out, "freeaddrinfo", "declare void @freeaddrinfo(ptr)");
                    decl_once(&mut out, "llvm.bswap.i16", "declare i16 @llvm.bswap.i16(i16)");
                }
                writeln!(out, "\n{}", render_os_net_ir(plat)).unwrap();
            }
            if self.uses_os_tls {
                if is_win {
                    decl_once(&mut out, "WinHttpOpen", "declare dllimport ptr @WinHttpOpen(ptr, i32, ptr, ptr, i32)");
                    decl_once(&mut out, "WinHttpConnect", "declare dllimport ptr @WinHttpConnect(ptr, ptr, i16, i32)");
                    decl_once(&mut out, "WinHttpOpenRequest", "declare dllimport ptr @WinHttpOpenRequest(ptr, ptr, ptr, ptr, ptr, ptr, i32)");
                    decl_once(&mut out, "WinHttpSendRequest", "declare dllimport i32 @WinHttpSendRequest(ptr, ptr, i32, ptr, i32, i32, i64)");
                    decl_once(&mut out, "WinHttpReceiveResponse", "declare dllimport i32 @WinHttpReceiveResponse(ptr, ptr)");
                    decl_once(&mut out, "WinHttpQueryHeaders", "declare dllimport i32 @WinHttpQueryHeaders(ptr, i32, ptr, ptr, ptr, ptr)");
                    decl_once(&mut out, "WinHttpReadData", "declare dllimport i32 @WinHttpReadData(ptr, ptr, i32, ptr)");
                    decl_once(&mut out, "WinHttpCloseHandle", "declare dllimport i32 @WinHttpCloseHandle(ptr)");
                }
                writeln!(out, "\n{}", render_os_tls_ir(plat)).unwrap();
            }
        }
        let mut math_list: Vec<&'static str> = self.uses_math_intrinsics.iter().copied().collect();
        math_list.sort();
        for name in math_list {
            let decl = match name {
                "pow" | "minnum" | "maxnum" => format!("declare double @llvm.{}.f64(double, double)", name),
                "fma" => "declare double @llvm.fma.f64(double, double, double)".to_string(),
                _ => format!("declare double @llvm.{}.f64(double)", name),
            };
            writeln!(out, "{}", decl).unwrap();
        }
        let mut math_f32_list: Vec<&'static str> = self.uses_math_f32_intrinsics.iter().copied().collect();
        math_f32_list.sort();
        for name in math_f32_list {
            let decl = match name {
                "pow" | "minnum" | "maxnum" => format!("declare float @llvm.{}.f32(float, float)", name),
                "fma" => "declare float @llvm.fma.f32(float, float, float)".to_string(),
                _ => format!("declare float @llvm.{}.f32(float)", name),
            };
            writeln!(out, "{}", decl).unwrap();
        }
        let mut ovf_list: Vec<&'static str> = self.uses_ovf_intrinsics.iter().copied().collect();
        ovf_list.sort();
        for name in ovf_list {
            writeln!(out, "declare {{ i64, i1 }} @llvm.{}.with.overflow.i64(i64, i64)", name).unwrap();
        }
        if self.uses_trap {
            writeln!(out, "declare void @llvm.trap() noreturn").unwrap();
        }
        let is_x86_64 = self.target_triple.starts_with("x86_64");
        let need_dispatch = self.uses_cpu_dispatch || self.uses_fmuladd || self.uses_fmuladd_f32;
        if need_dispatch && is_x86_64 {
            if self.mode == CompileMode::Managed && !out.contains("declare ptr @getenv(") {
                writeln!(out, "declare ptr @getenv(ptr)").unwrap();
            }
            writeln!(out, "\n{}", CPU_DISPATCH_ATTRS_X86_IR).unwrap();
            if self.mode == CompileMode::Managed {
                writeln!(out, "\n{}", CPU_DISPATCH_X86_MANAGED_IR).unwrap();
            } else {
                writeln!(out, "\n{}", CPU_DISPATCH_X86_BARE_IR).unwrap();
            }
        } else if need_dispatch {
            writeln!(out, "\n{}", CPU_DISPATCH_PORTABLE_IR).unwrap();
        }
        if self.uses_fmuladd {
            writeln!(
                out,
                "declare <4 x double> @llvm.fmuladd.v4f64(<4 x double>, <4 x double>, <4 x double>)"
            )
            .unwrap();
            if is_x86_64 {
                let avx2_ir = SIMD_MATMUL_HELPER_IR.replacen(
                    "define internal void @__fef9_matmul_f64_simd(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) nounwind {",
                    "define internal void @__fef9_matmul_f64_avx2_fma(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) #22 {",
                    1,
                );
                let avx_ir = SIMD_MATMUL_HELPER_IR
                    .replacen(
                        "define internal void @__fef9_matmul_f64_simd(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) nounwind {",
                        "define internal void @__fef9_matmul_f64_avx(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) #21 {",
                        1,
                    )
                    .replace(
                        "%f0 = call <4 x double> @llvm.fmuladd.v4f64(<4 x double> %av, <4 x double> %bv0, <4 x double> %r0)",
                        "%m0 = fmul <4 x double> %av, %bv0\n  %f0 = fadd <4 x double> %m0, %r0",
                    )
                    .replace(
                        "%f1 = call <4 x double> @llvm.fmuladd.v4f64(<4 x double> %av, <4 x double> %bv1, <4 x double> %r1)",
                        "%m1 = fmul <4 x double> %av, %bv1\n  %f1 = fadd <4 x double> %m1, %r1",
                    )
                    .replace(
                        "%f2 = call <4 x double> @llvm.fmuladd.v4f64(<4 x double> %av, <4 x double> %bv2, <4 x double> %r2)",
                        "%m2 = fmul <4 x double> %av, %bv2\n  %f2 = fadd <4 x double> %m2, %r2",
                    )
                    .replace(
                        "%f3 = call <4 x double> @llvm.fmuladd.v4f64(<4 x double> %av, <4 x double> %bv3, <4 x double> %r3)",
                        "%m3 = fmul <4 x double> %av, %bv3\n  %f3 = fadd <4 x double> %m3, %r3",
                    );
                writeln!(out, "\n{}", SIMD_MATMUL_DISPATCH_X86_IR).unwrap();
                writeln!(out, "\n{}", avx_ir).unwrap();
                writeln!(out, "\n{}", avx2_ir).unwrap();
            } else {
                writeln!(out, "\n{}", SIMD_MATMUL_HELPER_IR).unwrap();
            }
        }
        if self.uses_fmuladd_f32 {
            writeln!(
                out,
                "declare <8 x float> @llvm.fmuladd.v8f32(<8 x float>, <8 x float>, <8 x float>)"
            )
            .unwrap();
            if is_x86_64 {
                let avx2_ir = SIMD_MATMUL_F32_HELPER_IR.replacen(
                    "define internal void @__fef9_matmul_f32_simd(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) nounwind {",
                    "define internal void @__fef9_matmul_f32_avx2_fma(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) #22 {",
                    1,
                );
                let avx_ir = SIMD_MATMUL_F32_HELPER_IR
                    .replacen(
                        "define internal void @__fef9_matmul_f32_simd(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) nounwind {",
                        "define internal void @__fef9_matmul_f32_avx(ptr noalias readonly %a, ptr noalias readonly %b, ptr noalias %out, i64 %n) #21 {",
                        1,
                    )
                    .replace(
                        "%nv = call <8 x float> @llvm.fmuladd.v8f32(<8 x float> %av, <8 x float> %bv, <8 x float> %ov)",
                        "%mv = fmul <8 x float> %av, %bv\n  %nv = fadd <8 x float> %mv, %ov",
                    );
                writeln!(out, "\n{}", SIMD_MATMUL_F32_DISPATCH_X86_IR).unwrap();
                writeln!(out, "\n{}", avx_ir).unwrap();
                writeln!(out, "\n{}", avx2_ir).unwrap();
            } else {
                writeln!(out, "\n{}", SIMD_MATMUL_F32_HELPER_IR).unwrap();
            }
        }
        if self.uses_i128_div || self.uses_print_i128 {
            writeln!(out, "\n{}", I128_DIV_HELPERS_IR).unwrap();
        }
        if self.uses_print_i128 && self.mode == CompileMode::Managed {
            if !self.uses_puts && !self.extern_declared.contains("puts") {
                writeln!(out, "declare i32 @puts(ptr)").unwrap();
            }
            writeln!(out, "\n{}", PRINT_I128_HELPERS_IR).unwrap();
        }
        if self.uses_rsqrt {
            if self.target_triple.starts_with("x86_64") {
                writeln!(out, "\n{}", RSQRT_X86_HELPER_IR).unwrap();
            } else {
                writeln!(out, "\n{}", RSQRT_PORTABLE_HELPER_IR).unwrap();
            }
        }
        for (name, raw) in &self.strings {
            let escaped = escape_llvm_bytes(raw.as_bytes());
            writeln!(
                out,
                "{} = private unnamed_addr constant [{} x i8] c\"{}\\00\", align 1",
                name,
                raw.len() + 1,
                escaped
            )
            .unwrap();
        }
        if !self.strings.is_empty() || self.uses_printf || self.uses_puts || self.uses_calloc || self.uses_free || self.uses_exit {
            writeln!(out).unwrap();
        }
        out.push_str(&self.body);

        if let Some(ref dbg) = self.dbg {
            out.push_str(&dbg.emit_trailer());
        }
        if !self.errors.is_empty() {
            return Err(self.errors);
        }
        Ok(out)
    }

    fn emit_contract_check(&mut self, cond: &Expr, kind: &str, code: &str) {
        let (cr, ct) = self.emit_expr(cond);
        let cb = self.emit_coerce(cr, &ct, &TypeExpr::Bool);
        let ok_lbl = self.fresh_label("ct.ok");
        let fail_lbl = self.fresh_label("ct.fail");
        writeln!(self.body, "  br i1 {}, label %{}, label %{}\n{}:", cb, ok_lbl, fail_lbl, fail_lbl).unwrap();
        if self.mode == CompileMode::Managed {
            self.uses_puts = true;
            self.uses_exit = true;
            let msg = format!("[CONTRACT {}] {} violation in `{}`", code, kind, self.cur_fn_name);
            let (sg, _) = self.intern_string(&msg);
            writeln!(self.body, "  call i32 @puts(ptr {})\n  call void @exit(i32 101)\n  unreachable", sg).unwrap();
        } else {
            self.uses_trap = true;
            writeln!(self.body, "  call void @llvm.trap()\n  unreachable").unwrap();
        }
        writeln!(self.body, "{}:", ok_lbl).unwrap();
    }

    fn emit_fn(&mut self, func: &FnDecl) {
        self.next_reg = 0;
        self.next_lbl = 0;
        self.locals.clear();
        self.arenas.clear();
        self.drop_scopes.clear();
        self.loop_stack.clear();
        self.cur_fn_name = func.name.clone();
        self.cur_post_conds = func.post_conds.clone();

        let is_c_main = self.mode == CompileMode::Managed && func.name == "main";
        let actual_ret = if is_c_main {
            TypeExpr::I32
        } else {
            func.ret_type.clone()
        };
        self.cur_ret_ty = actual_ret.clone();

        let linkage = if self.only_module.is_some()
            || func.is_no_mangle
            || func.is_export_c
            || is_c_main
            || (func.is_pub && !(self.release && self.program_has_main))
        {
            "define"
        } else {
            "define internal"
        };
        let mut attrs = if self.mode == CompileMode::Bare {
            String::from(" nounwind \"frame-pointer\"=\"all\"")
        } else if func.is_pure {
            String::from(" nounwind")
        } else {
            String::new()
        };
        if self.release && !self.emit_debug && !is_c_main && self.mode == CompileMode::Managed && func.stmts.len() <= 16 {
            attrs.push_str(" inlinehint");
        }
        let ptr_param_count = func.params.iter().filter(|(_, t)| t.is_ptr()).count();
        // Emit `noalias` on pointer parameters of `pure fn` and single-pointer `self` methods
        let params_sig = func
            .params
            .iter()
            .map(|(p, t)| {
                if t.is_ptr() && (func.is_pure || (ptr_param_count == 1 && p == "self")) {
                    format!("ptr noalias %arg.{}", p)
                } else {
                    format!("{} %arg.{}", t.to_llvm(), p)
                }
            })
            .collect::<Vec<_>>()
            .join(", ");

        let mut saved_body = std::mem::take(&mut self.body);
        self.fn_allocas.clear();

        let fn_dbg_sub = if self.dbg.is_some() {
            let (fn_line, fn_end) = self.find_fn_source_span(&func.name);
            let mut dbg = self.dbg.take().unwrap();
            let ret_di = dbg.di_type_for(&actual_ret, &self.structs, &self.tagged_enums);
            let param_dis: Vec<Option<usize>> = func
                .params
                .iter()
                .map(|(_, t)| dbg.di_type_for(t, &self.structs, &self.tagged_enums))
                .collect();
            let sub = dbg.create_subprogram_typed(&func.name, fn_line, ret_di, &param_dis);
            let entry_loc = dbg.create_location(fn_line, 1, sub);
            self.dbg = Some(dbg);
            self.dbg_scope_stack.push(sub);
            self.dbg_cur_line = fn_line;
            self.dbg_fn_end_line = fn_end;
            self.dbg_block_depth = 0;
            self.dbg_last_loc = Some(entry_loc);
            Some((sub, fn_line, entry_loc))
        } else {
            None
        };

        let dbg_attr = fn_dbg_sub
            .map(|(sub, _, _)| format!(" !dbg !{}", sub))
            .unwrap_or_default();

        writeln!(
            saved_body,
            "{} {} @{}({}){}{} {{",
            linkage,
            actual_ret.to_llvm(),
            func.name,
            params_sig,
            attrs,
            dbg_attr
        )
        .unwrap();
        writeln!(saved_body, "entry:").unwrap();

        let mut non_ssa_params: HashSet<String> = HashSet::new();
        if !self.emit_debug {
            collect_non_ssa_params(&func.stmts, &mut non_ssa_params);
            for pc in &func.pre_conds {
                collect_non_ssa_params_expr(pc, &mut non_ssa_params);
            }
            for (_, pc) in &func.post_conds {
                collect_non_ssa_params_expr(pc, &mut non_ssa_params);
            }
        }
        for (idx, (p, t)) in func.params.iter().enumerate() {
            let is_scalar = t.is_int() || t.is_float() || *t == TypeExpr::Bool;
            if !self.emit_debug && is_scalar && !non_ssa_params.contains(p) {
                self.locals.insert(
                    p.clone(),
                    LocalVar { ptr_reg: format!("%arg.{}", p), ty: t.clone(), is_ssa_val: true },
                );
                continue;
            }
            let slot = self.fresh_reg(p);
            let lt = t.to_llvm();
            self.emit_alloca(&slot, &lt, 8);
            if let Some((sub, fn_line, ploc)) = fn_dbg_sub {
                let mut dbg = self.dbg.take().unwrap();
                let p_di = dbg.di_type_for(t, &self.structs, &self.tagged_enums).unwrap_or_else(|| dbg.i64_type_id());
                let pvar = dbg.create_param_var(p, idx + 1, fn_line, sub, p_di);
                self.dbg = Some(dbg);
                writeln!(
                    self.body,
                    "    #dbg_declare(ptr {}, !{}, !DIExpression(), !{})",
                    slot, pvar, ploc
                )
                .unwrap();
                writeln!(
                    self.body,
                    "  store {} %arg.{}, ptr {}, align 8, !dbg !{}",
                    lt, p, slot, ploc
                )
                .unwrap();
            } else {
                writeln!(self.body, "  store {} %arg.{}, ptr {}, align 8", lt, p, slot).unwrap();
            }
            self.locals.insert(p.clone(), LocalVar { ptr_reg: slot, ty: t.clone(), is_ssa_val: false });
        }

        // Runtime noalias checks for pure fn pointers and mutable slices under --check-ub
        if self.check_ub && self.mode == CompileMode::Managed {
            if func.is_pure {
                let ptr_params: Vec<&str> = func
                    .params
                    .iter()
                    .filter(|(_, t)| t.is_ptr())
                    .map(|(p, _)| p.as_str())
                    .collect();
                for i in 0..ptr_params.len() {
                    for j in (i + 1)..ptr_params.len() {
                        self.uses_ub_runtime = true;
                        writeln!(
                            self.body,
                            "  call void @__fef9_ub_check_noalias(ptr %arg.{}, ptr %arg.{})",
                            ptr_params[i], ptr_params[j]
                        )
                        .unwrap();
                    }
                }
            }
            let slice_params: Vec<(&str, usize, bool)> = func
                .params
                .iter()
                .filter_map(|(p, t)| match t {
                    TypeExpr::Slice { elem, is_mut } => Some((
                        p.as_str(),
                        type_size_bytes(elem, &self.structs, &self.tagged_enums, 0).max(1),
                        *is_mut,
                    )),
                    _ => None,
                })
                .collect();
            for i in 0..slice_params.len() {
                for j in (i + 1)..slice_params.len() {
                    if slice_params[i].2 || slice_params[j].2 {
                        self.uses_ub_runtime = true;
                        let p1 = self.fresh_reg("slp1");
                        let l1 = self.fresh_reg("sll1");
                        let b1 = self.fresh_reg("slb1");
                        let p2 = self.fresh_reg("slp2");
                        let l2 = self.fresh_reg("sll2");
                        let b2 = self.fresh_reg("slb2");
                        writeln!(
                            self.body,
                            "  {} = extractvalue {{ ptr, i64 }} %arg.{}, 0\n  {} = extractvalue {{ ptr, i64 }} %arg.{}, 1\n  {} = mul i64 {}, {}",
                            p1, slice_params[i].0, l1, slice_params[i].0, b1, l1, slice_params[i].1
                        )
                        .unwrap();
                        writeln!(
                            self.body,
                            "  {} = extractvalue {{ ptr, i64 }} %arg.{}, 0\n  {} = extractvalue {{ ptr, i64 }} %arg.{}, 1\n  {} = mul i64 {}, {}",
                            p2, slice_params[j].0, l2, slice_params[j].0, b2, l2, slice_params[j].1
                        )
                        .unwrap();
                        writeln!(
                            self.body,
                            "  call void @__fef9_ub_check_slice_noalias(ptr {}, i64 {}, ptr {}, i64 {})",
                            p1, b1, p2, b2
                        )
                        .unwrap();
                    }
                }
            }
        }

        // Emit runtime precondition checks
        let pres = func.pre_conds.clone();
        for pre in &pres {
            let pre_start = self.body.len();
            self.emit_contract_check(pre, "pre", "E0601");
            if let Some(loc) = self.dbg_last_loc {
                self.attach_dbg_to_new_lines(pre_start, loc);
            }
        }

        if !self.emit_block(&func.stmts) {
            let ret_start = self.body.len();
            match actual_ret {
                TypeExpr::Void => writeln!(self.body, "  ret void").unwrap(),
                TypeExpr::F32 => writeln!(self.body, "  ret float 0.0").unwrap(),
                TypeExpr::F64 => writeln!(self.body, "  ret double 0.0").unwrap(),
                TypeExpr::Ptr(_) => writeln!(self.body, "  ret ptr null").unwrap(),
                TypeExpr::Slice { .. } | TypeExpr::StrSlice => {
                    writeln!(self.body, "  ret {{ ptr, i64 }} zeroinitializer").unwrap()
                }
                TypeExpr::Array { .. } | TypeExpr::Matrix { .. } | TypeExpr::Named(_) => {
                    writeln!(self.body, "  ret {} zeroinitializer", actual_ret.to_llvm()).unwrap()
                }
                _ => writeln!(self.body, "  ret {} 0", actual_ret.to_llvm()).unwrap(),
            }
            if let Some(loc) = self.dbg_last_loc {
                self.attach_dbg_to_new_lines(ret_start, loc);
            }
        }
        if fn_dbg_sub.is_some() {
            let end_loc = self.dbg_last_loc.unwrap_or(0);
            let mut scan_pos = 0usize;
            if self.body.len() > 0 && end_loc > 0 {
                // Ensure any untagged runtime/noalias calls emitted in entry also carry !dbg
                if self.check_ub {
                    self.attach_dbg_to_new_lines(scan_pos, end_loc);
                }
                scan_pos = self.body.len();
                let _ = scan_pos;
            }
            self.dbg_scope_stack.pop();
            self.dbg_last_loc = None;
        }
        saved_body.push_str(&self.fn_allocas);
        saved_body.push_str(&self.body);
        writeln!(saved_body, "}}\n").unwrap();
        self.body = saved_body;
        self.fn_allocas.clear();
    }

    fn emit_block(&mut self, stmts: &[Stmt]) -> bool {
        let pushed_lex = if self.dbg.is_some() && !self.dbg_scope_stack.is_empty() && self.dbg_block_depth > 0 {
            let parent = *self.dbg_scope_stack.last().unwrap();
            let line = self.dbg_cur_line.max(1);
            let mut dbg = self.dbg.take().unwrap();
            let blk = dbg.create_lexical_block(parent, line, 5);
            self.dbg = Some(dbg);
            self.dbg_scope_stack.push(blk);
            true
        } else {
            false
        };
        self.dbg_block_depth += 1;
        self.drop_scopes.push(Vec::new());
        let mut terminated = false;
        for s in stmts {
            if self.emit_stmt(s) {
                terminated = true;
                break;
            }
        }
        let scope = self.drop_scopes.pop().unwrap_or_default();
        if !terminated && !scope.is_empty() {
            let drop_start = self.body.len();
            for entry in scope.iter().rev() {
                self.emit_drop_entry(entry);
            }
            if let Some(loc) = self.dbg_last_loc {
                self.attach_dbg_to_new_lines(drop_start, loc);
            }
        }
        self.dbg_block_depth = self.dbg_block_depth.saturating_sub(1);
        if pushed_lex {
            self.dbg_scope_stack.pop();
        }
        terminated
    }

    fn is_droppable_ty(&self, ty: &TypeExpr) -> bool {
        self.is_droppable_ty_depth(ty, 0)
    }

    fn is_droppable_ty_depth(&self, ty: &TypeExpr, depth: usize) -> bool {
        if depth > 8 { return false; }
        if let TypeExpr::Named(sn) = ty {
            if self.drop_fns.contains_key(sn) {
                return true;
            }
            if let Some(sdecl) = self.structs.get(sn) {
                return sdecl.fields.iter().any(|f| self.is_droppable_ty_depth(&f.ty, depth + 1));
            }
        }
        false
    }

    fn emit_drop_value(&mut self, slot_ptr: &str, ty: &TypeExpr) {
        if let TypeExpr::Named(sn) = ty.clone() {
            if sn == "__ArenaBase" {
                let bp = self.fresh_reg("arena.free");
                writeln!(self.body, "  {} = load ptr, ptr {}, align 8", bp, slot_ptr).unwrap();
                writeln!(self.body, "  call void @free(ptr {})", bp).unwrap();
                return;
            }
            if let Some(dfn) = self.drop_fns.get(&sn).cloned() {
                writeln!(self.body, "  call void @{}(ptr {})", dfn, slot_ptr).unwrap();
            }
            if let Some(sdecl) = self.structs.get(&sn).cloned() {
                for (i, f) in sdecl.fields.iter().enumerate().rev() {
                    if self.is_droppable_ty(&f.ty) {
                        let fptr = self.fresh_reg("dfld");
                        writeln!(self.body, "  {} = getelementptr inbounds %struct.{}, ptr {}, i32 0, i32 {}", fptr, sn, slot_ptr, i).unwrap();
                        self.emit_drop_value(&fptr, &f.ty);
                    }
                }
            }
        }
    }

    fn emit_drop_entry(&mut self, entry: &DropEntry) {
        let fv = self.fresh_reg("dflag");
        let run_lbl = self.fresh_label("drop.run");
        let skip_lbl = self.fresh_label("drop.skip");
        writeln!(self.body, "  {} = load i1, ptr {}, align 1", fv, entry.flag_ptr).unwrap();
        writeln!(self.body, "  br i1 {}, label %{}, label %{}\n{}:", fv, run_lbl, skip_lbl, run_lbl).unwrap();
        writeln!(self.body, "  store i1 0, ptr {}, align 1", entry.flag_ptr).unwrap();
        self.emit_drop_value(&entry.slot_ptr, &entry.ty);
        writeln!(self.body, "  br label %{}\n{}:", skip_lbl, skip_lbl).unwrap();
    }

    fn emit_drops_down_to(&mut self, target_depth: usize) {
        let snapshot: Vec<Vec<DropEntry>> = if target_depth < self.drop_scopes.len() {
            self.drop_scopes[target_depth..].to_vec()
        } else {
            Vec::new()
        };
        for scope in snapshot.iter().rev() {
            for entry in scope.iter().rev() {
                self.emit_drop_entry(entry);
            }
        }
    }

    fn mark_moved(&mut self, expr: &Expr) {
        if let Expr::Ident(name) = expr {
            let mut flag_opt: Option<String> = None;
            for scope in self.drop_scopes.iter().rev() {
                if let Some(e) = scope.iter().rev().find(|e| e.name == *name) {
                    flag_opt = Some(e.flag_ptr.clone());
                    break;
                }
            }
            if let Some(fp) = flag_opt {
                writeln!(self.body, "  store i1 0, ptr {}, align 1", fp).unwrap();
            }
        }
    }

    fn emit_coerce(&mut self, reg: String, from: &TypeExpr, to: &TypeExpr) -> String {
        if from == to {
            return reg;
        }
        if matches!(to, TypeExpr::Named(_)) || matches!(from, TypeExpr::Named(_)) {
            return reg;
        }
        if *from == TypeExpr::F32 && *to == TypeExpr::F64 {
            let d = self.fresh_reg("fext");
            writeln!(self.body, "  {} = fpext float {} to double", d, reg).unwrap();
            return d;
        }
        if *from == TypeExpr::F64 && *to == TypeExpr::F32 {
            let d = self.fresh_reg("ftrn");
            writeln!(self.body, "  {} = fptrunc double {} to float", d, reg).unwrap();
            return d;
        }
        if from.is_ptr() && *to == TypeExpr::StrSlice {
            let len_val = if let Some(&len_lit) = self.str_lens.get(&reg) {
                len_lit.to_string()
            } else if self.mode == CompileMode::Managed {
                self.uses_strlen = true;
                let sl = self.fresh_reg("slen");
                writeln!(self.body, "  {} = call i64 @strlen(ptr {})", sl, reg).unwrap();
                sl
            } else {
                "0".to_string()
            };
            let p0 = self.fresh_reg("ss0");
            let p1 = self.fresh_reg("ss1");
            writeln!(self.body, "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0", p0, reg).unwrap();
            writeln!(self.body, "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1", p1, p0, len_val).unwrap();
            return p1;
        }
        if from.is_ptr() && to.is_ptr() {
            return reg;
        }
        if from.is_ptr() && to.is_int() {
            let d = self.fresh_reg("p2i");
            writeln!(self.body, "  {} = ptrtoint ptr {} to {}", d, reg, to.to_llvm()).unwrap();
            return d;
        }
        if from.is_int() && to.is_ptr() {
            let d = self.fresh_reg("i2p");
            writeln!(self.body, "  {} = inttoptr {} {} to ptr", d, from.to_llvm(), reg).unwrap();
            return d;
        }
        if (from.is_int() || *from == TypeExpr::Bool) && (to.is_int() || *to == TypeExpr::Bool) {
            let fb = from.int_bits();
            let tb = to.int_bits();
            if fb == tb {
                return reg;
            }
            if *to == TypeExpr::Bool {
                let d = self.fresh_reg("tobool");
                writeln!(self.body, "  {} = icmp ne {} {}, 0", d, from.to_llvm(), reg).unwrap();
                return d;
            }
            let d = self.fresh_reg("cast");
            if tb > fb {
                let op = if from.is_unsigned() { "zext" } else { "sext" };
                writeln!(self.body, "  {} = {} {} {} to {}", d, op, from.to_llvm(), reg, to.to_llvm()).unwrap();
            } else {
                writeln!(self.body, "  {} = trunc {} {} to {}", d, from.to_llvm(), reg, to.to_llvm()).unwrap();
            }
            return d;
        }
        if from.is_int() && to.is_float() {
            let d = self.fresh_reg("i2f");
            let op = if from.is_unsigned() { "uitofp" } else { "sitofp" };
            writeln!(self.body, "  {} = {} {} {} to {}", d, op, from.to_llvm(), reg, to.to_llvm()).unwrap();
            return d;
        }
        if from.is_float() && to.is_int() {
            let d = self.fresh_reg("f2i");
            let op = if to.is_unsigned() { "fptoui" } else { "fptosi" };
            writeln!(self.body, "  {} = {} {} {} to {}", d, op, from.to_llvm(), reg, to.to_llvm()).unwrap();
            return d;
        }
        reg
    }

    fn emit_lvalue_ptr(&mut self, expr: &Expr) -> (String, TypeExpr) {
        match expr {
            Expr::Ident(name) => {
                if let Some(lv) = self.locals.get(name).cloned() {
                    if lv.is_ssa_val {
                        let slot = self.fresh_reg(name);
                        let lt = lv.ty.to_llvm();
                        self.emit_alloca(&slot, &lt, 8);
                        writeln!(self.body, "  store {} {}, ptr {}, align 8", lt, lv.ptr_reg, slot).unwrap();
                        self.locals.insert(name.clone(), LocalVar { ptr_reg: slot.clone(), ty: lv.ty.clone(), is_ssa_val: false });
                        (slot, lv.ty)
                    } else {
                        (lv.ptr_reg, lv.ty)
                    }
                } else if let Some(gt) = self.globals.get(name) {
                    (format!("@{}", name), gt.clone())
                } else {
                    self.record_ice(format!("Undefined lvalue `{}` in `{}`", name, self.cur_fn_name));
                    ("null".into(), TypeExpr::I64)
                }
            }
            Expr::Field { base, field } => {
                let (bptr, bty) = self.emit_lvalue_ptr(base);
                let (struct_ptr, sname) = match bty {
                    TypeExpr::Named(s) => (bptr, s),
                    TypeExpr::Ptr(inner) => match *inner {
                        TypeExpr::Named(s) => {
                            let lp = self.fresh_reg("slf");
                            writeln!(self.body, "  {} = load ptr, ptr {}, align 8", lp, bptr).unwrap();
                            (lp, s)
                        }
                        other => {
                            self.record_ice(format!("Field access `{}` on ptr to {:?}", field, other));
                            return ("null".into(), TypeExpr::I64);
                        }
                    },
                    other => {
                        self.record_ice(format!("Field access `{}` on non-struct type {:?}", field, other));
                        return ("null".into(), TypeExpr::I64);
                    }
                };
                let Some(sdecl) = self.structs.get(&sname).cloned() else {
                    self.record_ice(format!("Unknown struct `{}`", sname));
                    return ("null".into(), TypeExpr::I64);
                };
                let Some((idx, fdecl)) = sdecl
                    .fields
                    .iter()
                    .enumerate()
                    .find(|(_, f)| f.name == *field)
                else {
                    self.record_ice(format!("Unknown field `{}` on struct `{}`", field, sname));
                    return ("null".into(), TypeExpr::I64);
                };
                let gep = self.fresh_reg("fld");
                writeln!(
                    self.body,
                    "  {} = getelementptr inbounds %struct.{}, ptr {}, i32 0, i32 {}",
                    gep, sname, struct_ptr, idx
                )
                .unwrap();
                (gep, fdecl.ty.clone())
            }
            Expr::Index { base, index } => {
                let (idx_r, idx_t) = self.emit_expr(index);
                let idx_i64 = self.emit_coerce(idx_r, &idx_t, &TypeExpr::I64);
                match base.as_ref() {
                    Expr::Ident(_) | Expr::Field { .. } | Expr::Index { .. } | Expr::MultiIndex { .. } => {
                        let (bptr, bty) = self.emit_lvalue_ptr(base);
                        match bty {
                            TypeExpr::Array { elem, len, .. } => {
                                if self.check_ub {
                                    let oob = self.fresh_reg("oob");
                                    writeln!(self.body, "  {} = icmp uge i64 {}, {}", oob, idx_i64, len).unwrap();
                                    self.emit_ub_trap(&oob, "E0702", &format!("Out-of-bounds array access (len={})", len));
                                }
                                let gep = self.fresh_reg("elem");
                                writeln!(
                                    self.body,
                                    "  {} = getelementptr inbounds [{} x {}], ptr {}, i64 0, i64 {}",
                                    gep, len, elem.to_llvm(), bptr, idx_i64
                                )
                                .unwrap();
                                (gep, *elem)
                            }
                            TypeExpr::Slice { elem, .. } => {
                                let sv = self.fresh_reg("slv");
                                let sp = self.fresh_reg("slp");
                                let sl = self.fresh_reg("sll");
                                writeln!(self.body, "  {} = load {{ ptr, i64 }}, ptr {}, align 8", sv, bptr).unwrap();
                                writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 0", sp, sv).unwrap();
                                writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 1", sl, sv).unwrap();
                                if self.check_ub {
                                    let oob = self.fresh_reg("soob");
                                    writeln!(self.body, "  {} = icmp uge i64 {}, {}", oob, idx_i64, sl).unwrap();
                                    self.emit_ub_trap(&oob, "E0702", "Out-of-bounds slice access");
                                    if self.mode == CompileMode::Managed {
                                        self.uses_ub_runtime = true;
                                        let esz = type_size_bytes(&elem, &self.structs, &self.tagged_enums, 0).max(1);
                                        let boff = self.fresh_reg("sboff");
                                        writeln!(self.body, "  {} = mul i64 {}, {}", boff, idx_i64, esz).unwrap();
                                        writeln!(self.body, "  call void @__fef9_ub_check_live_bounds(ptr {}, i64 {}, i64 {})", sp, boff, esz).unwrap();
                                    }
                                }
                                let gep = self.fresh_reg("selem");
                                writeln!(
                                    self.body,
                                    "  {} = getelementptr inbounds {}, ptr {}, i64 {}",
                                    gep, elem.to_llvm(), sp, idx_i64
                                )
                                .unwrap();
                                (gep, *elem)
                            }
                            TypeExpr::StrSlice => {
                                let sv = self.fresh_reg("ssv");
                                let sp = self.fresh_reg("ssp");
                                let sl = self.fresh_reg("ssl");
                                writeln!(self.body, "  {} = load {{ ptr, i64 }}, ptr {}, align 8", sv, bptr).unwrap();
                                writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 0", sp, sv).unwrap();
                                writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 1", sl, sv).unwrap();
                                if self.check_ub {
                                    let oob = self.fresh_reg("ssoob");
                                    writeln!(self.body, "  {} = icmp uge i64 {}, {}", oob, idx_i64, sl).unwrap();
                                    self.emit_ub_trap(&oob, "E0702", "Out-of-bounds &str index access");
                                    if self.mode == CompileMode::Managed {
                                        self.uses_ub_runtime = true;
                                        writeln!(self.body, "  call void @__fef9_ub_check_access(ptr {}, i64 {}, i64 1, i1 false)", sp, idx_i64).unwrap();
                                    }
                                }
                                let gep = self.fresh_reg("sselem");
                                writeln!(
                                    self.body,
                                    "  {} = getelementptr inbounds i8, ptr {}, i64 {}",
                                    gep, sp, idx_i64
                                )
                                .unwrap();
                                (gep, TypeExpr::U8)
                            }
                            TypeExpr::Ptr(elem) => {
                                let loaded_p = self.fresh_reg("pload");
                                writeln!(self.body, "  {} = load ptr, ptr {}, align 8", loaded_p, bptr).unwrap();
                                let gep = self.fresh_reg("pelem");
                                writeln!(
                                    self.body,
                                    "  {} = getelementptr inbounds {}, ptr {}, i64 {}",
                                    gep, elem.to_llvm(), loaded_p, idx_i64
                                )
                                .unwrap();
                                (gep, *elem)
                            }
                            other => {
                                self.record_ice(format!("Cannot index {:?}", other));
                                ("null".into(), TypeExpr::I64)
                            }
                        }
                    }
                    _ => {
                        let (br, bty) = self.emit_expr(base);
                        match bty {
                            TypeExpr::Slice { elem, .. } => {
                                let sp = self.fresh_reg("slp");
                                let sl = self.fresh_reg("sll");
                                writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 0", sp, br).unwrap();
                                writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 1", sl, br).unwrap();
                                if self.check_ub {
                                    let oob = self.fresh_reg("soob");
                                    writeln!(self.body, "  {} = icmp uge i64 {}, {}", oob, idx_i64, sl).unwrap();
                                    self.emit_ub_trap(&oob, "E0702", "Out-of-bounds slice access");
                                    if self.mode == CompileMode::Managed {
                                        self.uses_ub_runtime = true;
                                        let esz = type_size_bytes(&elem, &self.structs, &self.tagged_enums, 0).max(1);
                                        let boff = self.fresh_reg("sboff");
                                        writeln!(self.body, "  {} = mul i64 {}, {}", boff, idx_i64, esz).unwrap();
                                        writeln!(self.body, "  call void @__fef9_ub_check_live_bounds(ptr {}, i64 {}, i64 {})", sp, boff, esz).unwrap();
                                    }
                                }
                                let gep = self.fresh_reg("selem");
                                writeln!(
                                    self.body,
                                    "  {} = getelementptr inbounds {}, ptr {}, i64 {}",
                                    gep, elem.to_llvm(), sp, idx_i64
                                )
                                .unwrap();
                                (gep, *elem)
                            }
                            TypeExpr::StrSlice => {
                                let sp = self.fresh_reg("ssp");
                                let sl = self.fresh_reg("ssl");
                                writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 0", sp, br).unwrap();
                                writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 1", sl, br).unwrap();
                                if self.check_ub {
                                    let oob = self.fresh_reg("ssoob");
                                    writeln!(self.body, "  {} = icmp uge i64 {}, {}", oob, idx_i64, sl).unwrap();
                                    self.emit_ub_trap(&oob, "E0702", "Out-of-bounds &str index access");
                                    if self.mode == CompileMode::Managed {
                                        self.uses_ub_runtime = true;
                                        writeln!(self.body, "  call void @__fef9_ub_check_access(ptr {}, i64 {}, i64 1, i1 false)", sp, idx_i64).unwrap();
                                    }
                                }
                                let gep = self.fresh_reg("sselem");
                                writeln!(
                                    self.body,
                                    "  {} = getelementptr inbounds i8, ptr {}, i64 {}",
                                    gep, sp, idx_i64
                                )
                                .unwrap();
                                (gep, TypeExpr::U8)
                            }
                            _ => {
                                let elem = match bty {
                                    TypeExpr::Ptr(e) => *e,
                                    _ => TypeExpr::U8,
                                };
                                let gep = self.fresh_reg("pelem");
                                writeln!(
                                    self.body,
                                    "  {} = getelementptr inbounds {}, ptr {}, i64 {}",
                                    gep, elem.to_llvm(), br, idx_i64
                                )
                                .unwrap();
                                (gep, elem)
                            }
                        }
                    }
                }
            }
            Expr::MultiIndex { base, row, col } => {
                let (bptr, bty) = self.emit_lvalue_ptr(base);
                let (rr, rt) = self.emit_expr(row);
                let (cr, ct) = self.emit_expr(col);
                let ri = self.emit_coerce(rr, &rt, &TypeExpr::I64);
                let ci = self.emit_coerce(cr, &ct, &TypeExpr::I64);
                let (elem, rows, cols, col_major) = match bty {
                    TypeExpr::Matrix { elem, rows, cols, col_major, .. } => (*elem, rows as i64, cols as i64, col_major),
                    _ => (TypeExpr::F64, 1, 1, true),
                };
                if self.check_ub && rows > 0 && cols > 0 {
                    let rb = self.fresh_reg("mroob");
                    let cb = self.fresh_reg("mcoob");
                    let bad = self.fresh_reg("moob");
                    writeln!(self.body, "  {} = icmp uge i64 {}, {}", rb, ri, rows).unwrap();
                    writeln!(self.body, "  {} = icmp uge i64 {}, {}", cb, ci, cols).unwrap();
                    writeln!(self.body, "  {} = or i1 {}, {}", bad, rb, cb).unwrap();
                    self.emit_ub_trap(&bad, "E0702", &format!("Out-of-bounds matrix access ({}x{})", rows, cols));
                }
                let off = self.fresh_reg("moff");
                let idx = self.fresh_reg("midx");
                if col_major {
                    writeln!(self.body, "  {} = mul i64 {}, {}\n  {} = add i64 {}, {}", off, ci, rows, idx, off, ri).unwrap();
                } else {
                    writeln!(self.body, "  {} = mul i64 {}, {}\n  {} = add i64 {}, {}", off, ri, cols, idx, off, ci).unwrap();
                }
                let gep = self.fresh_reg("mptr");
                writeln!(
                    self.body,
                    "  {} = getelementptr inbounds {}, ptr {}, i64 {}",
                    gep, elem.to_llvm(), bptr, idx
                )
                .unwrap();
                (gep, elem)
            }
            Expr::Unary { op: "*", operand } => {
                let (pr, pty) = self.emit_expr(operand);
                let elem = match pty {
                    TypeExpr::Ptr(e) => *e,
                    _ => TypeExpr::U64,
                };
                (pr, elem)
            }
            other => {
                self.record_ice(format!("Unsupported lvalue: {:?}", other));
                ("null".into(), TypeExpr::I64)
            }
        }
    }

    fn emit_stmt(&mut self, stmt: &Stmt) -> bool {
        let dbg_info = if self.dbg.is_some() && !self.dbg_scope_stack.is_empty() {
            let stmt_line = self.advance_dbg_line(stmt);
            let cur_scope = *self.dbg_scope_stack.last().unwrap();
            let mut dbg = self.dbg.take().unwrap();
            let loc_id = dbg.create_location(stmt_line, 5, cur_scope);
            self.dbg = Some(dbg);
            self.dbg_last_loc = Some(loc_id);
            Some((self.body.len(), stmt_line, cur_scope, loc_id))
        } else {
            None
        };
        let term = self.emit_stmt_inner(stmt);
        if let Some((body_start, stmt_line, cur_scope, loc_id)) = dbg_info {
            if let Stmt::Let { name, .. } = stmt {
                if let Some(lv) = self.locals.get(name).cloned() {
                    let mut dbg = self.dbg.take().unwrap();
                    let l_di = dbg
                        .di_type_for(&lv.ty, &self.structs, &self.tagged_enums)
                        .unwrap_or_else(|| dbg.i64_type_id());
                    let lvar = dbg.create_local_var_typed(name, stmt_line, cur_scope, l_di);
                    self.dbg = Some(dbg);
                    writeln!(
                        self.body,
                        "    #dbg_declare(ptr {}, !{}, !DIExpression(), !{})",
                        lv.ptr_reg, lvar, loc_id
                    )
                    .unwrap();
                }
            }
            self.attach_dbg_to_new_lines(body_start, loc_id);
        }
        term
    }

    fn emit_stmt_inner(&mut self, stmt: &Stmt) -> bool {
        match stmt {
            Stmt::Arena { name, size_bytes, body } => {
                self.uses_calloc = true;
                self.uses_free = true;
                let (sr, st) = self.emit_expr(size_bytes);
                let cap = self.emit_coerce(sr, &st, &TypeExpr::I64);
                let base = self.fresh_reg(&format!("arena.{}.base", name));
                let base_slot = self.fresh_reg(&format!("arena.{}.slot", name));
                let cur_ptr = self.fresh_reg(&format!("arena.{}.cur", name));
                let flag_ptr = self.fresh_reg(&format!("dflag.arena.{}", name));
                writeln!(self.body, "  {} = call ptr @calloc(i64 1, i64 {})", base, cap).unwrap();
                self.emit_alloca(&base_slot, "ptr", 8);
                writeln!(self.body, "  store ptr {}, ptr {}, align 8", base, base_slot).unwrap();
                self.emit_alloca(&cur_ptr, "i64", 8);
                writeln!(self.body, "  store i64 0, ptr {}, align 8", cur_ptr).unwrap();
                self.emit_alloca(&flag_ptr, "i1", 1);
                writeln!(self.body, "  store i1 1, ptr {}, align 1", flag_ptr).unwrap();
                let entry = DropEntry {
                    name: format!("__arena_{}", name),
                    slot_ptr: base_slot,
                    ty: TypeExpr::Named("__ArenaBase".into()),
                    flag_ptr,
                };
                self.drop_scopes.push(vec![entry.clone()]);
                let prev = self.arenas.insert(
                    name.clone(),
                    ArenaInfo { base_reg: base, cursor_ptr: cur_ptr, cap_reg: cap },
                );
                let term = self.emit_block(body);
                if let Some(p) = prev {
                    self.arenas.insert(name.clone(), p);
                } else {
                    self.arenas.remove(name);
                }
                self.drop_scopes.pop();
                if !term {
                    self.emit_drop_entry(&entry);
                }
                term
            }
            Stmt::Let { name, ty, value, .. } => {
                if let (Some(TypeExpr::Array { elem, len, .. }), Expr::ArrayRepeat { value: rv, .. }) = (ty, value) {
                    let slot = self.fresh_reg(name);
                    let arr_ty = TypeExpr::Array { elem: elem.clone(), len: *len, len_const: None };
                    self.emit_alloca(&slot, &arr_ty.to_llvm(), 8);
                    let (vr, vt) = self.emit_expr(rv);
                    let vc = self.emit_coerce(vr, &vt, elem);
                    if *len <= 32 {
                        for i in 0..*len {
                            let ep = self.fresh_reg("ainit");
                            writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i64 0, i64 {}", ep, arr_ty.to_llvm(), slot, i).unwrap();
                            writeln!(self.body, "  store {} {}, ptr {}", elem.to_llvm(), vc, ep).unwrap();
                        }
                    } else {
                        let i_slot = self.fresh_reg("ai");
                        self.emit_alloca(&i_slot, "i64", 8);
                        writeln!(self.body, "  store i64 0, ptr {}", i_slot).unwrap();
                        let lc = self.fresh_label("ainit.cond");
                        let lb = self.fresh_label("ainit.body");
                        let le = self.fresh_label("ainit.end");
                        writeln!(self.body, "  br label %{}\n{}:", lc, lc).unwrap();
                        let iv = self.fresh_reg("aiv");
                        let cmp = self.fresh_reg("aic");
                        writeln!(self.body, "  {} = load i64, ptr {}\n  {} = icmp slt i64 {}, {}\n  br i1 {}, label %{}, label %{}", iv, i_slot, cmp, iv, len, cmp, lb, le).unwrap();
                        writeln!(self.body, "{}:", lb).unwrap();
                        let ep = self.fresh_reg("aep");
                        writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i64 0, i64 {}\n  store {} {}, ptr {}", ep, arr_ty.to_llvm(), slot, iv, elem.to_llvm(), vc, ep).unwrap();
                        let ni = self.fresh_reg("ani");
                        writeln!(self.body, "  {} = add i64 {}, 1\n  store i64 {}, ptr {}\n  br label %{}\n{}:", ni, iv, ni, i_slot, lc, le).unwrap();
                    }
                    self.locals.insert(name.clone(), LocalVar { ptr_reg: slot, ty: arr_ty, is_ssa_val: false });
                    return false;
                }
                if let Expr::ArrayLit(items) = value {
                    let (elem, len, is_matrix, rows, cols, col_major) = match ty {
                        Some(TypeExpr::Array { elem, len, .. }) => (elem.as_ref().clone(), *len, false, 0, 0, true),
                        Some(TypeExpr::Matrix { elem, rows, cols, col_major, .. }) => {
                            (elem.as_ref().clone(), (*rows) * (*cols), true, *rows, *cols, *col_major)
                        }
                        _ => (TypeExpr::I64, items.len(), false, 0, 0, true),
                    };
                    let store_ty = if is_matrix {
                        TypeExpr::Matrix {
                            elem: Box::new(elem.clone()),
                            rows,
                            cols,
                            rows_const: None,
                            cols_const: None,
                            col_major,
                        }
                    } else {
                        TypeExpr::Array { elem: Box::new(elem.clone()), len, len_const: None }
                    };
                    let slot = self.fresh_reg(name);
                    self.emit_alloca(&slot, &store_ty.to_llvm(), 8);
                    for (i, it) in items.iter().enumerate() {
                        let (vr, vt) = self.emit_expr(it);
                        let vc = self.emit_coerce(vr, &vt, &elem);
                        let ep = self.fresh_reg("ae");
                        writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i64 0, i64 {}", ep, store_ty.to_llvm(), slot, i).unwrap();
                        writeln!(self.body, "  store {} {}, ptr {}", elem.to_llvm(), vc, ep).unwrap();
                    }
                    self.locals.insert(name.clone(), LocalVar { ptr_reg: slot, ty: store_ty, is_ssa_val: false });
                    return false;
                }
                if let (Some(TypeExpr::Matrix { elem, rows, cols, col_major, .. }), Expr::ArrayRepeat { value: rv, .. }) = (ty, value) {
                    let len = (*rows) * (*cols);
                    let mat_ty = TypeExpr::Matrix {
                        elem: elem.clone(),
                        rows: *rows,
                        cols: *cols,
                        rows_const: None,
                        cols_const: None,
                        col_major: *col_major,
                    };
                    let slot = self.fresh_reg(name);
                    self.emit_alloca(&slot, &mat_ty.to_llvm(), 8);
                    let (vr, vt) = self.emit_expr(rv);
                    let vc = self.emit_coerce(vr, &vt, elem);
                    for i in 0..len {
                        let ep = self.fresh_reg("minit");
                        writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i64 0, i64 {}", ep, mat_ty.to_llvm(), slot, i).unwrap();
                        writeln!(self.body, "  store {} {}, ptr {}", elem.to_llvm(), vc, ep).unwrap();
                    }
                    self.locals.insert(name.clone(), LocalVar { ptr_reg: slot, ty: mat_ty, is_ssa_val: false });
                    return false;
                }
                if let Some(TypeExpr::Slice { elem, is_mut }) = ty {
                    if let Expr::Ident(arr_name) = value {
                        if let Some(lv) = self.locals.get(arr_name).cloned() {
                            if let TypeExpr::Array { len, .. } = lv.ty {
                                let sl_ty = TypeExpr::Slice { elem: elem.clone(), is_mut: *is_mut };
                                let s0 = self.fresh_reg("sl0");
                                let s1 = self.fresh_reg("sl1");
                                let slot = self.fresh_reg(name);
                                self.emit_alloca(&slot, "{ ptr, i64 }", 8);
                                writeln!(self.body, "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0", s0, lv.ptr_reg).unwrap();
                                writeln!(self.body, "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1", s1, s0, len).unwrap();
                                writeln!(self.body, "  store {{ ptr, i64 }} {}, ptr {}, align 8", s1, slot).unwrap();
                                self.locals.insert(name.clone(), LocalVar { ptr_reg: slot, ty: sl_ty, is_ssa_val: false });
                                return false;
                            }
                        }
                    }
                }
                let (vr, vt) = self.emit_expr(value);
                let final_ty = ty.clone().unwrap_or_else(|| vt.clone());
                if self.is_droppable_ty(&final_ty) {
                    self.mark_moved(value);
                }
                let vc = self.emit_coerce(vr, &vt, &final_ty);
                let slot = self.fresh_reg(name);
                self.emit_alloca(&slot, &final_ty.to_llvm(), 8);
                writeln!(self.body, "  store {} {}, ptr {}, align 8", final_ty.to_llvm(), vc, slot).unwrap();
                if self.is_droppable_ty(&final_ty) {
                    let fslot = self.fresh_reg(&format!("dflag.{}", name));
                    self.emit_alloca(&fslot, "i1", 1);
                    writeln!(self.body, "  store i1 1, ptr {}, align 1", fslot).unwrap();
                    if let Some(top) = self.drop_scopes.last_mut() {
                        top.push(DropEntry { name: name.clone(), slot_ptr: slot.clone(), ty: final_ty.clone(), flag_ptr: fslot });
                    }
                }
                self.locals.insert(name.clone(), LocalVar { ptr_reg: slot, ty: final_ty, is_ssa_val: false });
                false
            }
            Stmt::Assign { target, op, value } => {
                // Bit-packed struct field read-modify-write!
                if let Expr::Field { base, field } = target {
                    if let Some((bptr, sname)) = self.try_resolve_bitpacked_base(base) {
                        let layout = self.packed_layouts.get(&sname).cloned().unwrap();
                        if let Some(cf) = layout.fields.iter().find(|f| f.name == *field).cloned() {
                            let bb = (layout.total_bytes * 8).max(8);
                            let fb = cf.ty.bit_width();
                            let shift = cf.bit_offset;
                            let field_ty = TypeExpr::BitInt {
                                bits: fb as u16,
                                signed: matches!(cf.ty, FieldType::Int { signed: true, .. }),
                            };
                            let raw = self.fresh_reg("bfraw");
                            writeln!(self.body, "  {} = load i{}, ptr {}, align 1", raw, bb, bptr).unwrap();
                            let (vr, vt) = self.emit_expr(value);
                            let new_f = if *op == "=" {
                                self.emit_coerce(vr, &vt, &field_ty)
                            } else {
                                let sh = if shift > 0 {
                                    let t = self.fresh_reg("bfsh");
                                    writeln!(self.body, "  {} = lshr i{} {}, {}", t, bb, raw, shift).unwrap();
                                    t
                                } else {
                                    raw.clone()
                                };
                                let cur = self.fresh_reg("bfcur");
                                writeln!(self.body, "  {} = trunc i{} {} to i{}", cur, bb, sh, fb).unwrap();
                                let rhs = self.emit_coerce(vr, &vt, &field_ty);
                                let bin_op = &op[..op.len() - 1];
                                self.emit_binop(bin_op, cur, rhs, &field_ty).0
                            };
                            let ext = if bb > fb {
                                let z = self.fresh_reg("bfz");
                                writeln!(self.body, "  {} = zext i{} {} to i{}", z, fb, new_f, bb).unwrap();
                                z
                            } else {
                                new_f
                            };
                            let mask_f: u128 = if fb >= 128 { u128::MAX } else { (1u128 << fb) - 1 };
                            let bb_mask: u128 = if bb >= 128 { u128::MAX } else { (1u128 << bb) - 1 };
                            let shifted_mask: u128 = (mask_f << shift) & bb_mask;
                            let clear_mask: u128 = (!shifted_mask) & bb_mask;
                            let masked_val = self.fresh_reg("bfmv");
                            writeln!(self.body, "  {} = and i{} {}, {}", masked_val, bb, ext, mask_f).unwrap();
                            let placed = if shift > 0 {
                                let p = self.fresh_reg("bfpl");
                                writeln!(self.body, "  {} = shl i{} {}, {}", p, bb, masked_val, shift).unwrap();
                                p
                            } else {
                                masked_val
                            };
                            let cleared = self.fresh_reg("bfcl");
                            let merged = self.fresh_reg("bfmg");
                            writeln!(self.body, "  {} = and i{} {}, {}", cleared, bb, raw, clear_mask).unwrap();
                            writeln!(self.body, "  {} = or i{} {}, {}", merged, bb, cleared, placed).unwrap();
                            writeln!(self.body, "  store i{} {}, ptr {}, align 1", bb, merged, bptr).unwrap();
                            return false;
                        }
                    }
                }
                let (ptr, lty) = self.emit_lvalue_ptr(target);
                let (vr, vt) = self.emit_expr(value);
                let final_val = if *op == "=" {
                    if self.is_droppable_ty(&lty) {
                        if let Expr::Ident(tname) = target {
                            let mut entry_opt: Option<DropEntry> = None;
                            for scope in self.drop_scopes.iter().rev() {
                                if let Some(e) = scope.iter().rev().find(|e| e.name == *tname) {
                                    entry_opt = Some(e.clone());
                                    break;
                                }
                            }
                            if let Some(entry) = entry_opt {
                                self.emit_drop_entry(&entry);
                                writeln!(self.body, "  store i1 1, ptr {}, align 1", entry.flag_ptr).unwrap();
                            }
                        }
                        self.mark_moved(value);
                    }
                    self.emit_coerce(vr, &vt, &lty)
                } else {
                    let cur = self.fresh_reg("cur");
                    writeln!(self.body, "  {} = load {}, ptr {}", cur, lty.to_llvm(), ptr).unwrap();
                    let rhs = self.emit_coerce(vr, &vt, &lty);
                    let bin_op = &op[..op.len() - 1];
                    self.emit_binop(bin_op, cur, rhs, &lty).0
                };
                writeln!(self.body, "  store {} {}, ptr {}", lty.to_llvm(), final_val, ptr).unwrap();
                false
            }
            Stmt::Expr(e) => {
                self.emit_expr(e);
                false
            }
            Stmt::Unsafe(body) => self.emit_block(body),
            Stmt::If { cond, then_body, else_body } => {
                let (cr, ct) = self.emit_expr(cond);
                let cb = self.emit_coerce(cr, &ct, &TypeExpr::Bool);
                let tl = self.fresh_label("then");
                let el = self.fresh_label("else");
                let ml = self.fresh_label("merge");
                writeln!(self.body, "  br i1 {}, label %{}, label %{}", cb, tl, el).unwrap();

                writeln!(self.body, "{}:", tl).unwrap();
                let tt = self.emit_block(then_body);
                if !tt { writeln!(self.body, "  br label %{}", ml).unwrap(); }

                writeln!(self.body, "{}:", el).unwrap();
                let et = self.emit_block(else_body);
                if !et { writeln!(self.body, "  br label %{}", ml).unwrap(); }

                if !tt || !et {
                    writeln!(self.body, "{}:", ml).unwrap();
                    false
                } else {
                    true
                }
            }
            Stmt::While { cond, body } => {
                let cl = self.fresh_label("while.cond");
                let bl = self.fresh_label("while.body");
                let xl = self.fresh_label("while.exit");
                writeln!(self.body, "  br label %{}\n{}:", cl, cl).unwrap();
                let (cr, ct) = self.emit_expr(cond);
                let cb = self.emit_coerce(cr, &ct, &TypeExpr::Bool);
                writeln!(self.body, "  br i1 {}, label %{}, label %{}\n{}:", cb, bl, xl, bl).unwrap();
                let depth = self.drop_scopes.len();
                self.loop_stack.push((cl.clone(), xl.clone(), depth));
                let term = self.emit_block(body);
                self.loop_stack.pop();
                if !term { writeln!(self.body, "  br label %{}", cl).unwrap(); }
                writeln!(self.body, "{}:", xl).unwrap();
                false
            }
            Stmt::Loop { body } => {
                let bl = self.fresh_label("loop.body");
                let xl = self.fresh_label("loop.exit");
                writeln!(self.body, "  br label %{}\n{}:", bl, bl).unwrap();
                let depth = self.drop_scopes.len();
                self.loop_stack.push((bl.clone(), xl.clone(), depth));
                let term = self.emit_block(body);
                self.loop_stack.pop();
                if !term { writeln!(self.body, "  br label %{}", bl).unwrap(); }
                writeln!(self.body, "{}:", xl).unwrap();
                false
            }
            Stmt::For { var, start, end, body } => {
                let (sr, st) = self.emit_expr(start);
                let (er, et) = self.emit_expr(end);
                let iter_ty = if st.is_int() { st.clone() } else { TypeExpr::I64 };
                let s_val = self.emit_coerce(sr, &st, &iter_ty);
                let e_val = self.emit_coerce(er, &et, &iter_ty);
                let slot = self.fresh_reg(var);
                self.emit_alloca(&slot, &iter_ty.to_llvm(), 8);
                writeln!(self.body, "  store {} {}, ptr {}", iter_ty.to_llvm(), s_val, slot).unwrap();
                let prev = self.locals.insert(var.clone(), LocalVar { ptr_reg: slot.clone(), ty: iter_ty.clone(), is_ssa_val: false });

                let cl = self.fresh_label("for.cond");
                let bl = self.fresh_label("for.body");
                let sl = self.fresh_label("for.step");
                let xl = self.fresh_label("for.exit");
                writeln!(self.body, "  br label %{}\n{}:", cl, cl).unwrap();
                let cv = self.fresh_reg("fv");
                let cmp = self.fresh_reg("fc");
                let pred = if iter_ty.is_unsigned() { "ult" } else { "slt" };
                writeln!(self.body, "  {} = load {}, ptr {}\n  {} = icmp {} {} {}, {}\n  br i1 {}, label %{}, label %{}\n{}:",
                    cv, iter_ty.to_llvm(), slot, cmp, pred, iter_ty.to_llvm(), cv, e_val, cmp, bl, xl, bl).unwrap();
                let depth = self.drop_scopes.len();
                self.loop_stack.push((sl.clone(), xl.clone(), depth));
                let term = self.emit_block(body);
                self.loop_stack.pop();
                if !term { writeln!(self.body, "  br label %{}", sl).unwrap(); }
                let nv = self.fresh_reg("fnv");
                writeln!(self.body, "{}:\n  {} = add {} {}, 1\n  store {} {}, ptr {}\n  br label %{}\n{}:",
                    sl, nv, iter_ty.to_llvm(), cv, iter_ty.to_llvm(), nv, slot, cl, xl).unwrap();
                if let Some(p) = prev { self.locals.insert(var.clone(), p); } else { self.locals.remove(var); }
                false
            }
            Stmt::Match { expr, arms } => {
                self.emit_match(expr, arms, false).0
            }
            Stmt::Break => {
                if let Some((_, brk, ldepth)) = self.loop_stack.last().cloned() {
                    self.emit_drops_down_to(ldepth);
                    writeln!(self.body, "  br label %{}", brk).unwrap();
                }
                true
            }
            Stmt::Continue => {
                if let Some((cont, _, ldepth)) = self.loop_stack.last().cloned() {
                    self.emit_drops_down_to(ldepth);
                    writeln!(self.body, "  br label %{}", cont).unwrap();
                }
                true
            }
            Stmt::Return(Some(e)) => {
                let (vr, vt) = self.emit_expr(e);
                let target = self.cur_ret_ty.clone();
                if self.is_droppable_ty(&target) {
                    self.mark_moved(e);
                }
                self.emit_drops_down_to(0);
                if target == TypeExpr::Void {
                    writeln!(self.body, "  ret void").unwrap();
                } else {
                    let vc = self.emit_coerce(vr, &vt, &target);
                    let posts = self.cur_post_conds.clone();
                    if !posts.is_empty() {
                        for (res_name, post) in &posts {
                            let prev = if let Some(rn) = res_name {
                                let rslot = self.fresh_reg("post.res");
                                self.emit_alloca(&rslot, &target.to_llvm(), 8);
                                writeln!(self.body, "  store {} {}, ptr {}, align 8", target.to_llvm(), vc, rslot).unwrap();
                                self.locals.insert(rn.clone(), LocalVar { ptr_reg: rslot, ty: target.clone(), is_ssa_val: false })
                            } else {
                                None
                            };
                            self.emit_contract_check(post, "post", "E0602");
                            if let Some(rn) = res_name {
                                if let Some(p) = prev {
                                    self.locals.insert(rn.clone(), p);
                                } else {
                                    self.locals.remove(rn);
                                }
                            }
                        }
                    }
                    writeln!(self.body, "  ret {} {}", target.to_llvm(), vc).unwrap();
                }
                true
            }
            Stmt::Return(None) => {
                self.emit_drops_down_to(0);
                let target = self.cur_ret_ty.clone();
                if target == TypeExpr::Void {
                    writeln!(self.body, "  ret void").unwrap();
                } else {
                    writeln!(self.body, "  ret {} 0", target.to_llvm()).unwrap();
                }
                true
            }
        }
    }

    fn emit_binop(&mut self, op: &str, l: String, r: String, ty: &TypeExpr) -> (String, TypeExpr) {
        let dst = self.fresh_reg("bin");
        let lt = ty.to_llvm();
        if ty.is_float() {
            let fm_flag = if self.fp_contract_fast { " contract" } else { "" };
            match op {
                "+" => { writeln!(self.body, "  {} = fadd{} {} {}, {}", dst, fm_flag, lt, l, r).unwrap(); return (dst, ty.clone()); }
                "-" => { writeln!(self.body, "  {} = fsub{} {} {}, {}", dst, fm_flag, lt, l, r).unwrap(); return (dst, ty.clone()); }
                "*" | "@" => { writeln!(self.body, "  {} = fmul{} {} {}, {}", dst, fm_flag, lt, l, r).unwrap(); return (dst, ty.clone()); }
                "/" => { writeln!(self.body, "  {} = fdiv {} {}, {}", dst, lt, l, r).unwrap(); return (dst, ty.clone()); }
                "==" | "!=" | "<" | "<=" | ">" | ">=" => {
                    let pred = match op {
                        "==" => "oeq", "!=" => "one", "<" => "olt", "<=" => "ole", ">" => "ogt", ">=" => "oge", _ => unreachable!(),
                    };
                    writeln!(self.body, "  {} = fcmp {} {} {}, {}", dst, pred, lt, l, r).unwrap();
                    return (dst, TypeExpr::Bool);
                }
                _ => {}
            }
        }
        if self.check_ub && *ty == TypeExpr::I64 {
            let ovf_op = match op {
                "+" => Some("sadd"),
                "-" => Some("ssub"),
                "*" => Some("smul"),
                _ => None,
            };
            if let Some(opname) = ovf_op {
                self.uses_ovf_intrinsics.insert(opname);
                let pair = self.fresh_reg("ovf");
                let bit = self.fresh_reg("ovfb");
                writeln!(self.body, "  {} = call {{ i64, i1 }} @llvm.{}.with.overflow.i64(i64 {}, i64 {})", pair, opname, l, r).unwrap();
                writeln!(self.body, "  {} = extractvalue {{ i64, i1 }} {}, 0", dst, pair).unwrap();
                writeln!(self.body, "  {} = extractvalue {{ i64, i1 }} {}, 1", bit, pair).unwrap();
                self.emit_ub_trap(&bit, "E0706", "Signed i64 arithmetic overflow");
                return (dst, ty.clone());
            }
        }
        if matches!(ty, TypeExpr::I128 | TypeExpr::U128) && matches!(op, "/" | "%") {
            self.uses_i128_div = true;
            let helper = match (op, ty.is_unsigned()) {
                ("/", true) => "@__fef9_udiv_i128",
                ("/", false) => "@__fef9_sdiv_i128",
                ("%", true) => "@__fef9_urem_i128",
                _ => "@__fef9_srem_i128",
            };
            writeln!(self.body, "  {} = call i128 {}(i128 {}, i128 {})", dst, helper, l, r).unwrap();
            return (dst, ty.clone());
        }
        match op {
            "+" => { writeln!(self.body, "  {} = add {} {}, {}", dst, lt, l, r).unwrap(); (dst, ty.clone()) }
            "-" => { writeln!(self.body, "  {} = sub {} {}, {}", dst, lt, l, r).unwrap(); (dst, ty.clone()) }
            "*" | "@" => { writeln!(self.body, "  {} = mul {} {}, {}", dst, lt, l, r).unwrap(); (dst, ty.clone()) }
            "/" => {
                let instr = if ty.is_unsigned() { "udiv" } else { "sdiv" };
                writeln!(self.body, "  {} = {} {} {}, {}", dst, instr, lt, l, r).unwrap();
                (dst, ty.clone())
            }
            "%" => {
                let instr = if ty.is_unsigned() { "urem" } else { "srem" };
                writeln!(self.body, "  {} = {} {} {}, {}", dst, instr, lt, l, r).unwrap();
                (dst, ty.clone())
            }
            "&" => { writeln!(self.body, "  {} = and {} {}, {}", dst, lt, l, r).unwrap(); (dst, ty.clone()) }
            "|" => { writeln!(self.body, "  {} = or {} {}, {}", dst, lt, l, r).unwrap(); (dst, ty.clone()) }
            "^" => { writeln!(self.body, "  {} = xor {} {}, {}", dst, lt, l, r).unwrap(); (dst, ty.clone()) }
            "<<" => { writeln!(self.body, "  {} = shl {} {}, {}", dst, lt, l, r).unwrap(); (dst, ty.clone()) }
            ">>" => {
                let instr = if ty.is_unsigned() { "lshr" } else { "ashr" };
                writeln!(self.body, "  {} = {} {} {}, {}", dst, instr, lt, l, r).unwrap();
                (dst, ty.clone())
            }
            "==" | "!=" | "<" | "<=" | ">" | ">=" => {
                let pred = match (op, ty.is_unsigned()) {
                    ("==", _) => "eq",
                    ("!=", _) => "ne",
                    ("<", true) => "ult", ("<", false) => "slt",
                    ("<=", true) => "ule", ("<=", false) => "sle",
                    (">", true) => "ugt", (">", false) => "sgt",
                    (">=", true) => "uge", (">=", false) => "sge",
                    _ => unreachable!(),
                };
                writeln!(self.body, "  {} = icmp {} {} {}, {}", dst, pred, lt, l, r).unwrap();
                (dst, TypeExpr::Bool)
            }
            other => {
                self.record_ice(format!("Unsupported binary op: {}", other));
                ("0".into(), ty.clone())
            }
        }
    }

    fn emit_expr(&mut self, expr: &Expr) -> (String, TypeExpr) {
        match expr {
            Expr::Int(v) => (v.to_string(), TypeExpr::I64),
            Expr::Int128(v) => (v.to_string(), TypeExpr::I128),
            Expr::Float(v) => (format!("0x{:016X}", v.to_bits()), TypeExpr::F64),
            Expr::Float32(v) => (format!("0x{:016X}", (*v as f64).to_bits()), TypeExpr::F32),
            Expr::Bool(b) => (if *b { "1" } else { "0" }.into(), TypeExpr::Bool),
            Expr::Char(b) => (b.to_string(), TypeExpr::U8),
            Expr::Str(s) => {
                let (name, _len) = self.intern_string(s);
                (name, TypeExpr::Ptr(Box::new(TypeExpr::U8)))
            }
            Expr::Ident(name) => {
                if let Some(&cv) = self.consts.get(name) {
                    return (cv.to_string(), TypeExpr::I64);
                }
                if let Some(lv) = self.locals.get(name).cloned() {
                    if lv.is_ssa_val {
                        return (lv.ptr_reg, lv.ty);
                    }
                    let dst = self.fresh_reg("ld");
                    writeln!(self.body, "  {} = load {}, ptr {}", dst, lv.ty.to_llvm(), lv.ptr_reg).unwrap();
                    return (dst, lv.ty);
                }
                if let Some(gt) = self.globals.get(name).cloned() {
                    if matches!(gt, TypeExpr::Array { .. } | TypeExpr::Matrix { .. }) {
                        return (format!("@{}", name), gt);
                    }
                    let dst = self.fresh_reg("gld");
                    writeln!(self.body, "  {} = load {}, ptr @{}", dst, gt.to_llvm(), name).unwrap();
                    return (dst, gt);
                }
                if self.fn_sigs.contains_key(name) {
                    return (format!("@{}", name), TypeExpr::Ptr(Box::new(TypeExpr::U8)));
                }
                self.record_ice(format!("Undefined variable `{}` in `{}`", name, self.cur_fn_name));
                ("0".into(), TypeExpr::I64)
            }
            Expr::Path { base, member } => {
                let key = format!("{}::{}", base, member);
                let v = self.enums.get(&key).copied().unwrap_or(0);
                (v.to_string(), TypeExpr::I64)
            }
            Expr::Unary { op, operand } => match *op {
                "-" => {
                    let (r, t) = self.emit_expr(operand);
                    let d = self.fresh_reg("neg");
                    if t.is_float() {
                        writeln!(self.body, "  {} = fneg {} {}", d, t.to_llvm(), r).unwrap();
                    } else {
                        writeln!(self.body, "  {} = sub {} 0, {}", d, t.to_llvm(), r).unwrap();
                    }
                    (d, t)
                }
                "!" | "~" => {
                    let (r, t) = self.emit_expr(operand);
                    let d = self.fresh_reg("not");
                    writeln!(self.body, "  {} = xor {} {}, -1", d, t.to_llvm(), r).unwrap();
                    (d, t)
                }
                "&" | "&mut" => {
                    if matches!(operand.as_ref(), Expr::Slice { .. }) {
                        return self.emit_expr(operand);
                    }
                    let (p, inner) = self.emit_lvalue_ptr(operand);
                    (p, TypeExpr::Ptr(Box::new(inner)))
                }
                "*" => {
                    let (p, pt) = self.emit_expr(operand);
                    let inner = match pt { TypeExpr::Ptr(i) => *i, _ => TypeExpr::U64 };
                    let d = self.fresh_reg("deref");
                    writeln!(self.body, "  {} = load {}, ptr {}", d, inner.to_llvm(), p).unwrap();
                    (d, inner)
                }
                _ => {
                    self.record_ice(format!("Unsupported unary op {}", op));
                    ("0".into(), TypeExpr::I64)
                }
            },
            Expr::Cast { expr, ty } => {
                let (r, ft) = self.emit_expr(expr);
                let c = self.emit_coerce(r, &ft, ty);
                (c, ty.clone())
            }
            Expr::Try(inner) => self.emit_try_expr(inner),
            Expr::Await(inner) => self.emit_expr(inner),
            Expr::Binary { op: "&&", lhs, rhs } => {
                let slot = self.fresh_reg("and");
                self.emit_alloca(&slot, "i1", 1);
                let (lr, lt) = self.emit_expr(lhs);
                let lb = self.emit_coerce(lr, &lt, &TypeExpr::Bool);
                let rhs_lbl = self.fresh_label("and.rhs");
                let false_lbl = self.fresh_label("and.false");
                let end_lbl = self.fresh_label("and.end");
                writeln!(self.body, "  br i1 {}, label %{}, label %{}\n{}:", lb, rhs_lbl, false_lbl, rhs_lbl).unwrap();
                let (rr, rt) = self.emit_expr(rhs);
                let rb = self.emit_coerce(rr, &rt, &TypeExpr::Bool);
                writeln!(self.body, "  store i1 {}, ptr {}\n  br label %{}\n{}:\n  store i1 0, ptr {}\n  br label %{}\n{}:", rb, slot, end_lbl, false_lbl, slot, end_lbl, end_lbl).unwrap();
                let res = self.fresh_reg("and.res");
                writeln!(self.body, "  {} = load i1, ptr {}", res, slot).unwrap();
                (res, TypeExpr::Bool)
            }
            Expr::Binary { op: "||", lhs, rhs } => {
                let slot = self.fresh_reg("or");
                self.emit_alloca(&slot, "i1", 1);
                let (lr, lt) = self.emit_expr(lhs);
                let lb = self.emit_coerce(lr, &lt, &TypeExpr::Bool);
                let true_lbl = self.fresh_label("or.true");
                let rhs_lbl = self.fresh_label("or.rhs");
                let end_lbl = self.fresh_label("or.end");
                writeln!(self.body, "  br i1 {}, label %{}, label %{}\n{}:\n  store i1 1, ptr {}\n  br label %{}\n{}:", lb, true_lbl, rhs_lbl, true_lbl, slot, end_lbl, rhs_lbl).unwrap();
                let (rr, rt) = self.emit_expr(rhs);
                let rb = self.emit_coerce(rr, &rt, &TypeExpr::Bool);
                writeln!(self.body, "  store i1 {}, ptr {}\n  br label %{}\n{}:", rb, slot, end_lbl, end_lbl).unwrap();
                let res = self.fresh_reg("or.res");
                writeln!(self.body, "  {} = load i1, ptr {}", res, slot).unwrap();
                (res, TypeExpr::Bool)
            }
            Expr::Binary { op: "@", lhs, rhs } => {
                if let Some(res) = self.try_emit_matrix_mul(lhs, rhs) {
                    return res;
                }
                let (lr, lt) = self.emit_expr(lhs);
                let (rr, rt) = self.emit_expr(rhs);
                let common = common_arith_type(&lt, &rt);
                let lc = self.emit_coerce(lr, &lt, &common);
                let rc = self.emit_coerce(rr, &rt, &common);
                self.emit_binop("*", lc, rc, &common)
            }
            Expr::Binary { op, lhs, rhs } => {
                let (lr, lt) = self.emit_expr(lhs);
                let (rr, rt) = self.emit_expr(rhs);
                let common = common_arith_type(&lt, &rt);
                let lc = self.emit_coerce(lr, &lt, &common);
                let rc = self.emit_coerce(rr, &rt, &common);
                self.emit_binop(op, lc, rc, &common)
            }
            Expr::Field { base, field } => {
                // Bit-packed struct field read
                if let Some((bptr, sname)) = self.try_resolve_bitpacked_base(base) {
                    if let Some(layout) = self.packed_layouts.get(&sname).cloned() {
                        if let Some(cf) = layout.fields.iter().find(|f| f.name == *field).cloned() {
                            let bb = (layout.total_bytes * 8).max(8);
                            let fb = cf.ty.bit_width();
                            let shift = cf.bit_offset;
                            let raw = self.fresh_reg("bfraw");
                            writeln!(self.body, "  {} = load i{}, ptr {}, align 1", raw, bb, bptr).unwrap();
                            let sh = if shift > 0 {
                                let t = self.fresh_reg("bfsh");
                                writeln!(self.body, "  {} = lshr i{} {}, {}", t, bb, raw, shift).unwrap();
                                t
                            } else {
                                raw
                            };
                            let val = self.fresh_reg("bfval");
                            writeln!(self.body, "  {} = trunc i{} {} to i{}", val, bb, sh, fb).unwrap();
                            let ret_ty = TypeExpr::BitInt {
                                bits: fb as u16,
                                signed: matches!(cf.ty, FieldType::Int { signed: true, .. }),
                            };
                            return (val, ret_ty);
                        }
                    }
                }
                // Slice / &str `.len` and `.ptr` projections
                if matches!(field.as_str(), "len" | "ptr") {
                    let (bv, bt) = self.emit_expr(base);
                    if let TypeExpr::Slice { elem, .. } = bt {
                        let d = self.fresh_reg(field);
                        if field == "len" {
                            writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 1", d, bv).unwrap();
                            return (d, TypeExpr::I64);
                        } else {
                            writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 0", d, bv).unwrap();
                            return (d, TypeExpr::Ptr(elem));
                        }
                    }
                    if bt == TypeExpr::StrSlice {
                        let d = self.fresh_reg(field);
                        if field == "len" {
                            writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 1", d, bv).unwrap();
                            return (d, TypeExpr::I64);
                        } else {
                            writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 0", d, bv).unwrap();
                            return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
                        }
                    }
                }
                let (fptr, fty) = self.emit_lvalue_ptr(&Expr::Field { base: base.clone(), field: field.clone() });
                let d = self.fresh_reg("fv");
                writeln!(self.body, "  {} = load {}, ptr {}", d, fty.to_llvm(), fptr).unwrap();
                (d, fty)
            }
            Expr::Index { base, index } => {
                let (eptr, ety) = self.emit_lvalue_ptr(&Expr::Index { base: base.clone(), index: index.clone() });
                let d = self.fresh_reg("ev");
                writeln!(self.body, "  {} = load {}, ptr {}", d, ety.to_llvm(), eptr).unwrap();
                (d, ety)
            }
            Expr::Slice { base, start, end } => {
                self.emit_slice_expr(base, start.as_deref(), end.as_deref())
            }
            Expr::MultiIndex { base, row, col } => {
                let (mptr, mty) = self.emit_lvalue_ptr(&Expr::MultiIndex {
                    base: base.clone(),
                    row: row.clone(),
                    col: col.clone(),
                });
                let d = self.fresh_reg("mv");
                writeln!(self.body, "  {} = load {}, ptr {}", d, mty.to_llvm(), mptr).unwrap();
                (d, mty)
            }
            Expr::StructLit { name, fields, .. } => {
                if let Some(layout) = self.packed_layouts.get(name).cloned() {
                    let bb = (layout.total_bytes * 8).max(8);
                    let mut acc = "0".to_string();
                    for (fname, fexpr) in fields {
                        let Some(cf) = layout.fields.iter().find(|f| f.name == *fname) else {
                            self.record_ice(format!("Unknown field `{}` on bit-packed struct `{}`", fname, name));
                            continue;
                        };
                        let fb = cf.ty.bit_width();
                        let field_ty = TypeExpr::BitInt {
                            bits: fb as u16,
                            signed: matches!(cf.ty, FieldType::Int { signed: true, .. }),
                        };
                        let (vr, vt) = self.emit_expr(fexpr);
                        let vc = self.emit_coerce(vr, &vt, &field_ty);
                        let ext = if bb > fb {
                            let z = self.fresh_reg("bfz");
                            writeln!(self.body, "  {} = zext i{} {} to i{}", z, fb, vc, bb).unwrap();
                            z
                        } else {
                            vc
                        };
                        let mask_f: u128 = if fb >= 128 { u128::MAX } else { (1u128 << fb) - 1 };
                        let mv = self.fresh_reg("bfm");
                        writeln!(self.body, "  {} = and i{} {}, {}", mv, bb, ext, mask_f).unwrap();
                        let placed = if cf.bit_offset > 0 {
                            let p = self.fresh_reg("bfshl");
                            writeln!(self.body, "  {} = shl i{} {}, {}", p, bb, mv, cf.bit_offset).unwrap();
                            p
                        } else {
                            mv
                        };
                        let nxt = self.fresh_reg("bfor");
                        writeln!(self.body, "  {} = or i{} {}, {}", nxt, bb, acc, placed).unwrap();
                        acc = nxt;
                    }
                    let tmp = self.fresh_reg("bfslot");
                    let st_llvm = format!("%struct.{}", name);
                    self.emit_alloca(&tmp, &st_llvm, 1);
                    writeln!(self.body, "  store i{} {}, ptr {}, align 1", bb, acc, tmp).unwrap();
                    let loaded = self.fresh_reg("bfagg");
                    writeln!(self.body, "  {} = load {}, ptr {}, align 1", loaded, st_llvm, tmp).unwrap();
                    return (loaded, TypeExpr::Named(name.clone()));
                }
                let Some(sdecl) = self.structs.get(name).cloned() else {
                    self.record_ice(format!("Unknown struct `{}`", name));
                    return ("0".into(), TypeExpr::I64);
                };
                let mut agg = "undef".to_string();
                let st_llvm = format!("%struct.{}", name);
                for (fname, fexpr) in fields {
                    let Some((idx, fdecl)) = sdecl
                        .fields
                        .iter()
                        .enumerate()
                        .find(|(_, f)| f.name == *fname)
                    else {
                        self.record_ice(format!("Unknown field `{}` on struct `{}`", fname, name));
                        continue;
                    };
                    let (vr, vt) = self.emit_expr(fexpr);
                    if self.is_droppable_ty(&fdecl.ty) {
                        self.mark_moved(fexpr);
                    }
                    let vc = self.emit_coerce(vr, &vt, &fdecl.ty);
                    let next = self.fresh_reg("ins");
                    writeln!(self.body, "  {} = insertvalue {} {}, {} {}, {}", next, st_llvm, agg, fdecl.ty.to_llvm(), vc, idx).unwrap();
                    agg = next;
                }
                (agg, TypeExpr::Named(name.clone()))
            }
            Expr::MethodCall { receiver, method, args } => {
                // Arena inline bump allocation!
                if let Expr::Ident(aname) = receiver.as_ref() {
                    if let Some(arena) = self.arenas.get(aname).cloned() {
                        if method == "reset" {
                            writeln!(self.body, "  store i64 0, ptr {}, align 8", arena.cursor_ptr).unwrap();
                            return ("0".into(), TypeExpr::Void);
                        }
                        if method == "alloc" {
                            if args.is_empty() {
                                self.record_ice("arena.alloc requires 1 size argument".into());
                                return ("null".into(), TypeExpr::Ptr(Box::new(TypeExpr::U8)));
                            }
                            let (sz_r, sz_t) = self.emit_expr(&args[0].1);
                            let sz = self.emit_coerce(sz_r, &sz_t, &TypeExpr::I64);
                            let align_val = if args.len() > 1 { self.eval_const_int(&args[1].1).max(1) } else { 16 };
                            let mask = align_val - 1;
                            let inv = !(mask as u64);
                            let cur = self.fresh_reg("acur");
                            let pad = self.fresh_reg("apad");
                            let aligned = self.fresh_reg("aal");
                            let next = self.fresh_reg("anxt");
                            let ovf = self.fresh_reg("aovf");
                            let safe_al = self.fresh_reg("asal");
                            let safe_nx = self.fresh_reg("asnx");
                            let out = self.fresh_reg("aout");
                            writeln!(self.body, "  {} = load i64, ptr {}, align 8", cur, arena.cursor_ptr).unwrap();
                            writeln!(self.body, "  {} = add i64 {}, {}", pad, cur, mask).unwrap();
                            writeln!(self.body, "  {} = and i64 {}, {}", aligned, pad, inv as i64).unwrap();
                            writeln!(self.body, "  {} = add i64 {}, {}", next, aligned, sz).unwrap();
                            writeln!(self.body, "  {} = icmp ugt i64 {}, {}", ovf, next, arena.cap_reg).unwrap();
                            if self.check_ub {
                                self.emit_ub_trap(&ovf, "E0702", "Scoped arena capacity overflow");
                            }
                            writeln!(self.body, "  {} = select i1 {}, i64 0, i64 {}", safe_al, ovf, aligned).unwrap();
                            writeln!(self.body, "  {} = add i64 {}, {}", safe_nx, safe_al, sz).unwrap();
                            writeln!(self.body, "  store i64 {}, ptr {}, align 8", safe_nx, arena.cursor_ptr).unwrap();
                            writeln!(self.body, "  {} = getelementptr inbounds i8, ptr {}, i64 {}", out, arena.base_reg, safe_al).unwrap();
                            return (out, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
                        }
                    }
                }
                // Regular struct/enum impl method call (supports both lvalue and rvalue receivers like `v.pop().unwrap_or(0)`)
                let is_lvalue = matches!(
                    receiver.as_ref(),
                    Expr::Ident(_) | Expr::Field { .. } | Expr::Index { .. } | Expr::Unary { op: "*", .. }
                );
                let (rptr, rty) = if is_lvalue {
                    self.emit_lvalue_ptr(receiver)
                } else {
                    let (rv, rt) = self.emit_expr(receiver);
                    match &rt {
                        TypeExpr::Ptr(_) => (rv, rt),
                        _ => {
                            let tmp = self.fresh_reg("recv_tmp");
                            let ll = rt.to_llvm();
                            writeln!(self.body, "  {} = alloca {}", tmp, ll).unwrap();
                            writeln!(self.body, "  store {} {}, ptr {}", ll, rv, tmp).unwrap();
                            (tmp, rt)
                        }
                    }
                };
                let (self_arg, sname) = match rty {
                    TypeExpr::Named(n) => (rptr, n),
                    TypeExpr::Ptr(inner) => match *inner {
                        TypeExpr::Named(n) => {
                            if is_lvalue {
                                let lp = self.fresh_reg("recv");
                                writeln!(self.body, "  {} = load ptr, ptr {}, align 8", lp, rptr).unwrap();
                                (lp, n)
                            } else {
                                (rptr, n)
                            }
                        }
                        other => {
                            self.record_ice(format!("Method call `{}` on ptr to {:?}", method, other));
                            return ("0".into(), TypeExpr::I64);
                        }
                    },
                    other => {
                        self.record_ice(format!("Method call `{}` on {:?}", method, other));
                        return ("0".into(), TypeExpr::I64);
                    }
                };
                let mangled = format!("{}__{}", sname, method);
                let sig = self.fn_sigs.get(&mangled).cloned();
                let mut arg_strs = vec![format!("ptr {}", self_arg)];
                for (i, (_lbl, a)) in args.iter().enumerate() {
                    let (ar, at) = self.emit_expr(a);
                    if let Some(ref s) = sig {
                        if i + 1 < s.params.len() {
                            let pt = &s.params[i + 1].1;
                            if self.is_droppable_ty(pt) {
                                self.mark_moved(a);
                            }
                            let ac = self.emit_coerce(ar, &at, pt);
                            arg_strs.push(format!("{} {}", pt.to_llvm(), ac));
                            continue;
                        }
                    }
                    arg_strs.push(format!("{} {}", at.to_llvm(), ar));
                }
                let ret_ty = sig.map(|s| s.ret_type).unwrap_or(TypeExpr::I64);
                if ret_ty == TypeExpr::Void {
                    writeln!(self.body, "  call void @{}({})", mangled, arg_strs.join(", ")).unwrap();
                    ("0".into(), TypeExpr::Void)
                } else {
                    let dst = self.fresh_reg("mcall");
                    writeln!(self.body, "  {} = call {} @{}({})", dst, ret_ty.to_llvm(), mangled, arg_strs.join(", ")).unwrap();
                    (dst, ret_ty)
                }
            }
            Expr::Call { callee, args, .. } => self.emit_call(callee, args),
            Expr::EnumLit { enum_name, variant, tuple_args, struct_fields, .. } => {
                self.emit_enum_lit(enum_name.as_deref(), variant, tuple_args, struct_fields)
            }
            Expr::Match { expr, arms } => {
                let (_, res) = self.emit_match(expr, arms, true);
                res.unwrap_or_else(|| ("0".into(), TypeExpr::I64))
            }
            Expr::Closure { .. } => {
                self.record_ice("Unlowered closure reached codegen".into());
                ("0".into(), TypeExpr::Ptr(Box::new(TypeExpr::U8)))
            }
            Expr::ArrayLit(_) | Expr::ArrayRepeat { .. } => {
                ("zeroinitializer".into(), TypeExpr::I64)
            }
            Expr::SizeOf(ty) => {
                let gep = self.fresh_reg("szp");
                let dst = self.fresh_reg("sz");
                writeln!(self.body, "  {} = getelementptr {}, ptr null, i64 1", gep, ty.to_llvm()).unwrap();
                writeln!(self.body, "  {} = ptrtoint ptr {} to i64", dst, gep).unwrap();
                (dst, TypeExpr::I64)
            }
        }
    }

    fn emit_call(&mut self, callee: &str, args: &[(Option<String>, Expr)]) -> (String, TypeExpr) {
        let need_args = |this: &mut Self, n: usize| -> bool {
            if args.len() < n {
                this.record_ice(format!("Builtin `{}` requires {} arg(s), got {}", callee, n, args.len()));
                false
            } else {
                true
            }
        };
        let arity_req = match callee {
            "rsqrt" | "sqrt" | "fabs" | "floor" | "ceil" | "sin" | "cos" | "exp" | "log"
            | "sqrt_f32" | "fabs_f32" | "floor_f32" | "ceil_f32" | "sin_f32" | "cos_f32" | "exp_f32" | "log_f32"
            | "alloc_uninit" | "alloc_bytes" | "free_bytes" | "file_size"
            | "mmio_read32" | "mmio_read8" | "mem_read64" | "mem_read32" | "mem_read16" | "mem_read8"
            | "ptr_to_u64" | "u64_to_ptr"
            | "print_i64" | "print_u64" | "print_hex" | "print_i128" | "print_u128"
            | "print_f64" | "print_f32" | "print_str" | "println_str" | "print_str_slice" | "println_str_slice"
            | "cstr_len" => 1,
            "pow" | "min_f64" | "max_f64" | "pow_f32" | "min_f32" | "max_f32"
            | "file_read_all" | "mmio_write32" | "mmio_write8"
            | "mem_write64" | "mem_write32" | "mem_write16" | "mem_write8"
            | "ptr_read_u8" | "ptr_read_u32" | "ptr_read_u64" | "ptr_read_f32" | "ptr_read_f64"
            | "ptr_add" | "print_f64_fixed" | "print_f32_fixed"
            | "realloc_bytes" | "str_slice_from_raw" => 2,
            "fma" | "fma_f32" | "checked_add_i64" | "file_write_all"
            | "ptr_write_u8" | "ptr_write_u32" | "ptr_write_u64" | "ptr_write_f32" | "ptr_write_f64"
            | "memcpy_bytes" | "memcmp_bytes" => 3,
            "matmul_f64" | "matmul_f64_colmajor" | "matmul_f32" => 4,
            _ => 0,
        };
        if arity_req > 0 && !need_args(self, arity_req) {
            return ("0".into(), TypeExpr::I64);
        }
        match callee {
            "cpu_dispatch_tier" => {
                self.uses_cpu_dispatch = true;
                let t = self.fresh_reg("ctier");
                writeln!(self.body, "  {} = call i32 @__fef9_cpu_tier()", t).unwrap();
                return (t, TypeExpr::I32);
            }
            "matmul_f64" | "matmul_f64_colmajor" | "matmul_f32" => {
                if !need_args(self, 4) { return ("0".into(), TypeExpr::Void); }
                let (ar, _) = self.emit_expr(&args[0].1);
                let (br, _) = self.emit_expr(&args[1].1);
                let (or, _) = self.emit_expr(&args[2].1);
                let (nr, nt) = self.emit_expr(&args[3].1);
                let n = self.emit_coerce(nr, &nt, &TypeExpr::I64);
                if callee == "matmul_f32" {
                    self.uses_fmuladd_f32 = true;
                    writeln!(self.body, "  call void @__fef9_matmul_f32_simd(ptr {}, ptr {}, ptr {}, i64 {})", ar, br, or, n).unwrap();
                } else if callee == "matmul_f64" {
                    self.uses_fmuladd = true;
                    // Swap a/b because @__fef9_matmul_f64_simd is column-major: (B^T * A^T) = (A * B)^T
                    writeln!(self.body, "  call void @__fef9_matmul_f64_simd(ptr {}, ptr {}, ptr {}, i64 {})", br, ar, or, n).unwrap();
                } else {
                    self.uses_fmuladd = true;
                    writeln!(self.body, "  call void @__fef9_matmul_f64_simd(ptr {}, ptr {}, ptr {}, i64 {})", ar, br, or, n).unwrap();
                }
                return ("0".into(), TypeExpr::Void);
            }
            "sqrt_f32" | "fabs_f32" | "floor_f32" | "ceil_f32" | "sin_f32" | "cos_f32" | "exp_f32" | "log_f32" => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::F32); }
                let iname: &'static str = match callee {
                    "sqrt_f32" => "sqrt",
                    "fabs_f32" => "fabs",
                    "floor_f32" => "floor",
                    "ceil_f32" => "ceil",
                    "sin_f32" => "sin",
                    "cos_f32" => "cos",
                    "exp_f32" => "exp",
                    _ => "log",
                };
                self.uses_math_f32_intrinsics.insert(iname);
                let (xr, xt) = self.emit_expr(&args[0].1);
                let x = self.emit_coerce(xr, &xt, &TypeExpr::F32);
                let d = self.fresh_reg(iname);
                writeln!(self.body, "  {} = call float @llvm.{}.f32(float {})", d, iname, x).unwrap();
                return (d, TypeExpr::F32);
            }
            "pow_f32" | "min_f32" | "max_f32" => {
                if !need_args(self, 2) { return ("0".into(), TypeExpr::F32); }
                let iname: &'static str = match callee {
                    "pow_f32" => "pow",
                    "min_f32" => "minnum",
                    _ => "maxnum",
                };
                self.uses_math_f32_intrinsics.insert(iname);
                let (ar, at) = self.emit_expr(&args[0].1);
                let (br, bt) = self.emit_expr(&args[1].1);
                let a = self.emit_coerce(ar, &at, &TypeExpr::F32);
                let b = self.emit_coerce(br, &bt, &TypeExpr::F32);
                let d = self.fresh_reg(iname);
                writeln!(self.body, "  {} = call float @llvm.{}.f32(float {}, float {})", d, iname, a, b).unwrap();
                return (d, TypeExpr::F32);
            }
            "fma_f32" => {
                if !need_args(self, 3) { return ("0".into(), TypeExpr::F32); }
                self.uses_math_f32_intrinsics.insert("fma");
                let (ar, at) = self.emit_expr(&args[0].1);
                let (br, bt) = self.emit_expr(&args[1].1);
                let (cr, ct) = self.emit_expr(&args[2].1);
                let a = self.emit_coerce(ar, &at, &TypeExpr::F32);
                let b = self.emit_coerce(br, &bt, &TypeExpr::F32);
                let c = self.emit_coerce(cr, &ct, &TypeExpr::F32);
                let d = self.fresh_reg("fma32");
                writeln!(self.body, "  {} = call float @llvm.fma.f32(float {}, float {}, float {})", d, a, b, c).unwrap();
                return (d, TypeExpr::F32);
            }
            "rsqrt" => {
                self.uses_rsqrt = true;
                if !self.target_triple.starts_with("x86_64") {
                    self.uses_math_intrinsics.insert("sqrt");
                }
                let (xr, xt) = self.emit_expr(&args[0].1);
                let x = self.emit_coerce(xr, &xt, &TypeExpr::F64);
                let d = self.fresh_reg("rsqrt");
                writeln!(self.body, "  {} = call double @__fef9_rsqrt_f64(double {})", d, x).unwrap();
                return (d, TypeExpr::F64);
            }
            "sqrt" | "fabs" | "floor" | "ceil" | "sin" | "cos" | "exp" | "log" => {
                let iname: &'static str = match callee {
                    "sqrt" => "sqrt",
                    "fabs" => "fabs",
                    "floor" => "floor",
                    "ceil" => "ceil",
                    "sin" => "sin",
                    "cos" => "cos",
                    "exp" => "exp",
                    _ => "log",
                };
                self.uses_math_intrinsics.insert(iname);
                let (xr, xt) = self.emit_expr(&args[0].1);
                let x = self.emit_coerce(xr, &xt, &TypeExpr::F64);
                let d = self.fresh_reg(iname);
                writeln!(self.body, "  {} = call double @llvm.{}.f64(double {})", d, iname, x).unwrap();
                return (d, TypeExpr::F64);
            }
            "pow" | "min_f64" | "max_f64" => {
                let iname: &'static str = match callee {
                    "pow" => "pow",
                    "min_f64" => "minnum",
                    _ => "maxnum",
                };
                self.uses_math_intrinsics.insert(iname);
                let (ar, at) = self.emit_expr(&args[0].1);
                let (br, bt) = self.emit_expr(&args[1].1);
                let a = self.emit_coerce(ar, &at, &TypeExpr::F64);
                let b = self.emit_coerce(br, &bt, &TypeExpr::F64);
                let d = self.fresh_reg(iname);
                writeln!(self.body, "  {} = call double @llvm.{}.f64(double {}, double {})", d, iname, a, b).unwrap();
                return (d, TypeExpr::F64);
            }
            "fma" => {
                self.uses_math_intrinsics.insert("fma");
                let (ar, at) = self.emit_expr(&args[0].1);
                let (br, bt) = self.emit_expr(&args[1].1);
                let (cr, ct) = self.emit_expr(&args[2].1);
                let a = self.emit_coerce(ar, &at, &TypeExpr::F64);
                let b = self.emit_coerce(br, &bt, &TypeExpr::F64);
                let c = self.emit_coerce(cr, &ct, &TypeExpr::F64);
                let d = self.fresh_reg("fma");
                writeln!(self.body, "  {} = call double @llvm.fma.f64(double {}, double {}, double {})", d, a, b, c).unwrap();
                return (d, TypeExpr::F64);
            }
            "atomic_load_i64" => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::I64); }
                let (pr, _) = self.emit_expr(&args[0].1);
                let d = self.fresh_reg("aload");
                writeln!(self.body, "  {} = load atomic i64, ptr {} seq_cst, align 8", d, pr).unwrap();
                return (d, TypeExpr::I64);
            }
            "atomic_store_i64" => {
                if !need_args(self, 2) { return ("0".into(), TypeExpr::Void); }
                let (pr, _) = self.emit_expr(&args[0].1);
                let (vr, vt) = self.emit_expr(&args[1].1);
                let v = self.emit_coerce(vr, &vt, &TypeExpr::I64);
                writeln!(self.body, "  store atomic i64 {}, ptr {} seq_cst, align 8", v, pr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "atomic_add_i64" | "atomic_sub_i64" | "atomic_xchg_i64" => {
                if !need_args(self, 2) { return ("0".into(), TypeExpr::I64); }
                let op = match callee {
                    "atomic_add_i64" => "add",
                    "atomic_sub_i64" => "sub",
                    _ => "xchg",
                };
                let (pr, _) = self.emit_expr(&args[0].1);
                let (vr, vt) = self.emit_expr(&args[1].1);
                let v = self.emit_coerce(vr, &vt, &TypeExpr::I64);
                let d = self.fresh_reg("armw");
                writeln!(self.body, "  {} = atomicrmw {} ptr {}, i64 {} seq_cst, align 8", d, op, pr, v).unwrap();
                return (d, TypeExpr::I64);
            }
            "atomic_cas_i64" => {
                if !need_args(self, 3) { return ("0".into(), TypeExpr::Bool); }
                let (pr, _) = self.emit_expr(&args[0].1);
                let (er, et) = self.emit_expr(&args[1].1);
                let (dr, dt) = self.emit_expr(&args[2].1);
                let ev = self.emit_coerce(er, &et, &TypeExpr::I64);
                let dv = self.emit_coerce(dr, &dt, &TypeExpr::I64);
                let pair = self.fresh_reg("cas");
                let ok = self.fresh_reg("casok");
                writeln!(self.body, "  {} = cmpxchg ptr {}, i64 {}, i64 {} seq_cst seq_cst, align 8", pair, pr, ev, dv).unwrap();
                writeln!(self.body, "  {} = extractvalue {{ i64, i1 }} {}, 1", ok, pair).unwrap();
                return (ok, TypeExpr::Bool);
            }
            "atomic_fence" => {
                writeln!(self.body, "  fence seq_cst").unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "thread_spawn" if self.mode == CompileMode::Managed => {
                if !need_args(self, 2) { return ("null".into(), TypeExpr::Ptr(Box::new(TypeExpr::U8))); }
                self.uses_concurrency = true;
                let (fr, _) = self.emit_expr(&args[0].1);
                let (ar, at) = self.emit_expr(&args[1].1);
                let av = self.emit_coerce(ar, &at, &TypeExpr::I64);
                let d = self.fresh_reg("th");
                writeln!(self.body, "  {} = call ptr @__fef9_thread_spawn(ptr {}, i64 {})", d, fr, av).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "thread_join" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::I64); }
                self.uses_concurrency = true;
                let (hr, _) = self.emit_expr(&args[0].1);
                let d = self.fresh_reg("tjoin");
                writeln!(self.body, "  {} = call i64 @__fef9_thread_join(ptr {})", d, hr).unwrap();
                return (d, TypeExpr::I64);
            }
            "thread_sleep_ms" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_concurrency = true;
                let (mr, mt) = self.emit_expr(&args[0].1);
                let mv = self.emit_coerce(mr, &mt, &TypeExpr::I64);
                writeln!(self.body, "  call void @__fef9_thread_sleep_ms(i64 {})", mv).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "thread_yield" if self.mode == CompileMode::Managed => {
                self.uses_concurrency = true;
                writeln!(self.body, "  call void @__fef9_thread_yield()").unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "mutex_new" if self.mode == CompileMode::Managed => {
                self.uses_concurrency = true;
                let d = self.fresh_reg("mtx");
                writeln!(self.body, "  {} = call ptr @__fef9_mutex_new()", d).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "mutex_lock" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_concurrency = true;
                let (mr, _) = self.emit_expr(&args[0].1);
                writeln!(self.body, "  call void @__fef9_mutex_lock(ptr {})", mr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "mutex_unlock" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_concurrency = true;
                let (mr, _) = self.emit_expr(&args[0].1);
                writeln!(self.body, "  call void @__fef9_mutex_unlock(ptr {})", mr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "mutex_free" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_concurrency = true;
                let (mr, _) = self.emit_expr(&args[0].1);
                writeln!(self.body, "  call void @__fef9_mutex_free(ptr {})", mr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "rwlock_new" if self.mode == CompileMode::Managed => {
                self.uses_concurrency = true;
                let d = self.fresh_reg("rwl");
                writeln!(self.body, "  {} = call ptr @__fef9_rwlock_new()", d).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "rwlock_read_lock" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_concurrency = true;
                let (mr, _) = self.emit_expr(&args[0].1);
                writeln!(self.body, "  call void @__fef9_rwlock_read_lock(ptr {})", mr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "rwlock_read_unlock" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_concurrency = true;
                let (mr, _) = self.emit_expr(&args[0].1);
                writeln!(self.body, "  call void @__fef9_rwlock_read_unlock(ptr {})", mr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "rwlock_write_lock" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_concurrency = true;
                let (mr, _) = self.emit_expr(&args[0].1);
                writeln!(self.body, "  call void @__fef9_rwlock_write_lock(ptr {})", mr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "rwlock_write_unlock" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_concurrency = true;
                let (mr, _) = self.emit_expr(&args[0].1);
                writeln!(self.body, "  call void @__fef9_rwlock_write_unlock(ptr {})", mr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "rwlock_free" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_concurrency = true;
                let (mr, _) = self.emit_expr(&args[0].1);
                writeln!(self.body, "  call void @__fef9_rwlock_free(ptr {})", mr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "checked_add_i64" => {
                self.uses_ovf_intrinsics.insert("sadd");
                let (ar, at) = self.emit_expr(&args[0].1);
                let (br, bt) = self.emit_expr(&args[1].1);
                let (op, _) = self.emit_expr(&args[2].1);
                let a = self.emit_coerce(ar, &at, &TypeExpr::I64);
                let b = self.emit_coerce(br, &bt, &TypeExpr::I64);
                let pair = self.fresh_reg("cadd");
                let val = self.fresh_reg("cval");
                let ovf = self.fresh_reg("covf");
                let ovf32 = self.fresh_reg("covf32");
                writeln!(self.body, "  {} = call {{ i64, i1 }} @llvm.sadd.with.overflow.i64(i64 {}, i64 {})", pair, a, b).unwrap();
                writeln!(self.body, "  {} = extractvalue {{ i64, i1 }} {}, 0", val, pair).unwrap();
                writeln!(self.body, "  {} = extractvalue {{ i64, i1 }} {}, 1", ovf, pair).unwrap();
                writeln!(self.body, "  {} = zext i1 {} to i32", ovf32, ovf).unwrap();
                writeln!(self.body, "  store i32 {}, ptr {}, align 4", ovf32, op).unwrap();
                return (val, TypeExpr::I64);
            }
            "alloc_uninit" if self.mode == CompileMode::Managed => {
                let (sr, st) = self.emit_expr(&args[0].1);
                let sz = self.emit_coerce(sr, &st, &TypeExpr::I64);
                let d = self.fresh_reg("malloc");
                if self.check_ub {
                    self.uses_ub_runtime = true;
                    writeln!(self.body, "  {} = call ptr @__fef9_ub_alloc(i64 {}, i1 false)", d, sz).unwrap();
                } else {
                    self.uses_malloc = true;
                    writeln!(self.body, "  {} = call ptr @malloc(i64 {})", d, sz).unwrap();
                }
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "file_size" if self.mode == CompileMode::Managed => {
                self.uses_file_io = true;
                let (pr, _) = self.emit_expr(&args[0].1);
                let d = self.fresh_reg("fsize");
                writeln!(self.body, "  {} = call i64 @__fef9_file_size(ptr {})", d, pr).unwrap();
                return (d, TypeExpr::I64);
            }
            "file_read_all" if self.mode == CompileMode::Managed => {
                self.uses_file_io = true;
                let (pr, _) = self.emit_expr(&args[0].1);
                let (lp, _) = self.emit_expr(&args[1].1);
                let d = self.fresh_reg("freadall");
                writeln!(self.body, "  {} = call ptr @__fef9_file_read_all(ptr {}, ptr {})", d, pr, lp).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "file_write_all" if self.mode == CompileMode::Managed => {
                self.uses_file_io = true;
                let (pr, _) = self.emit_expr(&args[0].1);
                let (br, _) = self.emit_expr(&args[1].1);
                let (lr, lt) = self.emit_expr(&args[2].1);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                let d = self.fresh_reg("fwriteall");
                writeln!(self.body, "  {} = call i32 @__fef9_file_write_all(ptr {}, ptr {}, i64 {})", d, pr, br, len).unwrap();
                return (d, TypeExpr::I32);
            }
            "alloc_bytes" => {
                let (sr, st) = self.emit_expr(&args[0].1);
                let sz = self.emit_coerce(sr, &st, &TypeExpr::I64);
                let d = self.fresh_reg("alloc");
                if self.check_ub && self.mode == CompileMode::Managed {
                    self.uses_ub_runtime = true;
                    writeln!(self.body, "  {} = call ptr @__fef9_ub_alloc(i64 {}, i1 true)", d, sz).unwrap();
                } else {
                    self.uses_calloc = true;
                    writeln!(self.body, "  {} = call ptr @calloc(i64 1, i64 {})", d, sz).unwrap();
                }
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "free_bytes" => {
                let (pr, _) = self.emit_expr(&args[0].1);
                if self.check_ub && self.mode == CompileMode::Managed {
                    self.uses_ub_runtime = true;
                    writeln!(self.body, "  call void @__fef9_ub_free(ptr {})", pr).unwrap();
                } else {
                    self.uses_free = true;
                    writeln!(self.body, "  call void @free(ptr {})", pr).unwrap();
                }
                return ("0".into(), TypeExpr::Void);
            }
            "realloc_bytes" if self.mode == CompileMode::Managed => {
                let (pr, _) = self.emit_expr(&args[0].1);
                let (sr, st) = self.emit_expr(&args[1].1);
                let sz = self.emit_coerce(sr, &st, &TypeExpr::I64);
                let d = self.fresh_reg("realloc");
                if self.check_ub {
                    self.uses_ub_runtime = true;
                    writeln!(self.body, "  {} = call ptr @__fef9_ub_realloc(ptr {}, i64 {})", d, pr, sz).unwrap();
                } else {
                    self.uses_realloc = true;
                    writeln!(self.body, "  {} = call ptr @realloc(ptr {}, i64 {})", d, pr, sz).unwrap();
                }
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "memcpy_bytes" => {
                self.uses_memcpy = true;
                let (dr, _) = self.emit_expr(&args[0].1);
                let (sr, _) = self.emit_expr(&args[1].1);
                let (lr, lt) = self.emit_expr(&args[2].1);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                if self.check_ub && self.mode == CompileMode::Managed {
                    self.uses_ub_runtime = true;
                    writeln!(self.body, "  call void @__fef9_ub_check_slice(ptr {}, i64 {})", sr, len).unwrap();
                    writeln!(self.body, "  call void @__fef9_ub_check_write_slice(ptr {}, i64 {})", dr, len).unwrap();
                }
                writeln!(self.body, "  call void @llvm.memcpy.p0.p0.i64(ptr {}, ptr {}, i64 {}, i1 false)", dr, sr, len).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "memcmp_bytes" if self.mode == CompileMode::Managed => {
                self.uses_memcmp = true;
                let (ar, _) = self.emit_expr(&args[0].1);
                let (br, _) = self.emit_expr(&args[1].1);
                let (lr, lt) = self.emit_expr(&args[2].1);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                if self.check_ub && self.mode == CompileMode::Managed {
                    self.uses_ub_runtime = true;
                    writeln!(self.body, "  call void @__fef9_ub_check_slice(ptr {}, i64 {})", ar, len).unwrap();
                    writeln!(self.body, "  call void @__fef9_ub_check_slice(ptr {}, i64 {})", br, len).unwrap();
                }
                let d = self.fresh_reg("mcmp");
                writeln!(self.body, "  {} = call i32 @memcmp(ptr {}, ptr {}, i64 {})", d, ar, br, len).unwrap();
                return (d, TypeExpr::I32);
            }
            "cstr_len" if self.mode == CompileMode::Managed => {
                self.uses_strlen = true;
                let (sr, _) = self.emit_expr(&args[0].1);
                if self.check_ub && self.mode == CompileMode::Managed {
                    self.uses_ub_runtime = true;
                    writeln!(self.body, "  call void @__fef9_ub_check_access(ptr {}, i64 0, i64 1, i1 false)", sr).unwrap();
                }
                let d = self.fresh_reg("slen");
                writeln!(self.body, "  {} = call i64 @strlen(ptr {})", d, sr).unwrap();
                return (d, TypeExpr::I64);
            }
            "str_slice_from_raw" => {
                let (pr, _) = self.emit_expr(&args[0].1);
                let (lr, lt) = self.emit_expr(&args[1].1);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                if self.check_ub && self.mode == CompileMode::Managed {
                    self.uses_ub_runtime = true;
                    writeln!(self.body, "  call void @__fef9_ub_check_slice(ptr {}, i64 {})", pr, len).unwrap();
                }
                let p0 = self.fresh_reg("ssr0");
                let p1 = self.fresh_reg("ssr1");
                writeln!(self.body, "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0", p0, pr).unwrap();
                writeln!(self.body, "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1", p1, p0, len).unwrap();
                return (p1, TypeExpr::StrSlice);
            }
            "mmio_write32" => {
                let (ar, at) = self.emit_expr(&args[0].1);
                let (vr, vt) = self.emit_expr(&args[1].1);
                if self.check_ub {
                    let ai = self.emit_coerce(ar.clone(), &at, &TypeExpr::U64);
                    let m = self.fresh_reg("mal");
                    let bad = self.fresh_reg("mbad");
                    writeln!(self.body, "  {} = and i64 {}, 3\n  {} = icmp ne i64 {}, 0", m, ai, bad, m).unwrap();
                    self.emit_ub_trap(&bad, "E0705", "Unaligned MMIO write32 (align 4 required)");
                }
                let ptr = self.emit_coerce(ar, &at, &TypeExpr::Ptr(Box::new(TypeExpr::U32)));
                let val = self.emit_coerce(vr, &vt, &TypeExpr::U32);
                writeln!(self.body, "  store volatile i32 {}, ptr {}, align 4", val, ptr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "mmio_read32" => {
                let (ar, at) = self.emit_expr(&args[0].1);
                if self.check_ub {
                    let ai = self.emit_coerce(ar.clone(), &at, &TypeExpr::U64);
                    let m = self.fresh_reg("mal");
                    let bad = self.fresh_reg("mbad");
                    writeln!(self.body, "  {} = and i64 {}, 3\n  {} = icmp ne i64 {}, 0", m, ai, bad, m).unwrap();
                    self.emit_ub_trap(&bad, "E0705", "Unaligned MMIO read32 (align 4 required)");
                }
                let ptr = self.emit_coerce(ar, &at, &TypeExpr::Ptr(Box::new(TypeExpr::U32)));
                let d = self.fresh_reg("mmio");
                writeln!(self.body, "  {} = load volatile i32, ptr {}, align 4", d, ptr).unwrap();
                return (d, TypeExpr::U32);
            }
            "mmio_write8" => {
                let (ar, at) = self.emit_expr(&args[0].1);
                let (vr, vt) = self.emit_expr(&args[1].1);
                let ptr = self.emit_coerce(ar, &at, &TypeExpr::Ptr(Box::new(TypeExpr::U8)));
                let val = self.emit_coerce(vr, &vt, &TypeExpr::U8);
                writeln!(self.body, "  store volatile i8 {}, ptr {}, align 1", val, ptr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "mmio_read8" => {
                let (ar, at) = self.emit_expr(&args[0].1);
                let ptr = self.emit_coerce(ar, &at, &TypeExpr::Ptr(Box::new(TypeExpr::U8)));
                let d = self.fresh_reg("mmio8");
                writeln!(self.body, "  {} = load volatile i8, ptr {}, align 1", d, ptr).unwrap();
                return (d, TypeExpr::U8);
            }
            "mem_write64" | "mem_write32" | "mem_write16" | "mem_write8" => {
                let ty = match callee {
                    "mem_write64" => TypeExpr::U64,
                    "mem_write32" => TypeExpr::U32,
                    "mem_write16" => TypeExpr::U16,
                    _ => TypeExpr::U8,
                };
                let (ar, at) = self.emit_expr(&args[0].1);
                let (vr, vt) = self.emit_expr(&args[1].1);
                let ptr = self.emit_coerce(ar, &at, &TypeExpr::Ptr(Box::new(ty.clone())));
                let val = self.emit_coerce(vr, &vt, &ty);
                writeln!(self.body, "  store volatile {} {}, ptr {}", ty.to_llvm(), val, ptr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "mem_read64" | "mem_read32" | "mem_read16" | "mem_read8" => {
                let ty = match callee {
                    "mem_read64" => TypeExpr::U64,
                    "mem_read32" => TypeExpr::U32,
                    "mem_read16" => TypeExpr::U16,
                    _ => TypeExpr::U8,
                };
                let (ar, at) = self.emit_expr(&args[0].1);
                let ptr = self.emit_coerce(ar, &at, &TypeExpr::Ptr(Box::new(ty.clone())));
                let d = self.fresh_reg("memr");
                writeln!(self.body, "  {} = load volatile {}, ptr {}", d, ty.to_llvm(), ptr).unwrap();
                return (d, ty);
            }
            "ptr_read_u8" | "ptr_read_u32" | "ptr_read_u64" | "ptr_read_f32" | "ptr_read_f64" => {
                if !need_args(self, 2) { return ("0".into(), TypeExpr::I64); }
                let (ty, elem_bytes) = match callee {
                    "ptr_read_u8" => (TypeExpr::U8, 1i64),
                    "ptr_read_u32" => (TypeExpr::U32, 4i64),
                    "ptr_read_f32" => (TypeExpr::F32, 4i64),
                    "ptr_read_f64" => (TypeExpr::F64, 8i64),
                    _ => (TypeExpr::U64, 8i64),
                };
                let (pr, _) = self.emit_expr(&args[0].1);
                let (ir, it) = self.emit_expr(&args[1].1);
                let off = self.emit_coerce(ir, &it, &TypeExpr::I64);
                if self.check_ub {
                    if self.mode == CompileMode::Managed {
                        self.uses_ub_runtime = true;
                        let boff = if elem_bytes == 1 {
                            off.clone()
                        } else {
                            let r = self.fresh_reg("uboff");
                            writeln!(self.body, "  {} = mul i64 {}, {}", r, off, elem_bytes).unwrap();
                            r
                        };
                        writeln!(self.body, "  call void @__fef9_ub_check_access(ptr {}, i64 {}, i64 {}, i1 false)", pr, boff, elem_bytes).unwrap();
                    } else {
                        let is_null = self.fresh_reg("isnull");
                        writeln!(self.body, "  {} = icmp eq ptr {}, null", is_null, pr).unwrap();
                        self.emit_ub_trap(&is_null, "E0701", "Null pointer dereference on read");
                    }
                }
                let gep = self.fresh_reg("prp");
                let d = self.fresh_reg("prd");
                writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i64 {}\n  {} = load {}, ptr {}",
                    gep, ty.to_llvm(), pr, off, d, ty.to_llvm(), gep).unwrap();
                return (d, ty);
            }
            "ptr_write_u8" | "ptr_write_u32" | "ptr_write_u64" | "ptr_write_f32" | "ptr_write_f64" => {
                if !need_args(self, 3) { return ("0".into(), TypeExpr::Void); }
                let (ty, elem_bytes) = match callee {
                    "ptr_write_u8" => (TypeExpr::U8, 1i64),
                    "ptr_write_u32" => (TypeExpr::U32, 4i64),
                    "ptr_write_f32" => (TypeExpr::F32, 4i64),
                    "ptr_write_f64" => (TypeExpr::F64, 8i64),
                    _ => (TypeExpr::U64, 8i64),
                };
                let (pr, _) = self.emit_expr(&args[0].1);
                let (ir, it) = self.emit_expr(&args[1].1);
                let (vr, vt) = self.emit_expr(&args[2].1);
                let off = self.emit_coerce(ir, &it, &TypeExpr::I64);
                let val = self.emit_coerce(vr, &vt, &ty);
                if self.check_ub {
                    if self.mode == CompileMode::Managed {
                        self.uses_ub_runtime = true;
                        let boff = if elem_bytes == 1 {
                            off.clone()
                        } else {
                            let r = self.fresh_reg("uboff");
                            writeln!(self.body, "  {} = mul i64 {}, {}", r, off, elem_bytes).unwrap();
                            r
                        };
                        writeln!(self.body, "  call void @__fef9_ub_check_access(ptr {}, i64 {}, i64 {}, i1 true)", pr, boff, elem_bytes).unwrap();
                    } else {
                        let is_null = self.fresh_reg("isnull");
                        writeln!(self.body, "  {} = icmp eq ptr {}, null", is_null, pr).unwrap();
                        self.emit_ub_trap(&is_null, "E0701", "Null pointer dereference on write");
                    }
                }
                let gep = self.fresh_reg("pwp");
                writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i64 {}\n  store {} {}, ptr {}",
                    gep, ty.to_llvm(), pr, off, ty.to_llvm(), val, gep).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "ptr_add" => {
                let (pr, pt) = self.emit_expr(&args[0].1);
                let (ir, it) = self.emit_expr(&args[1].1);
                let off = self.emit_coerce(ir, &it, &TypeExpr::I64);
                let d = self.fresh_reg("padd");
                writeln!(self.body, "  {} = getelementptr inbounds i8, ptr {}, i64 {}", d, pr, off).unwrap();
                let ret_pt = if pt.is_ptr() { pt } else { TypeExpr::Ptr(Box::new(TypeExpr::U8)) };
                return (d, ret_pt);
            }
            "ptr_to_u64" => {
                let (pr, _) = self.emit_expr(&args[0].1);
                let d = self.fresh_reg("p2u");
                writeln!(self.body, "  {} = ptrtoint ptr {} to i64", d, pr).unwrap();
                return (d, TypeExpr::U64);
            }
            "u64_to_ptr" => {
                let (vr, vt) = self.emit_expr(&args[0].1);
                let v = self.emit_coerce(vr, &vt, &TypeExpr::U64);
                let d = self.fresh_reg("u2p");
                writeln!(self.body, "  {} = inttoptr i64 {} to ptr", d, v).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "dsb" => {
                if self.target_triple.starts_with("aarch64") {
                    writeln!(self.body, "  call void asm sideeffect \"dsb sy\", \"~{{memory}}\"()").unwrap();
                } else {
                    writeln!(self.body, "  fence seq_cst").unwrap();
                }
                return ("0".into(), TypeExpr::Void);
            }
            "wfe" => {
                if self.target_triple.starts_with("aarch64") {
                    writeln!(self.body, "  call void asm sideeffect \"wfe\", \"\"()").unwrap();
                }
                return ("0".into(), TypeExpr::Void);
            }
            "nop" => {
                writeln!(self.body, "  call void asm sideeffect \"nop\", \"\"()").unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "time_monotonic_ns" if self.mode == CompileMode::Managed => {
                self.uses_os_time = true;
                let d = self.fresh_reg("tns");
                writeln!(self.body, "  {} = call i64 @__fef9_time_monotonic_ns()", d).unwrap();
                return (d, TypeExpr::I64);
            }
            "time_unix_secs" if self.mode == CompileMode::Managed => {
                self.uses_os_time = true;
                let d = self.fresh_reg("tunix");
                writeln!(self.body, "  {} = call i64 @__fef9_time_unix_secs()", d).unwrap();
                return (d, TypeExpr::I64);
            }
            "time_sleep_ms" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_os_time = true;
                let (mr, mt) = self.emit_expr(&args[0].1);
                let mv = self.emit_coerce(mr, &mt, &TypeExpr::I64);
                writeln!(self.body, "  call void @__fef9_time_sleep_ms(i64 {})", mv).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "fs_open" if self.mode == CompileMode::Managed => {
                if !need_args(self, 2) { return ("null".into(), TypeExpr::Ptr(Box::new(TypeExpr::U8))); }
                self.uses_os_fs = true;
                let (pr, _) = self.emit_expr(&args[0].1);
                let (mr, _) = self.emit_expr(&args[1].1);
                let d = self.fresh_reg("fso");
                writeln!(self.body, "  {} = call ptr @fopen(ptr {}, ptr {})", d, pr, mr).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "fs_close" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::I32); }
                self.uses_os_fs = true;
                let (fp, _) = self.emit_expr(&args[0].1);
                let d = self.fresh_reg("fsc");
                writeln!(self.body, "  {} = call i32 @fclose(ptr {})", d, fp).unwrap();
                return (d, TypeExpr::I32);
            }
            "fs_read" if self.mode == CompileMode::Managed => {
                if !need_args(self, 3) { return ("0".into(), TypeExpr::I64); }
                self.uses_os_fs = true;
                let (fp, _) = self.emit_expr(&args[0].1);
                let (br, _) = self.emit_expr(&args[1].1);
                let (lr, lt) = self.emit_expr(&args[2].1);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                let d = self.fresh_reg("fsr");
                writeln!(self.body, "  {} = call i64 @fread(ptr {}, i64 1, i64 {}, ptr {})", d, br, len, fp).unwrap();
                return (d, TypeExpr::I64);
            }
            "fs_write" if self.mode == CompileMode::Managed => {
                if !need_args(self, 3) { return ("0".into(), TypeExpr::I64); }
                self.uses_os_fs = true;
                let (fp, _) = self.emit_expr(&args[0].1);
                let (br, _) = self.emit_expr(&args[1].1);
                let (lr, lt) = self.emit_expr(&args[2].1);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                let d = self.fresh_reg("fsw");
                writeln!(self.body, "  {} = call i64 @fwrite(ptr {}, i64 1, i64 {}, ptr {})", d, br, len, fp).unwrap();
                return (d, TypeExpr::I64);
            }
            "fs_seek" if self.mode == CompileMode::Managed => {
                if !need_args(self, 3) { return ("-1".into(), TypeExpr::I64); }
                self.uses_os_fs = true;
                let (fp, _) = self.emit_expr(&args[0].1);
                let (or, ot) = self.emit_expr(&args[1].1);
                let (wr, wt) = self.emit_expr(&args[2].1);
                let off = self.emit_coerce(or, &ot, &TypeExpr::I64);
                let wh = self.emit_coerce(wr, &wt, &TypeExpr::I32);
                let d = self.fresh_reg("fssk");
                writeln!(self.body, "  {} = call i64 @__fef9_fs_seek(ptr {}, i64 {}, i32 {})", d, fp, off, wh).unwrap();
                return (d, TypeExpr::I64);
            }
            "fs_flush" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::I32); }
                self.uses_os_fs = true;
                let (fp, _) = self.emit_expr(&args[0].1);
                let d = self.fresh_reg("fsfl");
                writeln!(self.body, "  {} = call i32 @fflush(ptr {})", d, fp).unwrap();
                return (d, TypeExpr::I32);
            }
            "fs_exists" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Bool); }
                self.uses_os_fs = true;
                let (pr, _) = self.emit_expr(&args[0].1);
                let d = self.fresh_reg("fsex");
                writeln!(self.body, "  {} = call i1 @__fef9_fs_exists(ptr {})", d, pr).unwrap();
                return (d, TypeExpr::Bool);
            }
            "fs_is_dir" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Bool); }
                self.uses_os_fs = true;
                let (pr, _) = self.emit_expr(&args[0].1);
                let d = self.fresh_reg("fsdir");
                writeln!(self.body, "  {} = call i1 @__fef9_fs_is_dir(ptr {})", d, pr).unwrap();
                return (d, TypeExpr::Bool);
            }
            "fs_remove_file" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Bool); }
                self.uses_os_fs = true;
                let (pr, _) = self.emit_expr(&args[0].1);
                let rc = self.fresh_reg("fsrm");
                let ok = self.fresh_reg("fsrmok");
                writeln!(self.body, "  {} = call i32 @remove(ptr {})\n  {} = icmp eq i32 {}, 0", rc, pr, ok, rc).unwrap();
                return (ok, TypeExpr::Bool);
            }
            "fs_mkdir" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Bool); }
                self.uses_os_fs = true;
                let (pr, _) = self.emit_expr(&args[0].1);
                let d = self.fresh_reg("fsmk");
                writeln!(self.body, "  {} = call i1 @__fef9_fs_mkdir(ptr {})", d, pr).unwrap();
                return (d, TypeExpr::Bool);
            }
            "fs_list_dir" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("null".into(), TypeExpr::Ptr(Box::new(TypeExpr::U8))); }
                self.uses_os_fs = true;
                let (pr, _) = self.emit_expr(&args[0].1);
                let d = self.fresh_reg("fsls");
                writeln!(self.body, "  {} = call ptr @__fef9_fs_list_dir(ptr {})", d, pr).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "io_write_stdout" | "io_write_stderr" if self.mode == CompileMode::Managed => {
                if !need_args(self, 2) { return ("0".into(), TypeExpr::I64); }
                self.uses_os_io = true;
                let std_id = if callee == "io_write_stdout" { -11 } else { -12 };
                let (br, _) = self.emit_expr(&args[0].1);
                let (lr, lt) = self.emit_expr(&args[1].1);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                let d = self.fresh_reg("iow");
                writeln!(self.body, "  {} = call i64 @__fef9_io_write_std(i32 {}, ptr {}, i64 {})", d, std_id, br, len).unwrap();
                return (d, TypeExpr::I64);
            }
            "io_read_stdin" if self.mode == CompileMode::Managed => {
                if !need_args(self, 2) { return ("0".into(), TypeExpr::I64); }
                self.uses_os_io = true;
                let (br, _) = self.emit_expr(&args[0].1);
                let (lr, lt) = self.emit_expr(&args[1].1);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                let d = self.fresh_reg("ior");
                writeln!(self.body, "  {} = call i64 @__fef9_io_read_stdin(ptr {}, i64 {})", d, br, len).unwrap();
                return (d, TypeExpr::I64);
            }
            "env_get" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("null".into(), TypeExpr::Ptr(Box::new(TypeExpr::U8))); }
                self.uses_os_env = true;
                let (kr, _) = self.emit_expr(&args[0].1);
                let d = self.fresh_reg("envg");
                writeln!(self.body, "  {} = call ptr @__fef9_env_get(ptr {})", d, kr).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "env_set" if self.mode == CompileMode::Managed => {
                if !need_args(self, 2) { return ("0".into(), TypeExpr::Bool); }
                self.uses_os_env = true;
                let (kr, _) = self.emit_expr(&args[0].1);
                let (vr, _) = self.emit_expr(&args[1].1);
                let d = self.fresh_reg("envs");
                writeln!(self.body, "  {} = call i1 @__fef9_env_set(ptr {}, ptr {})", d, kr, vr).unwrap();
                return (d, TypeExpr::Bool);
            }
            "env_current_dir" if self.mode == CompileMode::Managed => {
                self.uses_os_env = true;
                let d = self.fresh_reg("envcd");
                writeln!(self.body, "  {} = call ptr @__fef9_env_current_dir()", d).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "env_temp_dir" if self.mode == CompileMode::Managed => {
                self.uses_os_env = true;
                let d = self.fresh_reg("envtd");
                writeln!(self.body, "  {} = call ptr @__fef9_env_temp_dir()", d).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "env_args_raw" if self.mode == CompileMode::Managed => {
                self.uses_os_env = true;
                let d = self.fresh_reg("envcl");
                writeln!(self.body, "  {} = call ptr @__fef9_env_args_raw()", d).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "proc_run_capture" if self.mode == CompileMode::Managed => {
                if !need_args(self, 2) { return ("null".into(), TypeExpr::Ptr(Box::new(TypeExpr::U8))); }
                self.uses_os_proc = true;
                let (cr, _) = self.emit_expr(&args[0].1);
                let (ec, _) = self.emit_expr(&args[1].1);
                let d = self.fresh_reg("prun");
                writeln!(self.body, "  {} = call ptr @__fef9_proc_run_capture(ptr {}, ptr {})", d, cr, ec).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "proc_exit" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_os_proc = true;
                let (cr, ct) = self.emit_expr(&args[0].1);
                let cv = self.emit_coerce(cr, &ct, &TypeExpr::I32);
                writeln!(self.body, "  call void @exit(i32 {})", cv).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "os_rand_bytes" if self.mode == CompileMode::Managed => {
                if !need_args(self, 2) { return ("0".into(), TypeExpr::Bool); }
                self.uses_os_rand = true;
                let (br, _) = self.emit_expr(&args[0].1);
                let (lr, lt) = self.emit_expr(&args[1].1);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                let d = self.fresh_reg("rndb");
                writeln!(self.body, "  {} = call i1 @__fef9_os_rand_bytes(ptr {}, i64 {})", d, br, len).unwrap();
                return (d, TypeExpr::Bool);
            }
            "os_rand_u64" if self.mode == CompileMode::Managed => {
                self.uses_os_rand = true;
                let d = self.fresh_reg("rndu");
                writeln!(self.body, "  {} = call i64 @__fef9_os_rand_u64()", d).unwrap();
                return (d, TypeExpr::U64);
            }
            "net_tcp_listen" if self.mode == CompileMode::Managed => {
                if !need_args(self, 2) { return ("-1".into(), TypeExpr::I64); }
                self.uses_os_net = true;
                let (hr, _) = self.emit_expr(&args[0].1);
                let (pr, pt) = self.emit_expr(&args[1].1);
                let port = self.emit_coerce(pr, &pt, &TypeExpr::I32);
                let d = self.fresh_reg("tcpl");
                writeln!(self.body, "  {} = call i64 @__fef9_net_tcp_listen(ptr {}, i32 {})", d, hr, port).unwrap();
                return (d, TypeExpr::I64);
            }
            "net_tcp_local_port" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::I32); }
                self.uses_os_net = true;
                let (fr, ft) = self.emit_expr(&args[0].1);
                let fd = self.emit_coerce(fr, &ft, &TypeExpr::I64);
                let d = self.fresh_reg("lport");
                writeln!(self.body, "  {} = call i32 @__fef9_net_tcp_local_port(i64 {})", d, fd).unwrap();
                return (d, TypeExpr::I32);
            }
            "net_tcp_accept" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("-1".into(), TypeExpr::I64); }
                self.uses_os_net = true;
                let (fr, ft) = self.emit_expr(&args[0].1);
                let fd = self.emit_coerce(fr, &ft, &TypeExpr::I64);
                let d = self.fresh_reg("tcpa");
                writeln!(self.body, "  {} = call i64 @__fef9_net_tcp_accept(i64 {})", d, fd).unwrap();
                return (d, TypeExpr::I64);
            }
            "net_tcp_connect" if self.mode == CompileMode::Managed => {
                if !need_args(self, 2) { return ("-1".into(), TypeExpr::I64); }
                self.uses_os_net = true;
                let (hr, _) = self.emit_expr(&args[0].1);
                let (pr, pt) = self.emit_expr(&args[1].1);
                let port = self.emit_coerce(pr, &pt, &TypeExpr::I32);
                let d = self.fresh_reg("tcpc");
                writeln!(self.body, "  {} = call i64 @__fef9_net_tcp_connect(ptr {}, i32 {})", d, hr, port).unwrap();
                return (d, TypeExpr::I64);
            }
            "net_tcp_read" if self.mode == CompileMode::Managed => {
                if !need_args(self, 3) { return ("-1".into(), TypeExpr::I64); }
                self.uses_os_net = true;
                let (fr, ft) = self.emit_expr(&args[0].1);
                let (br, _) = self.emit_expr(&args[1].1);
                let (lr, lt) = self.emit_expr(&args[2].1);
                let fd = self.emit_coerce(fr, &ft, &TypeExpr::I64);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                let d = self.fresh_reg("tcpr");
                writeln!(self.body, "  {} = call i64 @__fef9_net_tcp_read(i64 {}, ptr {}, i64 {})", d, fd, br, len).unwrap();
                return (d, TypeExpr::I64);
            }
            "net_tcp_write" if self.mode == CompileMode::Managed => {
                if !need_args(self, 3) { return ("-1".into(), TypeExpr::I64); }
                self.uses_os_net = true;
                let (fr, ft) = self.emit_expr(&args[0].1);
                let (br, _) = self.emit_expr(&args[1].1);
                let (lr, lt) = self.emit_expr(&args[2].1);
                let fd = self.emit_coerce(fr, &ft, &TypeExpr::I64);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                let d = self.fresh_reg("tcpw");
                writeln!(self.body, "  {} = call i64 @__fef9_net_tcp_write(i64 {}, ptr {}, i64 {})", d, fd, br, len).unwrap();
                return (d, TypeExpr::I64);
            }
            "net_tcp_close" | "net_udp_close" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::I32); }
                self.uses_os_net = true;
                let (fr, ft) = self.emit_expr(&args[0].1);
                let fd = self.emit_coerce(fr, &ft, &TypeExpr::I64);
                let d = self.fresh_reg("scls");
                writeln!(self.body, "  {} = call i32 @__fef9_net_close(i64 {})", d, fd).unwrap();
                return (d, TypeExpr::I32);
            }
            "net_udp_bind" if self.mode == CompileMode::Managed => {
                if !need_args(self, 2) { return ("-1".into(), TypeExpr::I64); }
                self.uses_os_net = true;
                let (hr, _) = self.emit_expr(&args[0].1);
                let (pr, pt) = self.emit_expr(&args[1].1);
                let port = self.emit_coerce(pr, &pt, &TypeExpr::I32);
                let d = self.fresh_reg("udpb");
                writeln!(self.body, "  {} = call i64 @__fef9_net_udp_bind(ptr {}, i32 {})", d, hr, port).unwrap();
                return (d, TypeExpr::I64);
            }
            "net_udp_send_to" if self.mode == CompileMode::Managed => {
                if !need_args(self, 5) { return ("-1".into(), TypeExpr::I64); }
                self.uses_os_net = true;
                let (fr, ft) = self.emit_expr(&args[0].1);
                let (hr, _) = self.emit_expr(&args[1].1);
                let (pr, pt) = self.emit_expr(&args[2].1);
                let (br, _) = self.emit_expr(&args[3].1);
                let (lr, lt) = self.emit_expr(&args[4].1);
                let fd = self.emit_coerce(fr, &ft, &TypeExpr::I64);
                let port = self.emit_coerce(pr, &pt, &TypeExpr::I32);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                let d = self.fresh_reg("udps");
                writeln!(self.body, "  {} = call i64 @__fef9_net_udp_send_to(i64 {}, ptr {}, i32 {}, ptr {}, i64 {})", d, fd, hr, port, br, len).unwrap();
                return (d, TypeExpr::I64);
            }
            "net_udp_recv_from" if self.mode == CompileMode::Managed => {
                if !need_args(self, 4) { return ("-1".into(), TypeExpr::I64); }
                self.uses_os_net = true;
                let (fr, ft) = self.emit_expr(&args[0].1);
                let (br, _) = self.emit_expr(&args[1].1);
                let (lr, lt) = self.emit_expr(&args[2].1);
                let (op, _) = self.emit_expr(&args[3].1);
                let fd = self.emit_coerce(fr, &ft, &TypeExpr::I64);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                let d = self.fresh_reg("udpr");
                writeln!(self.body, "  {} = call i64 @__fef9_net_udp_recv_from(i64 {}, ptr {}, i64 {}, ptr {})", d, fd, br, len, op).unwrap();
                return (d, TypeExpr::I64);
            }
            "net_dns_resolve_v4" if self.mode == CompileMode::Managed => {
                if !need_args(self, 3) { return ("-1".into(), TypeExpr::I64); }
                self.uses_os_net = true;
                let (hr, _) = self.emit_expr(&args[0].1);
                let (or, _) = self.emit_expr(&args[1].1);
                let (mr, mt) = self.emit_expr(&args[2].1);
                let max_l = self.emit_coerce(mr, &mt, &TypeExpr::I64);
                let d = self.fresh_reg("dns");
                writeln!(self.body, "  {} = call i64 @__fef9_net_dns_resolve_v4(ptr {}, ptr {}, i64 {})", d, hr, or, max_l).unwrap();
                return (d, TypeExpr::I64);
            }
            "tls_https_get" if self.mode == CompileMode::Managed => {
                if !need_args(self, 4) { return ("null".into(), TypeExpr::Ptr(Box::new(TypeExpr::U8))); }
                self.uses_os_tls = true;
                let (hr, _) = self.emit_expr(&args[0].1);
                let (pr, _) = self.emit_expr(&args[1].1);
                let (sp, _) = self.emit_expr(&args[2].1);
                let (lp, _) = self.emit_expr(&args[3].1);
                let d = self.fresh_reg("tlsg");
                writeln!(self.body, "  {} = call ptr @__fef9_tls_https_get(ptr {}, ptr {}, ptr {}, ptr {})", d, hr, pr, sp, lp).unwrap();
                return (d, TypeExpr::Ptr(Box::new(TypeExpr::U8)));
            }
            "read_cntpct" => {
                if self.target_triple.starts_with("aarch64") {
                    let d = self.fresh_reg("cnt");
                    writeln!(self.body, "  {} = call i64 asm sideeffect \"mrs $0, cntpct_el0\", \"=r\"()", d).unwrap();
                    return (d, TypeExpr::U64);
                }
                if self.mode == CompileMode::Managed {
                    self.uses_os_time = true;
                    let d = self.fresh_reg("cnt");
                    writeln!(self.body, "  {} = call i64 @__fef9_time_monotonic_ns()", d).unwrap();
                    return (d, TypeExpr::U64);
                }
                return ("0".into(), TypeExpr::U64);
            }
            "read_cntfrq" => {
                if self.target_triple.starts_with("aarch64") {
                    let d = self.fresh_reg("frq");
                    writeln!(self.body, "  {} = call i64 asm sideeffect \"mrs $0, cntfrq_el0\", \"=r\"()", d).unwrap();
                    return (d, TypeExpr::U64);
                }
                return ("0".into(), TypeExpr::U64);
            }
            "print_i64" | "print_u64" | "print_hex" if self.mode == CompileMode::Managed => {
                self.uses_printf = true;
                let fmt = match callee {
                    "print_i64" => "%lld\n",
                    "print_u64" => "%llu\n",
                    _ => "0x%llx\n",
                };
                let (fg, _) = self.intern_string(fmt);
                let (vr, vt) = self.emit_expr(&args[0].1);
                let vc = self.emit_coerce(vr, &vt, &TypeExpr::I64);
                writeln!(self.body, "  call i32 (ptr, ...) @printf(ptr {}, i64 {})", fg, vc).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "print_f64" if self.mode == CompileMode::Managed => {
                self.uses_printf = true;
                let (fg, _) = self.intern_string("%g\n");
                let (vr, vt) = self.emit_expr(&args[0].1);
                let vc = self.emit_coerce(vr, &vt, &TypeExpr::F64);
                writeln!(self.body, "  call i32 (ptr, ...) @printf(ptr {}, double {})", fg, vc).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "print_f64_fixed" if self.mode == CompileMode::Managed => {
                self.uses_printf = true;
                let (fg, _) = self.intern_string("%.*f\n");
                let (vr, vt) = self.emit_expr(&args[0].1);
                let vc = self.emit_coerce(vr, &vt, &TypeExpr::F64);
                let (dr, dt) = self.emit_expr(&args[1].1);
                let dc = self.emit_coerce(dr, &dt, &TypeExpr::I32);
                writeln!(self.body, "  call i32 (ptr, ...) @printf(ptr {}, i32 {}, double {})", fg, dc, vc).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "print_str" if self.mode == CompileMode::Managed => {
                self.uses_printf = true;
                let (fg, _) = self.intern_string("%s");
                let (sr, _) = self.emit_expr(&args[0].1);
                if self.check_ub && self.mode == CompileMode::Managed {
                    self.uses_ub_runtime = true;
                    writeln!(self.body, "  call void @__fef9_ub_check_access(ptr {}, i64 0, i64 1, i1 false)", sr).unwrap();
                }
                writeln!(self.body, "  call i32 (ptr, ...) @printf(ptr {}, ptr {})", fg, sr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "print_i128" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_print_i128 = true;
                self.uses_i128_div = true;
                let (vr, vt) = self.emit_expr(&args[0].1);
                let vc = self.emit_coerce(vr, &vt, &TypeExpr::I128);
                writeln!(self.body, "  call void @__fef9_print_i128(i128 {})", vc).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "print_u128" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_print_i128 = true;
                self.uses_i128_div = true;
                let (vr, vt) = self.emit_expr(&args[0].1);
                let vc = self.emit_coerce(vr, &vt, &TypeExpr::U128);
                writeln!(self.body, "  call void @__fef9_print_u128(i128 {})", vc).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "print_f32" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_printf = true;
                let (fg, _) = self.intern_string("%g\n");
                let (vr, vt) = self.emit_expr(&args[0].1);
                let vf = self.emit_coerce(vr, &vt, &TypeExpr::F32);
                let vd = self.emit_coerce(vf, &TypeExpr::F32, &TypeExpr::F64);
                writeln!(self.body, "  call i32 (ptr, ...) @printf(ptr {}, double {})", fg, vd).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "print_f32_fixed" if self.mode == CompileMode::Managed => {
                if !need_args(self, 2) { return ("0".into(), TypeExpr::Void); }
                self.uses_printf = true;
                let (fg, _) = self.intern_string("%.*f\n");
                let (vr, vt) = self.emit_expr(&args[0].1);
                let vf = self.emit_coerce(vr, &vt, &TypeExpr::F32);
                let vd = self.emit_coerce(vf, &TypeExpr::F32, &TypeExpr::F64);
                let (dr, dt) = self.emit_expr(&args[1].1);
                let dc = self.emit_coerce(dr, &dt, &TypeExpr::I32);
                writeln!(self.body, "  call i32 (ptr, ...) @printf(ptr {}, i32 {}, double {})", fg, dc, vd).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "print_str_slice" | "println_str_slice" if self.mode == CompileMode::Managed => {
                if !need_args(self, 1) { return ("0".into(), TypeExpr::Void); }
                self.uses_printf = true;
                let fmt = if callee == "println_str_slice" { "%.*s\n" } else { "%.*s" };
                let (fg, _) = self.intern_string(fmt);
                let (sr, st) = self.emit_expr(&args[0].1);
                let ss = self.emit_coerce(sr, &st, &TypeExpr::StrSlice);
                let sp = self.fresh_reg("ssp");
                let sl = self.fresh_reg("ssl");
                let sl32 = self.fresh_reg("ssl32");
                writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 0", sp, ss).unwrap();
                writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 1", sl, ss).unwrap();
                if self.check_ub && self.mode == CompileMode::Managed {
                    self.uses_ub_runtime = true;
                    writeln!(self.body, "  call void @__fef9_ub_check_slice(ptr {}, i64 {})", sp, sl).unwrap();
                }
                writeln!(self.body, "  {} = trunc i64 {} to i32", sl32, sl).unwrap();
                writeln!(self.body, "  call i32 (ptr, ...) @printf(ptr {}, i32 {}, ptr {})", fg, sl32, sp).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            "println_str" if self.mode == CompileMode::Managed => {
                self.uses_puts = true;
                let (sr, _) = self.emit_expr(&args[0].1);
                if self.check_ub && self.mode == CompileMode::Managed {
                    self.uses_ub_runtime = true;
                    writeln!(self.body, "  call void @__fef9_ub_check_access(ptr {}, i64 0, i64 1, i1 false)", sr).unwrap();
                }
                writeln!(self.body, "  call i32 @puts(ptr {})", sr).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
            _ => {}
        }

        // Generic low-level memory, slice, hash, equality & reflection builtins
        if let Some(mty) = callee.strip_prefix("ptr_read__") {
            let ty = parse_mangled_type(mty);
            if args.len() >= 2 {
                let (pr, _) = self.emit_expr(&args[0].1);
                let (ir, it) = self.emit_expr(&args[1].1);
                let off = self.emit_coerce(ir, &it, &TypeExpr::I64);
                if self.check_ub && self.mode == CompileMode::Managed {
                    self.uses_ub_runtime = true;
                    let elem_sz = type_size_bytes(&ty, &self.structs, &self.tagged_enums, 0).max(1);
                    let boff = self.fresh_reg("guboff");
                    writeln!(self.body, "  {} = mul i64 {}, {}", boff, off, elem_sz).unwrap();
                    writeln!(self.body, "  call void @__fef9_ub_check_access(ptr {}, i64 {}, i64 {}, i1 false)", pr, boff, elem_sz).unwrap();
                }
                let gep = self.fresh_reg("gprp");
                let d = self.fresh_reg("gprd");
                writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i64 {}\n  {} = load {}, ptr {}", gep, ty.to_llvm(), pr, off, d, ty.to_llvm(), gep).unwrap();
                return (d, ty);
            }
        }
        if let Some(mty) = callee.strip_prefix("ptr_write__") {
            let ty = parse_mangled_type(mty);
            if args.len() >= 3 {
                let (pr, _) = self.emit_expr(&args[0].1);
                let (ir, it) = self.emit_expr(&args[1].1);
                let (vr, vt) = self.emit_expr(&args[2].1);
                if self.is_droppable_ty(&ty) || self.is_droppable_ty(&vt) {
                    self.mark_moved(&args[2].1);
                }
                let off = self.emit_coerce(ir, &it, &TypeExpr::I64);
                let vc = self.emit_coerce(vr, &vt, &ty);
                if self.check_ub && self.mode == CompileMode::Managed {
                    self.uses_ub_runtime = true;
                    let elem_sz = type_size_bytes(&ty, &self.structs, &self.tagged_enums, 0).max(1);
                    let boff = self.fresh_reg("guboff");
                    writeln!(self.body, "  {} = mul i64 {}, {}", boff, off, elem_sz).unwrap();
                    writeln!(self.body, "  call void @__fef9_ub_check_access(ptr {}, i64 {}, i64 {}, i1 true)", pr, boff, elem_sz).unwrap();
                }
                let gep = self.fresh_reg("gpwp");
                writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i64 {}\n  store {} {}, ptr {}", gep, ty.to_llvm(), pr, off, ty.to_llvm(), vc, gep).unwrap();
                return ("0".into(), TypeExpr::Void);
            }
        }
        if let Some(mty) = callee.strip_prefix("drop_in_place__") {
            let ty = parse_mangled_type(mty);
            if let Some((_, a0)) = args.first() {
                let (pr, _) = self.emit_expr(a0);
                if self.is_droppable_ty(&ty) {
                    self.emit_drop_value(&pr, &ty);
                }
                return ("0".into(), TypeExpr::Void);
            }
        }
        if let Some(mty) = callee.strip_prefix("needs_drop__") {
            let ty = parse_mangled_type(mty);
            let flag = if self.is_droppable_ty(&ty) { "1" } else { "0" };
            return (flag.into(), TypeExpr::Bool);
        }
        if callee == "arena_trap" {
            let cont_lbl = self.fresh_label("arena.cont");
            if self.mode == CompileMode::Managed {
                self.uses_puts = true;
                self.uses_exit = true;
                if let Some((_, a0)) = args.first() {
                    let (mr, mt) = self.emit_expr(a0);
                    let mp = self.emit_coerce(mr, &mt, &TypeExpr::Ptr(Box::new(TypeExpr::U8)));
                    writeln!(self.body, "  call i32 @puts(ptr {})", mp).unwrap();
                }
                writeln!(self.body, "  call void @exit(i32 102)\n  unreachable").unwrap();
            } else {
                self.uses_trap = true;
                writeln!(self.body, "  call void @llvm.trap()\n  unreachable").unwrap();
            }
            writeln!(self.body, "{}:", cont_lbl).unwrap();
            return ("0".into(), TypeExpr::Void);
        }
        if let Some(mty) = callee.strip_prefix("slice_from_raw__") {
            let elem = parse_mangled_type(mty);
            if args.len() >= 2 {
                let (pr, _) = self.emit_expr(&args[0].1);
                let (lr, lt) = self.emit_expr(&args[1].1);
                let len = self.emit_coerce(lr, &lt, &TypeExpr::I64);
                if self.check_ub && self.mode == CompileMode::Managed {
                    self.uses_ub_runtime = true;
                    let neg = self.fresh_reg("sneg");
                    writeln!(self.body, "  {} = icmp slt i64 {}, 0", neg, len).unwrap();
                    self.emit_ub_trap(&neg, "E0702", "Negative slice length");
                    let esz = type_size_bytes(&elem, &self.structs, &self.tagged_enums, 0).max(1);
                    let blen = self.fresh_reg("sblen");
                    writeln!(self.body, "  {} = mul i64 {}, {}", blen, len, esz).unwrap();
                    writeln!(self.body, "  call void @__fef9_ub_check_slice(ptr {}, i64 {})", pr, blen).unwrap();
                }
                let p0 = self.fresh_reg("sfr0");
                let p1 = self.fresh_reg("sfr1");
                writeln!(self.body, "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0", p0, pr).unwrap();
                writeln!(self.body, "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1", p1, p0, len).unwrap();
                return (p1, TypeExpr::Slice { elem: Box::new(elem), is_mut: false });
            }
        }
        if let Some(mty) = callee.strip_prefix("hash_key__") {
            let ty = parse_mangled_type(mty);
            if let Some((_, a0)) = args.first() {
                let (kp, _) = self.emit_expr(a0);
                if ty == TypeExpr::Named("String".into()) {
                    self.uses_str_hash = true;
                    let dp = self.fresh_reg("shdp");
                    let lp = self.fresh_reg("shlp");
                    let dptr = self.fresh_reg("shd");
                    let lval = self.fresh_reg("shl");
                    let hv = self.fresh_reg("shv");
                    writeln!(self.body, "  {} = getelementptr inbounds %struct.String, ptr {}, i32 0, i32 0\n  {} = load ptr, ptr {}", dp, kp, dptr, dp).unwrap();
                    writeln!(self.body, "  {} = getelementptr inbounds %struct.String, ptr {}, i32 0, i32 1\n  {} = load i64, ptr {}", lp, kp, lval, lp).unwrap();
                    if self.check_ub && self.mode == CompileMode::Managed {
                        self.uses_ub_runtime = true;
                        writeln!(self.body, "  call void @__fef9_ub_check_slice(ptr {}, i64 {})", dptr, lval).unwrap();
                    }
                    writeln!(self.body, "  {} = call i64 @__fef9_fnv1a_bytes(ptr {}, i64 {})", hv, dptr, lval).unwrap();
                    return (hv, TypeExpr::U64);
                }
                if ty == TypeExpr::StrSlice {
                    self.uses_str_hash = true;
                    let sv = self.fresh_reg("ssv");
                    let dptr = self.fresh_reg("ssd");
                    let lval = self.fresh_reg("ssl");
                    let hv = self.fresh_reg("ssh");
                    writeln!(self.body, "  {} = load {{ ptr, i64 }}, ptr {}", sv, kp).unwrap();
                    writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 0", dptr, sv).unwrap();
                    writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 1", lval, sv).unwrap();
                    if self.check_ub && self.mode == CompileMode::Managed {
                        self.uses_ub_runtime = true;
                        writeln!(self.body, "  call void @__fef9_ub_check_slice(ptr {}, i64 {})", dptr, lval).unwrap();
                    }
                    writeln!(self.body, "  {} = call i64 @__fef9_fnv1a_bytes(ptr {}, i64 {})", hv, dptr, lval).unwrap();
                    return (hv, TypeExpr::U64);
                }
                let raw = self.fresh_reg("hraw");
                writeln!(self.body, "  {} = load {}, ptr {}", raw, ty.to_llvm(), kp).unwrap();
                let u = if ty.is_float() {
                    let bc = self.fresh_reg("hbc");
                    let lt = ty.to_llvm();
                    if ty == TypeExpr::F32 {
                        let b32 = self.fresh_reg("hb32");
                        writeln!(self.body, "  {} = bitcast float {} to i32\n  {} = zext i32 {} to i64", b32, raw, bc, b32).unwrap();
                    } else {
                        writeln!(self.body, "  {} = bitcast {} {} to i64", bc, lt, raw).unwrap();
                    }
                    bc
                } else {
                    self.emit_coerce(raw, &ty, &TypeExpr::U64)
                };
                let s1 = self.fresh_reg("hs1");
                let x1 = self.fresh_reg("hx1");
                let m1 = self.fresh_reg("hm1");
                let s2 = self.fresh_reg("hs2");
                let x2 = self.fresh_reg("hx2");
                writeln!(self.body, "  {} = lshr i64 {}, 30\n  {} = xor i64 {}, {}\n  {} = mul i64 {}, -4658895280553007687", s1, u, x1, u, s1, m1, x1).unwrap();
                writeln!(self.body, "  {} = lshr i64 {}, 27\n  {} = xor i64 {}, {}", s2, m1, x2, m1, s2).unwrap();
                return (x2, TypeExpr::U64);
            }
        }
        if let Some(mty) = callee.strip_prefix("eq_key__") {
            let ty = parse_mangled_type(mty);
            if args.len() >= 2 {
                let (ap, _) = self.emit_expr(&args[0].1);
                let (bp, _) = self.emit_expr(&args[1].1);
                if ty == TypeExpr::Named("String".into()) {
                    self.uses_memcmp = true;
                    let la_p = self.fresh_reg("eqla_p");
                    let lb_p = self.fresh_reg("eqlb_p");
                    let la = self.fresh_reg("eqla");
                    let lb = self.fresh_reg("eqlb");
                    let len_eq = self.fresh_reg("eql");
                    let res_slot = self.fresh_reg("eqres");
                    self.emit_alloca(&res_slot, "i1", 1);
                    let cmp_lbl = self.fresh_label("eq.cmp");
                    let done_lbl = self.fresh_label("eq.done");
                    writeln!(self.body, "  {} = getelementptr inbounds %struct.String, ptr {}, i32 0, i32 1\n  {} = load i64, ptr {}", la_p, ap, la, la_p).unwrap();
                    writeln!(self.body, "  {} = getelementptr inbounds %struct.String, ptr {}, i32 0, i32 1\n  {} = load i64, ptr {}", lb_p, bp, lb, lb_p).unwrap();
                    writeln!(self.body, "  {} = icmp eq i64 {}, {}\n  store i1 0, ptr {}\n  br i1 {}, label %{}, label %{}\n{}:", len_eq, la, lb, res_slot, len_eq, cmp_lbl, done_lbl, cmp_lbl).unwrap();
                    let da_p = self.fresh_reg("eqda_p");
                    let db_p = self.fresh_reg("eqdb_p");
                    let da = self.fresh_reg("eqda");
                    let db = self.fresh_reg("eqdb");
                    let mc = self.fresh_reg("eqmc");
                    let ok = self.fresh_reg("eqok");
                    let zchk = self.fresh_reg("eqz");
                    let nz_lbl = self.fresh_label("eq.nz");
                    writeln!(self.body, "  {} = icmp eq i64 {}, 0\n  store i1 1, ptr {}\n  br i1 {}, label %{}, label %{}\n{}:", zchk, la, res_slot, zchk, done_lbl, nz_lbl, nz_lbl).unwrap();
                    writeln!(self.body, "  {} = getelementptr inbounds %struct.String, ptr {}, i32 0, i32 0\n  {} = load ptr, ptr {}", da_p, ap, da, da_p).unwrap();
                    writeln!(self.body, "  {} = getelementptr inbounds %struct.String, ptr {}, i32 0, i32 0\n  {} = load ptr, ptr {}", db_p, bp, db, db_p).unwrap();
                    writeln!(self.body, "  {} = call i32 @memcmp(ptr {}, ptr {}, i64 {})\n  {} = icmp eq i32 {}, 0\n  store i1 {}, ptr {}\n  br label %{}\n{}:", mc, da, db, la, ok, mc, ok, res_slot, done_lbl, done_lbl).unwrap();
                    let final_v = self.fresh_reg("eqf");
                    writeln!(self.body, "  {} = load i1, ptr {}", final_v, res_slot).unwrap();
                    return (final_v, TypeExpr::Bool);
                }
                let av = self.fresh_reg("eqa");
                let bv = self.fresh_reg("eqb");
                let res = self.fresh_reg("eqr");
                writeln!(self.body, "  {} = load {}, ptr {}\n  {} = load {}, ptr {}", av, ty.to_llvm(), ap, bv, ty.to_llvm(), bp).unwrap();
                if ty.is_float() {
                    writeln!(self.body, "  {} = fcmp oeq {} {}, {}", res, ty.to_llvm(), av, bv).unwrap();
                } else {
                    writeln!(self.body, "  {} = icmp eq {} {}, {}", res, ty.to_llvm(), av, bv).unwrap();
                }
                return (res, TypeExpr::Bool);
            }
        }
        if let Some(mty) = callee.strip_prefix("type_name__") {
            let (sg, _) = self.intern_string(mty);
            let len = mty.len();
            let p0 = self.fresh_reg("tn0");
            let p1 = self.fresh_reg("tn1");
            writeln!(self.body, "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0", p0, sg).unwrap();
            writeln!(self.body, "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1", p1, p0, len).unwrap();
            return (p1, TypeExpr::StrSlice);
        }
        if let Some(mty) = callee.strip_prefix("field_count__") {
            let count = self.structs.get(mty).map(|s| s.fields.len()).unwrap_or(0);
            return (count.to_string(), TypeExpr::I64);
        }

        // Indirect call via local function-pointer variable
        if let Some(lv) = self.locals.get(callee).cloned() {
            if let TypeExpr::FnPtr { params, ret } = lv.ty {
                let fp = self.fresh_reg("fpload");
                writeln!(self.body, "  {} = load ptr, ptr {}, align 8", fp, lv.ptr_reg).unwrap();
                let mut arg_strs = Vec::new();
                for (i, (_, a)) in args.iter().enumerate() {
                    let (ar, at) = self.emit_expr(a);
                    if let Some(pt) = params.get(i) {
                        let ac = self.emit_coerce(ar, &at, pt);
                        arg_strs.push(format!("{} {}", pt.to_llvm(), ac));
                    } else {
                        arg_strs.push(format!("{} {}", at.to_llvm(), ar));
                    }
                }
                if *ret == TypeExpr::Void {
                    writeln!(self.body, "  call void {}({})", fp, arg_strs.join(", ")).unwrap();
                    return ("0".into(), TypeExpr::Void);
                }
                let dst = self.fresh_reg("icall");
                writeln!(self.body, "  {} = call {} {}({})", dst, ret.to_llvm(), fp, arg_strs.join(", ")).unwrap();
                return (dst, *ret);
            }
        }

        // Fold pure integer calls at compile time using ComptimeEvaluator!
        if let Some(folded) = self.try_fold_comptime_call(callee, args) {
            let ret_ty = self.fn_sigs.get(callee).map(|s| s.ret_type.clone()).unwrap_or(TypeExpr::I64);
            return (folded.to_string(), ret_ty);
        }

        let sig = self.fn_sigs.get(callee).cloned();
        let mut arg_strs = Vec::new();
        for (i, (_lbl, a)) in args.iter().enumerate() {
            let (ar, at) = self.emit_expr(a);
            if let Some(ref s) = sig {
                if i < s.params.len() {
                    let pt = &s.params[i].1;
                    if self.is_droppable_ty(pt) {
                        self.mark_moved(a);
                    }
                    let ac = self.emit_coerce(ar, &at, pt);
                    arg_strs.push(format!("{} {}", pt.to_llvm(), ac));
                    continue;
                }
            }
            arg_strs.push(format!("{} {}", at.to_llvm(), ar));
        }

        let is_var = sig.as_ref().map(|s| s.is_variadic).unwrap_or(false);
        let var_sig = if is_var {
            let mut tys: Vec<String> = sig
                .as_ref()
                .unwrap()
                .params
                .iter()
                .map(|(_, t)| t.to_llvm())
                .collect();
            tys.push("...".into());
            format!(" ({})", tys.join(", "))
        } else {
            String::new()
        };

        let ret_ty = sig.map(|s| s.ret_type).unwrap_or(TypeExpr::I64);
        if ret_ty == TypeExpr::Void {
            writeln!(self.body, "  call void{} @{}({})", var_sig, callee, arg_strs.join(", ")).unwrap();
            ("0".into(), TypeExpr::Void)
        } else {
            let dst = self.fresh_reg("call");
            writeln!(self.body, "  {} = call {}{} @{}({})", dst, ret_ty.to_llvm(), var_sig, callee, arg_strs.join(", ")).unwrap();
            (dst, ret_ty)
        }
    }

    fn try_resolve_bitpacked_base(&mut self, base: &Expr) -> Option<(String, String)> {
        if let Expr::Ident(name) = base {
            if let Some(lv) = self.locals.get(name).cloned() {
                match lv.ty {
                    TypeExpr::Named(sn) if self.packed_layouts.contains_key(&sn) => {
                        return Some((lv.ptr_reg, sn));
                    }
                    TypeExpr::Ptr(inner) => {
                        if let TypeExpr::Named(sn) = *inner {
                            if self.packed_layouts.contains_key(&sn) {
                                let lp = self.fresh_reg("bfp");
                                writeln!(self.body, "  {} = load ptr, ptr {}, align 8", lp, lv.ptr_reg).unwrap();
                                return Some((lp, sn));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        None
    }

    fn emit_slice_expr(&mut self, base: &Expr, start: Option<&Expr>, end: Option<&Expr>) -> (String, TypeExpr) {
        let (bptr, base_len_opt, elem_ty, is_str, is_mut) = match base {
            Expr::Ident(_) | Expr::Field { .. } | Expr::Index { .. } => {
                let (lp, lt) = self.emit_lvalue_ptr(base);
                match lt {
                    TypeExpr::Array { elem, len, .. } => {
                        (lp, Some(len.to_string()), *elem, false, false)
                    }
                    TypeExpr::Slice { elem, is_mut } => {
                        let sv = self.fresh_reg("slv");
                        let sp = self.fresh_reg("slp");
                        let sl = self.fresh_reg("sll");
                        writeln!(self.body, "  {} = load {{ ptr, i64 }}, ptr {}, align 8", sv, lp).unwrap();
                        writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 0", sp, sv).unwrap();
                        writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 1", sl, sv).unwrap();
                        (sp, Some(sl), *elem, false, is_mut)
                    }
                    TypeExpr::StrSlice => {
                        let sv = self.fresh_reg("ssv");
                        let sp = self.fresh_reg("ssp");
                        let sl = self.fresh_reg("ssl");
                        writeln!(self.body, "  {} = load {{ ptr, i64 }}, ptr {}, align 8", sv, lp).unwrap();
                        writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 0", sp, sv).unwrap();
                        writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 1", sl, sv).unwrap();
                        (sp, Some(sl), TypeExpr::U8, true, false)
                    }
                    TypeExpr::Ptr(elem) => {
                        let p = self.fresh_reg("slpr");
                        writeln!(self.body, "  {} = load ptr, ptr {}, align 8", p, lp).unwrap();
                        (p, None, *elem, false, false)
                    }
                    other => {
                        self.record_ice(format!("Cannot slice {:?}", other));
                        return ("zeroinitializer".into(), TypeExpr::Slice { elem: Box::new(TypeExpr::U8), is_mut: false });
                    }
                }
            }
            _ => {
                let (bv, bt) = self.emit_expr(base);
                match bt {
                    TypeExpr::StrSlice => {
                        let sp = self.fresh_reg("ssp");
                        let sl = self.fresh_reg("ssl");
                        writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 0", sp, bv).unwrap();
                        writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 1", sl, bv).unwrap();
                        (sp, Some(sl), TypeExpr::U8, true, false)
                    }
                    TypeExpr::Slice { elem, is_mut } => {
                        let sp = self.fresh_reg("slp");
                        let sl = self.fresh_reg("sll");
                        writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 0", sp, bv).unwrap();
                        writeln!(self.body, "  {} = extractvalue {{ ptr, i64 }} {}, 1", sl, bv).unwrap();
                        (sp, Some(sl), *elem, false, is_mut)
                    }
                    TypeExpr::Ptr(elem) => {
                        let sl_len = self.str_lens.get(&bv).map(|l| l.to_string());
                        (bv, sl_len, *elem, false, false)
                    }
                    other => {
                        self.record_ice(format!("Cannot slice {:?}", other));
                        return ("zeroinitializer".into(), TypeExpr::Slice { elem: Box::new(TypeExpr::U8), is_mut: false });
                    }
                }
            }
        };

        let lo = if let Some(s) = start {
            let (sr, st) = self.emit_expr(s);
            self.emit_coerce(sr, &st, &TypeExpr::I64)
        } else {
            "0".to_string()
        };
        let hi = if let Some(e) = end {
            let (er, et) = self.emit_expr(e);
            self.emit_coerce(er, &et, &TypeExpr::I64)
        } else if let Some(ref bl) = base_len_opt {
            bl.clone()
        } else {
            "0".to_string()
        };

        if let Some(ref bl) = base_len_opt {
            let bad_order = self.fresh_reg("slbad");
            writeln!(self.body, "  {} = icmp ugt i64 {}, {}", bad_order, lo, hi).unwrap();
            self.emit_ub_trap(&bad_order, "E0702", "Invalid slice range (start > end)");
            let bad_hi = self.fresh_reg("slhi");
            writeln!(self.body, "  {} = icmp ugt i64 {}, {}", bad_hi, hi, bl).unwrap();
            self.emit_ub_trap(&bad_hi, "E0702", "Slice end out of bounds");
        } else {
            let bad_lo = self.fresh_reg("sllo_neg");
            writeln!(self.body, "  {} = icmp slt i64 {}, 0", bad_lo, lo).unwrap();
            self.emit_ub_trap(&bad_lo, "E0702", "Invalid slice range (negative start)");
            let bad_order = self.fresh_reg("slbad");
            writeln!(self.body, "  {} = icmp ugt i64 {}, {}", bad_order, lo, hi).unwrap();
            self.emit_ub_trap(&bad_order, "E0702", "Invalid slice range (start > end)");
        }

        let new_len = self.fresh_reg("sllen");
        let new_ptr = self.fresh_reg("slptr");
        let p0 = self.fresh_reg("slpack0");
        let p1 = self.fresh_reg("slpack1");
        writeln!(self.body, "  {} = sub i64 {}, {}", new_len, hi, lo).unwrap();
        writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i64 {}", new_ptr, elem_ty.to_llvm(), bptr, lo).unwrap();
        writeln!(self.body, "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0", p0, new_ptr).unwrap();
        writeln!(self.body, "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1", p1, p0, new_len).unwrap();
        let ret_ty = if is_str {
            TypeExpr::StrSlice
        } else {
            TypeExpr::Slice { elem: Box::new(elem_ty), is_mut }
        };
        (p1, ret_ty)
    }

    fn expr_matrix_info(&self, expr: &Expr) -> Option<TypeExpr> {
        match expr {
            Expr::Ident(name) => {
                if let Some(lv) = self.locals.get(name) {
                    if matches!(lv.ty, TypeExpr::Matrix { .. }) {
                        return Some(lv.ty.clone());
                    }
                }
                if let Some(gt) = self.globals.get(name) {
                    if matches!(gt, TypeExpr::Matrix { .. }) {
                        return Some(gt.clone());
                    }
                }
                None
            }
            _ => None,
        }
    }

    fn try_emit_matrix_mul(&mut self, lhs: &Expr, rhs: &Expr) -> Option<(String, TypeExpr)> {
        let lt_info = self.expr_matrix_info(lhs)?;
        let rt_info = self.expr_matrix_info(rhs)?;
        let (TypeExpr::Matrix { elem: el_a, rows: m, cols: k, col_major: cm_a, .. },
             TypeExpr::Matrix { rows: k2, cols: n, col_major: cm_b, .. }) = (lt_info, rt_info)
        else {
            return None;
        };
        if k != k2 {
            self.record_ice(format!("Matrix shape mismatch in @: [{}, {}] @ [{}, {}]", m, k, k2, n));
            return Some(("zeroinitializer".into(), TypeExpr::Matrix { elem: el_a, rows: m, cols: n, rows_const: None, cols_const: None, col_major: cm_a }));
        }
        let (aptr, _) = self.emit_lvalue_ptr(lhs);
        let (bptr, _) = self.emit_lvalue_ptr(rhs);
        let out_ty = TypeExpr::Matrix {
            elem: el_a.clone(),
            rows: m,
            cols: n,
            rows_const: None,
            cols_const: None,
            col_major: cm_a,
        };
        let out_llvm = out_ty.to_llvm();
        let out_ptr = self.fresh_reg("mmout");
        self.emit_alloca(&out_ptr, &out_llvm, 32);
        let el_llvm = el_a.to_llvm();
        let zero_lit = if el_a.is_float() { "0.0" } else { "0" };

        // Fast SIMD path for square f64 matrices with matching layout
        if m == k && k == n && *el_a == TypeExpr::F64 && cm_a == cm_b {
            for idx in 0..(m * n) {
                let p = self.fresh_reg("mmz");
                writeln!(self.body, "  {} = getelementptr inbounds double, ptr {}, i64 {}\n  store double 0.0, ptr {}", p, out_ptr, idx, p).unwrap();
            }
            self.uses_fmuladd = true;
            if cm_a {
                writeln!(self.body, "  call void @__fef9_matmul_f64_simd(ptr {}, ptr {}, ptr {}, i64 {})", aptr, bptr, out_ptr, m).unwrap();
            } else {
                writeln!(self.body, "  call void @__fef9_matmul_f64_simd(ptr {}, ptr {}, ptr {}, i64 {})", bptr, aptr, out_ptr, m).unwrap();
            }
            let res = self.fresh_reg("mmres");
            writeln!(self.body, "  {} = load {}, ptr {}, align 8", res, out_llvm, out_ptr).unwrap();
            return Some((res, out_ty));
        }

        // General MxK @ KxN triple-loop respecting row-major / column-major layout
        let i_slot = self.fresh_reg("mmi");
        let j_slot = self.fresh_reg("mmj");
        let p_slot = self.fresh_reg("mmp");
        let acc_slot = self.fresh_reg("mmacc");
        self.emit_alloca(&i_slot, "i64", 8);
        self.emit_alloca(&j_slot, "i64", 8);
        self.emit_alloca(&p_slot, "i64", 8);
        self.emit_alloca(&acc_slot, &el_llvm, 8);

        let ic = self.fresh_label("mm.ic");
        let ib = self.fresh_label("mm.ib");
        let is = self.fresh_label("mm.is");
        let jc = self.fresh_label("mm.jc");
        let jb = self.fresh_label("mm.jb");
        let js = self.fresh_label("mm.js");
        let pc = self.fresh_label("mm.pc");
        let pb = self.fresh_label("mm.pb");
        let jend = self.fresh_label("mm.jend");
        let done = self.fresh_label("mm.done");

        writeln!(self.body, "  store i64 0, ptr {}\n  br label %{}\n{}:", i_slot, ic, ic).unwrap();
        let iv = self.fresh_reg("iv");
        let icm = self.fresh_reg("icm");
        writeln!(self.body, "  {} = load i64, ptr {}\n  {} = icmp slt i64 {}, {}\n  br i1 {}, label %{}, label %{}\n{}:", iv, i_slot, icm, iv, m, icm, ib, done, ib).unwrap();
        writeln!(self.body, "  store i64 0, ptr {}\n  br label %{}\n{}:", j_slot, jc, jc).unwrap();
        let jv = self.fresh_reg("jv");
        let jcm = self.fresh_reg("jcm");
        writeln!(self.body, "  {} = load i64, ptr {}\n  {} = icmp slt i64 {}, {}\n  br i1 {}, label %{}, label %{}\n{}:", jv, j_slot, jcm, jv, n, jcm, jb, is, jb).unwrap();
        writeln!(self.body, "  store {} {}, ptr {}\n  store i64 0, ptr {}\n  br label %{}\n{}:", el_llvm, zero_lit, acc_slot, p_slot, pc, pc).unwrap();
        let pv = self.fresh_reg("pv");
        let pcm = self.fresh_reg("pcm");
        writeln!(self.body, "  {} = load i64, ptr {}\n  {} = icmp slt i64 {}, {}\n  br i1 {}, label %{}, label %{}\n{}:", pv, p_slot, pcm, pv, k, pcm, pb, jend, pb).unwrap();

        let ai = self.fresh_reg("ai");
        let bi = self.fresh_reg("bi");
        let a_off_mul = self.fresh_reg("aom");
        let b_off_mul = self.fresh_reg("bom");
        if cm_a {
            writeln!(self.body, "  {} = mul i64 {}, {}\n  {} = add i64 {}, {}", a_off_mul, pv, m, ai, a_off_mul, iv).unwrap();
        } else {
            writeln!(self.body, "  {} = mul i64 {}, {}\n  {} = add i64 {}, {}", a_off_mul, iv, k, ai, a_off_mul, pv).unwrap();
        }
        if cm_b {
            writeln!(self.body, "  {} = mul i64 {}, {}\n  {} = add i64 {}, {}", b_off_mul, jv, k, bi, b_off_mul, pv).unwrap();
        } else {
            writeln!(self.body, "  {} = mul i64 {}, {}\n  {} = add i64 {}, {}", b_off_mul, pv, n, bi, b_off_mul, jv).unwrap();
        }
        let ap = self.fresh_reg("ap");
        let bp = self.fresh_reg("bp");
        let av = self.fresh_reg("av");
        let bv = self.fresh_reg("bv");
        let accv = self.fresh_reg("accv");
        let prod = self.fresh_reg("prod");
        let sum = self.fresh_reg("sum");
        writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i64 {}\n  {} = load {}, ptr {}", ap, el_llvm, aptr, ai, av, el_llvm, ap).unwrap();
        writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i64 {}\n  {} = load {}, ptr {}", bp, el_llvm, bptr, bi, bv, el_llvm, bp).unwrap();
        writeln!(self.body, "  {} = load {}, ptr {}", accv, el_llvm, acc_slot).unwrap();
        if el_a.is_float() {
            writeln!(self.body, "  {} = fmul {} {}, {}\n  {} = fadd {} {}, {}", prod, el_llvm, av, bv, sum, el_llvm, accv, prod).unwrap();
        } else {
            writeln!(self.body, "  {} = mul {} {}, {}\n  {} = add {} {}, {}", prod, el_llvm, av, bv, sum, el_llvm, accv, prod).unwrap();
        }
        let pnx = self.fresh_reg("pnx");
        writeln!(self.body, "  store {} {}, ptr {}\n  {} = add i64 {}, 1\n  store i64 {}, ptr {}\n  br label %{}", el_llvm, sum, acc_slot, pnx, pv, pnx, p_slot, pc).unwrap();

        let oi = self.fresh_reg("oi");
        let o_off_mul = self.fresh_reg("oom");
        writeln!(self.body, "{}:", jend).unwrap();
        if cm_a {
            writeln!(self.body, "  {} = mul i64 {}, {}\n  {} = add i64 {}, {}", o_off_mul, jv, m, oi, o_off_mul, iv).unwrap();
        } else {
            writeln!(self.body, "  {} = mul i64 {}, {}\n  {} = add i64 {}, {}", o_off_mul, iv, n, oi, o_off_mul, jv).unwrap();
        }
        let op = self.fresh_reg("op");
        let final_acc = self.fresh_reg("facc");
        writeln!(self.body, "  {} = load {}, ptr {}\n  {} = getelementptr inbounds {}, ptr {}, i64 {}\n  store {} {}, ptr {}\n  br label %{}", final_acc, el_llvm, acc_slot, op, el_llvm, out_ptr, oi, el_llvm, final_acc, op, js).unwrap();

        let jnx = self.fresh_reg("jnx");
        writeln!(self.body, "{}:\n  {} = add i64 {}, 1\n  store i64 {}, ptr {}\n  br label %{}", js, jnx, jv, jnx, j_slot, jc).unwrap();
        let inx = self.fresh_reg("inx");
        writeln!(self.body, "{}:\n  {} = add i64 {}, 1\n  store i64 {}, ptr {}\n  br label %{}\n{}:", is, inx, iv, inx, i_slot, ic, done).unwrap();

        let res = self.fresh_reg("mmres");
        writeln!(self.body, "  {} = load {}, ptr {}, align 8", res, out_llvm, out_ptr).unwrap();
        Some((res, out_ty))
    }

    fn emit_enum_lit(
        &mut self,
        enum_name: Option<&str>,
        variant: &str,
        tuple_args: &[Expr],
        struct_fields: &[(String, Expr)],
    ) -> (String, TypeExpr) {
        let Some(ename) = enum_name else {
            self.record_ice(format!("Unresolved enum variant `{}`", variant));
            return ("0".into(), TypeExpr::I64);
        };
        if let Some(edecl) = self.tagged_enums.get(ename).cloned() {
            let Some((vidx, vdecl)) = edecl.variants.iter().enumerate().find(|(_, v)| v.name == variant) else {
                self.record_ice(format!("Unknown variant `{}::{}`", ename, variant));
                return ("0".into(), TypeExpr::I64);
            };
            let st_llvm = format!("%struct.{}", ename);
            let slot = self.fresh_reg("enum.slot");
            self.emit_alloca(&slot, &st_llvm, 8);
            writeln!(self.body, "  store {} zeroinitializer, ptr {}, align 8", st_llvm, slot).unwrap();
            let tag_p = self.fresh_reg("enum.tagp");
            writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 0", tag_p, st_llvm, slot).unwrap();
            writeln!(self.body, "  store i64 {}, ptr {}, align 8", vidx, tag_p).unwrap();

            match &vdecl.payload {
                VariantPayload::Unit => {}
                VariantPayload::Tuple(pts) => {
                    let pay_llvm = format!("{{ {} }}", pts.iter().map(TypeExpr::to_llvm).collect::<Vec<_>>().join(", "));
                    let pay_p = self.fresh_reg("enum.payp");
                    writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 1", pay_p, st_llvm, slot).unwrap();
                    for (i, (arg_e, pt)) in tuple_args.iter().zip(pts.iter()).enumerate() {
                        let (vr, vt) = self.emit_expr(arg_e);
                        if self.is_droppable_ty(pt) || self.is_droppable_ty(&vt) {
                            self.mark_moved(arg_e);
                        }
                        let vc = self.emit_coerce(vr, &vt, pt);
                        let fp = self.fresh_reg("enum.fp");
                        writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 {}", fp, pay_llvm, pay_p, i).unwrap();
                        writeln!(self.body, "  store {} {}, ptr {}", pt.to_llvm(), vc, fp).unwrap();
                    }
                }
                VariantPayload::Struct(pfs) => {
                    let pay_llvm = format!("{{ {} }}", pfs.iter().map(|f| f.ty.to_llvm()).collect::<Vec<_>>().join(", "));
                    let pay_p = self.fresh_reg("enum.payp");
                    writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 1", pay_p, st_llvm, slot).unwrap();
                    for (fname, fexpr) in struct_fields {
                        if let Some((i, fd)) = pfs.iter().enumerate().find(|(_, f)| f.name == *fname) {
                            let (vr, vt) = self.emit_expr(fexpr);
                            if self.is_droppable_ty(&fd.ty) || self.is_droppable_ty(&vt) {
                                self.mark_moved(fexpr);
                            }
                            let vc = self.emit_coerce(vr, &vt, &fd.ty);
                            let fp = self.fresh_reg("enum.fp");
                            writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 {}", fp, pay_llvm, pay_p, i).unwrap();
                            writeln!(self.body, "  store {} {}, ptr {}", fd.ty.to_llvm(), vc, fp).unwrap();
                        }
                    }
                }
            }
            let agg = self.fresh_reg("enum.val");
            writeln!(self.body, "  {} = load {}, ptr {}, align 8", agg, st_llvm, slot).unwrap();
            return (agg, TypeExpr::Named(ename.to_string()));
        }
        // Unit-only C-style enum
        let key = format!("{}::{}", ename, variant);
        let v = self.enums.get(&key).copied().unwrap_or(0);
        (v.to_string(), TypeExpr::I64)
    }

    fn emit_try_expr(&mut self, inner: &Expr) -> (String, TypeExpr) {
        let (vr, vt) = self.emit_expr(inner);
        let ename = match &vt {
            TypeExpr::Named(n) if self.tagged_enums.contains_key(n) => n.clone(),
            _ => {
                self.record_ice(format!("`?` operator requires tagged-union Option/Result, got {:?}", vt));
                return (vr, vt);
            }
        };
        let edecl = self.tagged_enums.get(&ename).cloned().unwrap();
        let st_llvm = format!("%struct.{}", ename);
        let slot = self.fresh_reg("try.slot");
        self.emit_alloca(&slot, &st_llvm, 8);
        writeln!(self.body, "  store {} {}, ptr {}, align 8", st_llvm, vr, slot).unwrap();
        let tag_p = self.fresh_reg("try.tagp");
        let tag = self.fresh_reg("try.tag");
        let is_ok = self.fresh_reg("try.ok");
        writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 0", tag_p, st_llvm, slot).unwrap();
        writeln!(self.body, "  {} = load i64, ptr {}, align 8", tag, tag_p).unwrap();
        writeln!(self.body, "  {} = icmp eq i64 {}, 0", is_ok, tag).unwrap();

        let ok_lbl = self.fresh_label("try.ok");
        let err_lbl = self.fresh_label("try.err");
        writeln!(self.body, "  br i1 {}, label %{}, label %{}\n{}:", is_ok, ok_lbl, err_lbl, err_lbl).unwrap();

        self.emit_drops_down_to(0);
        let ret_ty = self.cur_ret_ty.clone();
        if let TypeExpr::Named(ret_enum) = &ret_ty {
            if self.tagged_enums.contains_key(ret_enum) {
                let ret_llvm = format!("%struct.{}", ret_enum);
                let rslot = self.fresh_reg("try.ret");
                self.emit_alloca(&rslot, &ret_llvm, 8);
                writeln!(self.body, "  store {} zeroinitializer, ptr {}, align 8", ret_llvm, rslot).unwrap();
                let rtag_p = self.fresh_reg("try.rtagp");
                writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 0", rtag_p, ret_llvm, rslot).unwrap();
                writeln!(self.body, "  store i64 1, ptr {}, align 8", rtag_p).unwrap();
                // Copy Err(e) payload for Result
                if let Some(v1) = edecl.variants.get(1) {
                    if let VariantPayload::Tuple(pts) = &v1.payload {
                        if let Some(err_ty) = pts.first() {
                            let src_pay = self.fresh_reg("try.ep");
                            let ev = self.fresh_reg("try.ev");
                            let dst_pay = self.fresh_reg("try.dep");
                            writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 1", src_pay, st_llvm, slot).unwrap();
                            writeln!(self.body, "  {} = load {}, ptr {}", ev, err_ty.to_llvm(), src_pay).unwrap();
                            writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 1", dst_pay, ret_llvm, rslot).unwrap();
                            writeln!(self.body, "  store {} {}, ptr {}", err_ty.to_llvm(), ev, dst_pay).unwrap();
                        }
                    }
                }
                let rval = self.fresh_reg("try.rval");
                writeln!(self.body, "  {} = load {}, ptr {}, align 8", rval, ret_llvm, rslot).unwrap();
                writeln!(self.body, "  ret {} {}", ret_llvm, rval).unwrap();
            } else {
                writeln!(self.body, "  unreachable").unwrap();
            }
        } else {
            writeln!(self.body, "  unreachable").unwrap();
        }

        writeln!(self.body, "{}:", ok_lbl).unwrap();
        let ok_ty = edecl
            .variants
            .first()
            .and_then(|v| match &v.payload {
                VariantPayload::Tuple(ts) => ts.first().cloned(),
                _ => None,
            })
            .unwrap_or(TypeExpr::Void);
        if ok_ty == TypeExpr::Void {
            return ("0".into(), TypeExpr::Void);
        }
        let ok_pay = self.fresh_reg("try.okp");
        let ok_val = self.fresh_reg("try.okv");
        writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 1", ok_pay, st_llvm, slot).unwrap();
        writeln!(self.body, "  {} = load {}, ptr {}", ok_val, ok_ty.to_llvm(), ok_pay).unwrap();
        (ok_val, ok_ty)
    }

    fn emit_match(&mut self, expr: &Expr, arms: &[MatchArm], need_value: bool) -> (bool, Option<(String, TypeExpr)>) {
        let (val_r, val_t) = self.emit_expr(expr);
        let tagged_opt = match &val_t {
            TypeExpr::Named(n) => self.tagged_enums.get(n).cloned(),
            _ => None,
        };

        let (scrut_slot_opt, tag_opt, scrut_llvm) = if let Some(ref _edecl) = tagged_opt {
            let sllvm = val_t.to_llvm();
            let slot = self.fresh_reg("mslot");
            self.emit_alloca(&slot, &sllvm, 8);
            writeln!(self.body, "  store {} {}, ptr {}, align 8", sllvm, val_r, slot).unwrap();
            let tp = self.fresh_reg("mtagp");
            let tv = self.fresh_reg("mtag");
            writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 0", tp, sllvm, slot).unwrap();
            writeln!(self.body, "  {} = load i64, ptr {}, align 8", tv, tp).unwrap();
            (Some(slot), Some(tv), sllvm)
        } else {
            (None, None, val_t.to_llvm())
        };

        // Pre-allocate result slot for value-returning match expressions
        let mut res_slot_opt: Option<(String, TypeExpr)> = None;
        let end_lbl = self.fresh_label("match.end");
        let mut all_term = true;
        let mut saw_unconditional = false;

        for arm in arms {
            let mut saved_locals: Vec<(String, Option<LocalVar>)> = Vec::new();
            let bind_local = |this: &mut Self, saved: &mut Vec<(String, Option<LocalVar>)>, name: &str, ty: TypeExpr, reg: String| {
                if name == "_" { return; }
                let slot = this.fresh_reg(name);
                this.emit_alloca(&slot, &ty.to_llvm(), 8);
                writeln!(this.body, "  store {} {}, ptr {}", ty.to_llvm(), reg, slot).unwrap();
                let prev = this.locals.insert(name.to_string(), LocalVar { ptr_reg: slot, ty, is_ssa_val: false });
                saved.push((name.to_string(), prev));
            };

            let arm_lbl = self.fresh_label("match.arm");
            let next_lbl = self.fresh_label("match.next");
            let mut conditional = false;

            match &arm.pat {
                Pattern::Wildcard => {
                    if arm.guard.is_none() {
                        saw_unconditional = true;
                    }
                    writeln!(self.body, "  br label %{}\n{}:", arm_lbl, arm_lbl).unwrap();
                }
                Pattern::Binding(b) => {
                    bind_local(self, &mut saved_locals, b, val_t.clone(), val_r.clone());
                    if arm.guard.is_none() {
                        saw_unconditional = true;
                    }
                    writeln!(self.body, "  br label %{}\n{}:", arm_lbl, arm_lbl).unwrap();
                }
                Pattern::Literal(pat_e) => {
                    let (pr, pt) = self.emit_expr(pat_e);
                    let pc = self.emit_coerce(pr, &pt, &val_t);
                    let cmp = self.fresh_reg("mcmp");
                    writeln!(self.body, "  {} = icmp eq {} {}, {}", cmp, scrut_llvm, val_r, pc).unwrap();
                    writeln!(self.body, "  br i1 {}, label %{}, label %{}\n{}:", cmp, arm_lbl, next_lbl, arm_lbl).unwrap();
                    conditional = true;
                }
                Pattern::Variant { variant, bindings, field_bindings, .. } => {
                    if let (Some(edecl), Some(scrut_slot), Some(tag_r)) = (&tagged_opt, &scrut_slot_opt, &tag_opt) {
                        if let Some((vidx, vdecl)) = edecl.variants.iter().enumerate().find(|(_, v)| v.name == *variant) {
                            let cmp = self.fresh_reg("mvtag");
                            writeln!(self.body, "  {} = icmp eq i64 {}, {}", cmp, tag_r, vidx).unwrap();
                            writeln!(self.body, "  br i1 {}, label %{}, label %{}\n{}:", cmp, arm_lbl, next_lbl, arm_lbl).unwrap();
                            conditional = true;
                            match &vdecl.payload {
                                VariantPayload::Tuple(pts) => {
                                    let pay_llvm = format!("{{ {} }}", pts.iter().map(TypeExpr::to_llvm).collect::<Vec<_>>().join(", "));
                                    let pay_p = self.fresh_reg("mpay");
                                    writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 1", pay_p, scrut_llvm, scrut_slot).unwrap();
                                    for (i, (b, pt)) in bindings.iter().zip(pts.iter()).enumerate() {
                                        if b == "_" { continue; }
                                        let fp = self.fresh_reg("mfp");
                                        let fv = self.fresh_reg("mfv");
                                        writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 {}", fp, pay_llvm, pay_p, i).unwrap();
                                        writeln!(self.body, "  {} = load {}, ptr {}", fv, pt.to_llvm(), fp).unwrap();
                                        bind_local(self, &mut saved_locals, b, pt.clone(), fv);
                                    }
                                }
                                VariantPayload::Struct(pfs) => {
                                    let pay_llvm = format!("{{ {} }}", pfs.iter().map(|f| f.ty.to_llvm()).collect::<Vec<_>>().join(", "));
                                    let pay_p = self.fresh_reg("mpay");
                                    writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 1", pay_p, scrut_llvm, scrut_slot).unwrap();
                                    for (fname, bname) in field_bindings {
                                        if bname == "_" { continue; }
                                        if let Some((i, fd)) = pfs.iter().enumerate().find(|(_, f)| f.name == *fname) {
                                            let fp = self.fresh_reg("mfp");
                                            let fv = self.fresh_reg("mfv");
                                            writeln!(self.body, "  {} = getelementptr inbounds {}, ptr {}, i32 0, i32 {}", fp, pay_llvm, pay_p, i).unwrap();
                                            writeln!(self.body, "  {} = load {}, ptr {}", fv, fd.ty.to_llvm(), fp).unwrap();
                                            bind_local(self, &mut saved_locals, bname, fd.ty.clone(), fv);
                                        }
                                    }
                                }
                                VariantPayload::Unit => {}
                            }
                        } else {
                            self.record_ice(format!("Unknown variant `{}` in match on `{}`", variant, edecl.name));
                            writeln!(self.body, "  br label %{}\n{}:", next_lbl, arm_lbl).unwrap();
                            conditional = true;
                        }
                    } else {
                        // Unit-only enum pattern matching
                        let pat_val = match &arm.pat {
                            Pattern::Variant { enum_name: Some(en), variant: vn, .. } => {
                                self.enums.get(&format!("{}::{}", en, vn)).copied().unwrap_or(0)
                            }
                            _ => 0,
                        };
                        let cmp = self.fresh_reg("mucmp");
                        writeln!(self.body, "  {} = icmp eq {} {}, {}", cmp, scrut_llvm, val_r, pat_val).unwrap();
                        writeln!(self.body, "  br i1 {}, label %{}, label %{}\n{}:", cmp, arm_lbl, next_lbl, arm_lbl).unwrap();
                        conditional = true;
                    }
                }
            }

            if let Some(ref g) = arm.guard {
                let (gr, gt) = self.emit_expr(g);
                let gb = self.emit_coerce(gr, &gt, &TypeExpr::Bool);
                let gok = self.fresh_label("mguard.ok");
                writeln!(self.body, "  br i1 {}, label %{}, label %{}\n{}:", gb, gok, next_lbl, gok).unwrap();
                conditional = true;
            }

            let term = if need_value && !arm.body.is_empty() {
                let init_len = arm.body.len() - 1;
                let init_term = self.emit_block(&arm.body[..init_len]);
                if init_term {
                    true
                } else if let Stmt::Expr(last_e) = &arm.body[init_len] {
                    let (er, et) = self.emit_expr(last_e);
                    if res_slot_opt.is_none() {
                        let rs = self.fresh_reg("mres");
                        self.emit_alloca(&rs, &et.to_llvm(), 8);
                        res_slot_opt = Some((rs, et.clone()));
                    }
                    let (ref rs, ref rt) = res_slot_opt.as_ref().unwrap().clone();
                    let ec = self.emit_coerce(er, &et, rt);
                    writeln!(self.body, "  store {} {}, ptr {}", rt.to_llvm(), ec, rs).unwrap();
                    false
                } else {
                    self.emit_stmt(&arm.body[init_len])
                }
            } else {
                self.emit_block(&arm.body)
            };

            for (name, prev) in saved_locals.into_iter().rev() {
                if let Some(p) = prev {
                    self.locals.insert(name, p);
                } else {
                    self.locals.remove(&name);
                }
            }

            if !term {
                all_term = false;
                writeln!(self.body, "  br label %{}", end_lbl).unwrap();
            }
            if conditional {
                writeln!(self.body, "{}:", next_lbl).unwrap();
            }
            if saw_unconditional {
                break;
            }
        }

        if !saw_unconditional {
            all_term = false;
            writeln!(self.body, "  br label %{}", end_lbl).unwrap();
        }
        if !all_term {
            writeln!(self.body, "{}:", end_lbl).unwrap();
        }
        let val_out = if need_value && !all_term {
            if let Some((rs, rt)) = res_slot_opt {
                let d = self.fresh_reg("mout");
                writeln!(self.body, "  {} = load {}, ptr {}", d, rt.to_llvm(), rs).unwrap();
                Some((d, rt))
            } else {
                Some(("0".into(), TypeExpr::I64))
            }
        } else {
            None
        };
        (all_term, val_out)
    }
}

fn collect_non_ssa_params(stmts: &[Stmt], out: &mut HashSet<String>) {
    for s in stmts {
        match s {
            Stmt::Let { value, .. } => collect_non_ssa_params_expr(value, out),
            Stmt::Assign { target, value, .. } => {
                if let Some(root) = assign_root_ident(target) {
                    out.insert(root.to_string());
                }
                collect_non_ssa_params_expr(target, out);
                collect_non_ssa_params_expr(value, out);
            }
            Stmt::Expr(e) | Stmt::Return(Some(e)) => collect_non_ssa_params_expr(e, out),
            Stmt::If { cond, then_body, else_body } => {
                collect_non_ssa_params_expr(cond, out);
                collect_non_ssa_params(then_body, out);
                collect_non_ssa_params(else_body, out);
            }
            Stmt::While { cond, body } => {
                collect_non_ssa_params_expr(cond, out);
                collect_non_ssa_params(body, out);
            }
            Stmt::Loop { body } | Stmt::Unsafe(body) => collect_non_ssa_params(body, out),
            Stmt::Arena { size_bytes, body, .. } => {
                collect_non_ssa_params_expr(size_bytes, out);
                collect_non_ssa_params(body, out);
            }
            Stmt::For { var, start, end, body } => {
                out.insert(var.clone());
                collect_non_ssa_params_expr(start, out);
                collect_non_ssa_params_expr(end, out);
                collect_non_ssa_params(body, out);
            }
            Stmt::Match { expr, arms } => {
                collect_non_ssa_params_expr(expr, out);
                for a in arms {
                    if let Pattern::Literal(ref p) = a.pat {
                        collect_non_ssa_params_expr(p, out);
                    }
                    if let Some(ref g) = a.guard {
                        collect_non_ssa_params_expr(g, out);
                    }
                    collect_non_ssa_params(&a.body, out);
                }
            }
            Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
        }
    }
}

fn assign_root_ident(e: &Expr) -> Option<&str> {
    match e {
        Expr::Ident(n) => Some(n.as_str()),
        Expr::Field { base, .. } | Expr::Index { base, .. } | Expr::MultiIndex { base, .. } => {
            assign_root_ident(base)
        }
        _ => None,
    }
}

fn collect_non_ssa_params_expr(expr: &Expr, out: &mut HashSet<String>) {
    match expr {
        Expr::Unary { op, operand } if *op == "&" || *op == "&mut" => {
            if let Some(root) = assign_root_ident(operand) {
                out.insert(root.to_string());
            }
            collect_non_ssa_params_expr(operand, out);
        }
        Expr::Unary { operand, .. } => collect_non_ssa_params_expr(operand, out),
        Expr::Binary { lhs, rhs, .. } => {
            collect_non_ssa_params_expr(lhs, out);
            collect_non_ssa_params_expr(rhs, out);
        }
        Expr::Cast { expr: inner, .. } | Expr::Try(inner) | Expr::Await(inner) => {
            collect_non_ssa_params_expr(inner, out);
        }
        Expr::Call { args, .. } => {
            for (_, a) in args {
                collect_non_ssa_params_expr(a, out);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            if let Some(root) = assign_root_ident(receiver) {
                out.insert(root.to_string());
            }
            collect_non_ssa_params_expr(receiver, out);
            for (_, a) in args {
                collect_non_ssa_params_expr(a, out);
            }
        }
        Expr::Field { base, .. } => {
            if let Some(root) = assign_root_ident(base) {
                out.insert(root.to_string());
            }
            collect_non_ssa_params_expr(base, out);
        }
        Expr::Index { base, index } => {
            if let Some(root) = assign_root_ident(base) {
                out.insert(root.to_string());
            }
            collect_non_ssa_params_expr(base, out);
            collect_non_ssa_params_expr(index, out);
        }
        Expr::Slice { base, start, end } => {
            if let Some(root) = assign_root_ident(base) {
                out.insert(root.to_string());
            }
            collect_non_ssa_params_expr(base, out);
            if let Some(s) = start {
                collect_non_ssa_params_expr(s, out);
            }
            if let Some(e) = end {
                collect_non_ssa_params_expr(e, out);
            }
        }
        Expr::MultiIndex { base, row, col } => {
            if let Some(root) = assign_root_ident(base) {
                out.insert(root.to_string());
            }
            collect_non_ssa_params_expr(base, out);
            collect_non_ssa_params_expr(row, out);
            collect_non_ssa_params_expr(col, out);
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_non_ssa_params_expr(v, out);
            }
        }
        Expr::EnumLit { tuple_args, struct_fields, .. } => {
            for a in tuple_args {
                collect_non_ssa_params_expr(a, out);
            }
            for (_, v) in struct_fields {
                collect_non_ssa_params_expr(v, out);
            }
        }
        Expr::Match { expr: scrut, arms } => {
            collect_non_ssa_params_expr(scrut, out);
            for a in arms {
                if let Pattern::Literal(ref p) = a.pat {
                    collect_non_ssa_params_expr(p, out);
                }
                if let Some(ref g) = a.guard {
                    collect_non_ssa_params_expr(g, out);
                }
                collect_non_ssa_params(&a.body, out);
            }
        }
        Expr::Closure { body, .. } => collect_non_ssa_params(body, out),
        Expr::ArrayLit(items) => {
            for it in items {
                collect_non_ssa_params_expr(it, out);
            }
        }
        Expr::ArrayRepeat { value, .. } => collect_non_ssa_params_expr(value, out),
        _ => {}
    }
}

fn compute_reachable_fns<'a>(program: &'a Program, all_fns: &[&'a FnDecl]) -> HashSet<String> {
    use std::collections::VecDeque;

    let mut fn_by_name: HashMap<&'a str, &'a FnDecl> = HashMap::with_capacity(all_fns.len());
    let mut method_to_fns: HashMap<&'a str, Vec<&'a str>> = HashMap::new();
    for &f in all_fns {
        fn_by_name.insert(f.name.as_str(), f);
        if let Some((_, m)) = f.name.rsplit_once("__") {
            method_to_fns.entry(m).or_default().push(f.name.as_str());
        }
    }
    let struct_by_name: HashMap<&'a str, &'a StructDecl> =
        program.structs.iter().map(|s| (s.name.as_str(), s)).collect();

    let mut reachable: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<&'a str> = VecDeque::new();
    let mut seen_structs: HashSet<&'a str> = HashSet::new();

    for &f in all_fns {
        if f.name == "main"
            || f.name == "kernel_main"
            || f.is_pub
            || f.is_no_mangle
            || f.is_export_c
            || f.is_test
        {
            if reachable.insert(f.name.clone()) {
                queue.push_back(f.name.as_str());
            }
        }
    }

    fn visit_ty<'a>(
        ty: &'a TypeExpr,
        struct_by_name: &HashMap<&'a str, &'a StructDecl>,
        fn_by_name: &HashMap<&'a str, &'a FnDecl>,
        seen_structs: &mut HashSet<&'a str>,
        reachable: &mut HashSet<String>,
        queue: &mut VecDeque<&'a str>,
    ) {
        match ty {
            TypeExpr::Named(n) => {
                if let Some(&sd) = struct_by_name.get(n.as_str()) {
                    if seen_structs.insert(sd.name.as_str()) {
                        let drop_name = format!("{}__drop", sd.name);
                        if let Some(&dfd) = fn_by_name.get(drop_name.as_str()) {
                            if reachable.insert(dfd.name.clone()) {
                                queue.push_back(dfd.name.as_str());
                            }
                        }
                        for fld in &sd.fields {
                            visit_ty(&fld.ty, struct_by_name, fn_by_name, seen_structs, reachable, queue);
                        }
                    }
                }
            }
            TypeExpr::Ptr(inner) => {
                visit_ty(inner, struct_by_name, fn_by_name, seen_structs, reachable, queue);
            }
            TypeExpr::Slice { elem, .. }
            | TypeExpr::Array { elem, .. }
            | TypeExpr::Matrix { elem, .. } => {
                visit_ty(elem, struct_by_name, fn_by_name, seen_structs, reachable, queue);
            }
            TypeExpr::FnPtr { params, ret } => {
                for p in params {
                    visit_ty(p, struct_by_name, fn_by_name, seen_structs, reachable, queue);
                }
                visit_ty(ret, struct_by_name, fn_by_name, seen_structs, reachable, queue);
            }
            TypeExpr::Generic { args, .. } => {
                for a in args {
                    visit_ty(a, struct_by_name, fn_by_name, seen_structs, reachable, queue);
                }
            }
            _ => {}
        }
    }

    fn visit_expr<'a>(
        e: &'a Expr,
        struct_by_name: &HashMap<&'a str, &'a StructDecl>,
        fn_by_name: &HashMap<&'a str, &'a FnDecl>,
        method_to_fns: &HashMap<&'a str, Vec<&'a str>>,
        seen_structs: &mut HashSet<&'a str>,
        reachable: &mut HashSet<String>,
        queue: &mut VecDeque<&'a str>,
    ) {
        match e {
            Expr::Ident(n) => {
                if let Some(&fd) = fn_by_name.get(n.as_str()) {
                    if reachable.insert(fd.name.clone()) {
                        queue.push_back(fd.name.as_str());
                    }
                }
            }
            Expr::Call { callee, args, type_args } => {
                if let Some(&fd) = fn_by_name.get(callee.as_str()) {
                    if reachable.insert(fd.name.clone()) {
                        queue.push_back(fd.name.as_str());
                    }
                }
                for ta in type_args {
                    visit_ty(ta, struct_by_name, fn_by_name, seen_structs, reachable, queue);
                }
                for (_, a) in args {
                    visit_expr(a, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
            }
            Expr::MethodCall { receiver, method, args } => {
                if let Some(cands) = method_to_fns.get(method.as_str()) {
                    for &cn in cands {
                        if let Some(&fd) = fn_by_name.get(cn) {
                            if reachable.insert(fd.name.clone()) {
                                queue.push_back(fd.name.as_str());
                            }
                        }
                    }
                }
                visit_expr(receiver, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                for (_, a) in args {
                    visit_expr(a, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
            }
            Expr::StructLit { name, fields, type_args } => {
                if let Some(&sd) = struct_by_name.get(name.as_str()) {
                    if seen_structs.insert(sd.name.as_str()) {
                        let drop_name = format!("{}__drop", sd.name);
                        if let Some(&dfd) = fn_by_name.get(drop_name.as_str()) {
                            if reachable.insert(dfd.name.clone()) {
                                queue.push_back(dfd.name.as_str());
                            }
                        }
                        for fld in &sd.fields {
                            visit_ty(&fld.ty, struct_by_name, fn_by_name, seen_structs, reachable, queue);
                        }
                    }
                }
                for ta in type_args {
                    visit_ty(ta, struct_by_name, fn_by_name, seen_structs, reachable, queue);
                }
                for (_, v) in fields {
                    visit_expr(v, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
            }
            Expr::EnumLit { tuple_args, struct_fields, type_args, .. } => {
                for ta in type_args {
                    visit_ty(ta, struct_by_name, fn_by_name, seen_structs, reachable, queue);
                }
                for a in tuple_args {
                    visit_expr(a, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
                for (_, v) in struct_fields {
                    visit_expr(v, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
            }
            Expr::Binary { lhs, rhs, .. } => {
                visit_expr(lhs, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                visit_expr(rhs, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
            }
            Expr::Unary { operand, .. } => {
                visit_expr(operand, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
            }
            Expr::Cast { expr: inner, ty } => {
                visit_expr(inner, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                visit_ty(ty, struct_by_name, fn_by_name, seen_structs, reachable, queue);
            }
            Expr::Try(inner) | Expr::Await(inner) => {
                visit_expr(inner, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
            }
            Expr::Field { base, .. } => {
                visit_expr(base, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
            }
            Expr::Index { base, index } => {
                visit_expr(base, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                visit_expr(index, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
            }
            Expr::Slice { base, start, end } => {
                visit_expr(base, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                if let Some(s) = start {
                    visit_expr(s, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
                if let Some(en) = end {
                    visit_expr(en, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
            }
            Expr::MultiIndex { base, row, col } => {
                visit_expr(base, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                visit_expr(row, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                visit_expr(col, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
            }
            Expr::Match { expr: scrut, arms } => {
                visit_expr(scrut, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                for a in arms {
                    if let Pattern::Literal(ref p) = a.pat {
                        visit_expr(p, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                    }
                    if let Some(ref g) = a.guard {
                        visit_expr(g, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                    }
                    visit_stmts(&a.body, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
            }
            Expr::Closure { body, .. } => {
                visit_stmts(body, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
            }
            Expr::ArrayLit(items) => {
                for it in items {
                    visit_expr(it, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
            }
            Expr::ArrayRepeat { value, .. } => {
                visit_expr(value, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
            }
            Expr::SizeOf(ty) => {
                visit_ty(ty, struct_by_name, fn_by_name, seen_structs, reachable, queue);
            }
            _ => {}
        }
    }

    fn visit_stmts<'a>(
        stmts: &'a [Stmt],
        struct_by_name: &HashMap<&'a str, &'a StructDecl>,
        fn_by_name: &HashMap<&'a str, &'a FnDecl>,
        method_to_fns: &HashMap<&'a str, Vec<&'a str>>,
        seen_structs: &mut HashSet<&'a str>,
        reachable: &mut HashSet<String>,
        queue: &mut VecDeque<&'a str>,
    ) {
        for s in stmts {
            match s {
                Stmt::Let { ty, value, .. } => {
                    if let Some(t) = ty {
                        visit_ty(t, struct_by_name, fn_by_name, seen_structs, reachable, queue);
                    }
                    visit_expr(value, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
                Stmt::Assign { target, value, .. } => {
                    visit_expr(target, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                    visit_expr(value, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
                Stmt::Expr(e) | Stmt::Return(Some(e)) => {
                    visit_expr(e, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
                Stmt::If { cond, then_body, else_body } => {
                    visit_expr(cond, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                    visit_stmts(then_body, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                    visit_stmts(else_body, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
                Stmt::While { cond, body } => {
                    visit_expr(cond, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                    visit_stmts(body, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
                Stmt::Loop { body } | Stmt::Unsafe(body) => {
                    visit_stmts(body, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
                Stmt::Arena { size_bytes, body, .. } => {
                    visit_expr(size_bytes, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                    visit_stmts(body, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
                Stmt::For { start, end, body, .. } => {
                    visit_expr(start, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                    visit_expr(end, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                    visit_stmts(body, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                }
                Stmt::Match { expr, arms } => {
                    visit_expr(expr, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                    for a in arms {
                        if let Pattern::Literal(ref p) = a.pat {
                            visit_expr(p, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                        }
                        if let Some(ref g) = a.guard {
                            visit_expr(g, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                        }
                        visit_stmts(&a.body, struct_by_name, fn_by_name, method_to_fns, seen_structs, reachable, queue);
                    }
                }
                Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
            }
        }
    }

    while let Some(name) = queue.pop_front() {
        let Some(&fd) = fn_by_name.get(name) else { continue };
        for (_, pt) in &fd.params {
            visit_ty(pt, &struct_by_name, &fn_by_name, &mut seen_structs, &mut reachable, &mut queue);
        }
        visit_ty(&fd.ret_type, &struct_by_name, &fn_by_name, &mut seen_structs, &mut reachable, &mut queue);
        for pc in &fd.pre_conds {
            visit_expr(pc, &struct_by_name, &fn_by_name, &method_to_fns, &mut seen_structs, &mut reachable, &mut queue);
        }
        for (_, pc) in &fd.post_conds {
            visit_expr(pc, &struct_by_name, &fn_by_name, &method_to_fns, &mut seen_structs, &mut reachable, &mut queue);
        }
        visit_stmts(&fd.stmts, &struct_by_name, &fn_by_name, &method_to_fns, &mut seen_structs, &mut reachable, &mut queue);
    }
    reachable
}

fn needs_monomorph(program: &Program) -> bool {
    if program.structs.iter().any(|s| !s.generics.is_empty() || s.is_json)
        || program.enums.iter().any(|e| !e.generics.is_empty())
        || program.functions.iter().any(|f| !f.generics.is_empty() || f.is_async)
        || program.impls.iter().any(|i| !i.generics.is_empty())
    {
        return true;
    }
    fn ty_needs_mono(t: &TypeExpr) -> bool {
        match t {
            TypeExpr::Generic { .. } | TypeExpr::FnPtr { .. } => true,
            TypeExpr::Named(n) => matches!(
                n.as_str(),
                "String" | "Box" | "Vec" | "HashMap" | "Option" | "Result"
                    | "Poll" | "YieldOnce" | "AtomicI64" | "AtomicBool"
                    | "MutexI64" | "Channel" | "JoinHandle"
            ),
            TypeExpr::Ptr(inner) | TypeExpr::Slice { elem: inner, .. } => ty_needs_mono(inner),
            TypeExpr::Array { elem, .. } | TypeExpr::Matrix { elem, .. } => ty_needs_mono(elem),
            _ => false,
        }
    }
    fn expr_needs_mono(e: &Expr) -> bool {
        match e {
            Expr::Closure { .. } | Expr::Await(_) => true,
            Expr::EnumLit { enum_name: Some(en), .. } => en == "Option" || en == "Result" || en == "Poll",
            Expr::Binary { lhs, rhs, .. } => expr_needs_mono(lhs) || expr_needs_mono(rhs),
            Expr::Unary { operand, .. } | Expr::Cast { expr: operand, .. } | Expr::Try(operand) => {
                expr_needs_mono(operand)
            }
            Expr::Call { callee, args, type_args } => {
                !type_args.is_empty()
                    || callee.contains("::")
                    || matches!(
                        callee.as_str(),
                        "type_name" | "field_count" | "ptr_read" | "ptr_write" | "drop_in_place" | "needs_drop"
                            | "slice_from_raw" | "hash_key" | "eq_key"
                            | "Some" | "None" | "Ok" | "Err" | "Ready" | "Pending" | "block_on"
                    )
                    || args.iter().any(|(_, a)| expr_needs_mono(a))
            }
            Expr::MethodCall { receiver, method, args } => {
                matches!(method.as_str(), "to_json" | "from_json" | "parse_json" | "json")
                    || expr_needs_mono(receiver)
                    || args.iter().any(|(_, a)| expr_needs_mono(a))
            }
            Expr::StructLit { fields, type_args, .. } => {
                !type_args.is_empty() || fields.iter().any(|(_, v)| expr_needs_mono(v))
            }
            Expr::Match { expr, arms } => expr_needs_mono(expr) || arms.iter().any(|a| stmts_need_mono(&a.body)),
            Expr::ArrayLit(elems) => elems.iter().any(expr_needs_mono),
            Expr::Index { base, index } => expr_needs_mono(base) || expr_needs_mono(index),
            Expr::Field { base, .. } => expr_needs_mono(base),
            _ => false,
        }
    }
    fn stmts_need_mono(stmts: &[Stmt]) -> bool {
        stmts.iter().any(|s| match s {
            Stmt::Let { ty: Some(t), .. } if ty_needs_mono(t) => true,
            Stmt::Let { value, .. } | Stmt::Assign { value, .. } | Stmt::Expr(value) | Stmt::Return(Some(value)) => {
                expr_needs_mono(value)
            }
            Stmt::If { cond, then_body, else_body } => {
                expr_needs_mono(cond) || stmts_need_mono(then_body) || stmts_need_mono(else_body)
            }
            Stmt::While { cond, body } => expr_needs_mono(cond) || stmts_need_mono(body),
            Stmt::Loop { body } | Stmt::Unsafe(body) | Stmt::Arena { body, .. } => stmts_need_mono(body),
            Stmt::For { start, end, body, .. } => {
                expr_needs_mono(start) || expr_needs_mono(end) || stmts_need_mono(body)
            }
            Stmt::Match { expr, arms } => expr_needs_mono(expr) || arms.iter().any(|a| stmts_need_mono(&a.body)),
            _ => false,
        })
    }
    program.structs.iter().any(|s| s.fields.iter().any(|f| ty_needs_mono(&f.ty)))
        || program.all_functions().iter().any(|f| {
            ty_needs_mono(&f.ret_type)
                || f.params.iter().any(|(_, t)| ty_needs_mono(t))
                || stmts_need_mono(&f.stmts)
        })
}

fn type_align_bytes(
    ty: &TypeExpr,
    structs: &HashMap<String, StructDecl>,
    tagged_enums: &HashMap<String, EnumDecl>,
    depth: usize,
) -> usize {
    if depth > 16 { return 8; }
    match ty {
        TypeExpr::I8 | TypeExpr::U8 | TypeExpr::Bool | TypeExpr::BitInt { .. } | TypeExpr::Void | TypeExpr::ConstInt(_) => 1,
        TypeExpr::I16 | TypeExpr::U16 => 2,
        TypeExpr::I32 | TypeExpr::U32 | TypeExpr::F32 => 4,
        TypeExpr::I64
        | TypeExpr::U64
        | TypeExpr::Isize
        | TypeExpr::Usize
        | TypeExpr::F64
        | TypeExpr::Ptr(_)
        | TypeExpr::Slice { .. }
        | TypeExpr::StrSlice
        | TypeExpr::Generic { .. }
        | TypeExpr::FnPtr { .. } => 8,
        TypeExpr::I128 | TypeExpr::U128 => 16,
        TypeExpr::Array { elem, .. } | TypeExpr::Matrix { elem, .. } => {
            type_align_bytes(elem, structs, tagged_enums, depth + 1)
        }
        TypeExpr::Named(n) => {
            if let Some(s) = structs.get(n) {
                if s.is_packed {
                    1
                } else {
                    s.fields
                        .iter()
                        .map(|f| type_align_bytes(&f.ty, structs, tagged_enums, depth + 1))
                        .max()
                        .unwrap_or(1)
                }
            } else if tagged_enums.contains_key(n) {
                8
            } else {
                8
            }
        }
    }
}

fn type_size_bytes(
    ty: &TypeExpr,
    structs: &HashMap<String, StructDecl>,
    tagged_enums: &HashMap<String, EnumDecl>,
    depth: usize,
) -> usize {
    if depth > 16 { return 8; }
    match ty {
        TypeExpr::I8 | TypeExpr::U8 | TypeExpr::Bool => 1,
        TypeExpr::I16 | TypeExpr::U16 => 2,
        TypeExpr::I32 | TypeExpr::U32 | TypeExpr::F32 => 4,
        TypeExpr::I64 | TypeExpr::U64 | TypeExpr::Isize | TypeExpr::Usize | TypeExpr::F64 | TypeExpr::Ptr(_) => 8,
        TypeExpr::I128 | TypeExpr::U128 | TypeExpr::Slice { .. } | TypeExpr::StrSlice => 16,
        TypeExpr::BitInt { bits, .. } => ((*bits as usize) + 7) / 8,
        TypeExpr::Void | TypeExpr::ConstInt(_) => 0,
        TypeExpr::Array { elem, len, .. } => type_size_bytes(elem, structs, tagged_enums, depth + 1) * (*len),
        TypeExpr::Matrix { elem, rows, cols, .. } => {
            type_size_bytes(elem, structs, tagged_enums, depth + 1) * (*rows) * (*cols)
        }
        TypeExpr::Named(n) => {
            if let Some(s) = structs.get(n) {
                if s.is_packed {
                    if s.fields.iter().any(|f| matches!(f.ty, TypeExpr::BitInt { .. })) {
                        let raw_fields: Vec<StructField> = s
                            .fields
                            .iter()
                            .filter_map(|f| {
                                let ft = type_expr_to_layout_field(&f.ty)?;
                                Some(StructField { name: f.name.clone(), ty: ft })
                            })
                            .collect();
                        compute_struct_layout(&s.name, StructRepr::Packed, &raw_fields).total_bytes.max(1)
                    } else {
                        s.fields
                            .iter()
                            .map(|f| type_size_bytes(&f.ty, structs, tagged_enums, depth + 1))
                            .sum::<usize>()
                            .max(1)
                    }
                } else {
                    let mut offset = 0usize;
                    let mut max_align = 1usize;
                    for f in &s.fields {
                        let fa = type_align_bytes(&f.ty, structs, tagged_enums, depth + 1).max(1);
                        let fs = type_size_bytes(&f.ty, structs, tagged_enums, depth + 1);
                        offset = (offset + fa - 1) / fa * fa;
                        offset += fs;
                        if fa > max_align {
                            max_align = fa;
                        }
                    }
                    ((offset + max_align - 1) / max_align * max_align).max(1)
                }
            } else if let Some(e) = tagged_enums.get(n) {
                8 + enum_max_payload_bytes(e, structs, tagged_enums)
            } else {
                8
            }
        }
        TypeExpr::Generic { .. } => 8,
        TypeExpr::FnPtr { .. } => 8,
    }
}

fn enum_max_payload_bytes(
    edecl: &EnumDecl,
    structs: &HashMap<String, StructDecl>,
    tagged_enums: &HashMap<String, EnumDecl>,
) -> usize {
    let mut max_b = 0usize;
    for v in &edecl.variants {
        let vb: usize = match &v.payload {
            VariantPayload::Unit => 0,
            VariantPayload::Tuple(ts) => ts.iter().map(|t| {
                let sz = type_size_bytes(t, structs, tagged_enums, 0);
                (sz + 7) & !7
            }).sum(),
            VariantPayload::Struct(fs) => fs.iter().map(|f| {
                let sz = type_size_bytes(&f.ty, structs, tagged_enums, 0);
                (sz + 7) & !7
            }).sum(),
        };
        if vb > max_b {
            max_b = vb;
        }
    }
    if max_b == 0 && edecl.is_tagged_union() {
        8
    } else {
        (max_b + 7) & !7
    }
}

fn parse_mangled_type(m: &str) -> TypeExpr {
    match m {
        "i8" => TypeExpr::I8,
        "i16" => TypeExpr::I16,
        "i32" => TypeExpr::I32,
        "i64" => TypeExpr::I64,
        "i128" => TypeExpr::I128,
        "u8" => TypeExpr::U8,
        "u16" => TypeExpr::U16,
        "u32" => TypeExpr::U32,
        "u64" => TypeExpr::U64,
        "u128" => TypeExpr::U128,
        "usize" => TypeExpr::Usize,
        "isize" => TypeExpr::Isize,
        "f32" => TypeExpr::F32,
        "f64" => TypeExpr::F64,
        "bool" => TypeExpr::Bool,
        "strslice" => TypeExpr::StrSlice,
        other if other.starts_with("ptr_") => TypeExpr::Ptr(Box::new(parse_mangled_type(&other[4..]))),
        other => TypeExpr::Named(other.to_string()),
    }
}

fn common_arith_type(lt: &TypeExpr, rt: &TypeExpr) -> TypeExpr {
    if *lt == TypeExpr::F64 || *rt == TypeExpr::F64 {
        TypeExpr::F64
    } else if *lt == TypeExpr::F32 || *rt == TypeExpr::F32 {
        TypeExpr::F32
    } else if lt.is_int() && rt.is_int() {
        if lt.int_bits() >= rt.int_bits() {
            lt.clone()
        } else {
            rt.clone()
        }
    } else {
        lt.clone()
    }
}

fn is_bitpacked_struct(s: &StructDecl) -> bool {
    s.is_packed
        && !s.fields.is_empty()
        && s.fields.iter().any(|f| matches!(f.ty, TypeExpr::BitInt { .. }))
        && s.fields.iter().all(|f| type_expr_to_layout_field(&f.ty).is_some())
}

fn type_expr_to_layout_field(t: &TypeExpr) -> Option<FieldType> {
    match t {
        TypeExpr::BitInt { bits, signed } => Some(FieldType::Int { bits: *bits, signed: *signed }),
        TypeExpr::I8 => Some(FieldType::Int { bits: 8, signed: true }),
        TypeExpr::U8 => Some(FieldType::Int { bits: 8, signed: false }),
        TypeExpr::I16 => Some(FieldType::Int { bits: 16, signed: true }),
        TypeExpr::U16 => Some(FieldType::Int { bits: 16, signed: false }),
        TypeExpr::I32 => Some(FieldType::Int { bits: 32, signed: true }),
        TypeExpr::U32 => Some(FieldType::Int { bits: 32, signed: false }),
        TypeExpr::I64 => Some(FieldType::Int { bits: 64, signed: true }),
        TypeExpr::U64 => Some(FieldType::Int { bits: 64, signed: false }),
        TypeExpr::Bool => Some(FieldType::Int { bits: 1, signed: false }),
        TypeExpr::F32 => Some(FieldType::F32),
        TypeExpr::F64 => Some(FieldType::F64),
        TypeExpr::Ptr(_) => Some(FieldType::Ptr),
        _ => None,
    }
}

fn convert_to_comptime_fn(f: &FnDecl) -> Option<ComptimeFn> {
    let mut body = Vec::new();
    for s in &f.stmts {
        body.push(convert_comptime_stmt(s)?);
    }
    Some(ComptimeFn {
        name: f.name.clone(),
        params: f.params.iter().map(|(n, _)| n.clone()).collect(),
        effects: vec!["pure".into(), "no_alloc".into()],
        body,
    })
}

fn convert_comptime_stmt(s: &Stmt) -> Option<ComptimeStmt> {
    match s {
        Stmt::Let { name, value, .. } => Some(ComptimeStmt::Let { name: name.clone(), value: convert_comptime_expr(value)? }),
        Stmt::Return(Some(e)) => Some(ComptimeStmt::Return(Some(convert_comptime_expr(e)?))),
        Stmt::Return(None) => Some(ComptimeStmt::Return(None)),
        _ => None,
    }
}

fn convert_comptime_expr(e: &Expr) -> Option<ComptimeExpr> {
    match e {
        Expr::Int(v) => Some(ComptimeExpr::Literal(ConstValue::Int(*v))),
        Expr::Bool(b) => Some(ComptimeExpr::Literal(ConstValue::Bool(*b))),
        Expr::Ident(n) => Some(ComptimeExpr::Var(n.clone())),
        Expr::Binary { op, lhs, rhs } => match *op {
            "+" | "-" | "*" | "<" | "==" => Some(ComptimeExpr::Binary {
                op,
                lhs: Box::new(convert_comptime_expr(lhs)?),
                rhs: Box::new(convert_comptime_expr(rhs)?),
            }),
            _ => None,
        },
        _ => None,
    }
}

fn escape_llvm_bytes(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &b in bytes {
        if (0x20..=0x7E).contains(&b) && b != b'"' && b != b'\\' {
            out.push(b as char);
        } else {
            write!(out, "\\{:02X}", b).unwrap();
        }
    }
    out
}

fn render_ub_runtime_ir() -> String {
    let msgs = [
        ("@.ub.msg.null", "[UB E0701] Null pointer dereference"),
        ("@.ub.msg.dfree", "[UB E0701] Double-free detected"),
        ("@.ub.msg.uaf", "[UB E0701] Heap use-after-free detected"),
        ("@.ub.msg.uaf_realloc", "[UB E0701] Heap use-after-free in realloc"),
        ("@.ub.msg.oob", "[UB E0702] Heap out-of-bounds memory access"),
        ("@.ub.msg.uninit", "[UB E0703] Read of uninitialized heap memory"),
        ("@.ub.msg.noalias", "[UB E0704] Aliasing violation: overlapping noalias pointers"),
        ("@.ub.msg.slice_alias", "[UB E0704] Aliasing violation: overlapping mutable slices"),
    ];
    let mut out = String::new();
    for (sym, msg) in msgs {
        let mut bytes = msg.as_bytes().to_vec();
        bytes.push(0);
        writeln!(
            out,
            "{} = private unnamed_addr constant [{} x i8] c\"{}\", align 1",
            sym,
            bytes.len(),
            escape_llvm_bytes(&bytes)
        )
        .unwrap();
    }
    out.push_str(
        r#"
@__fef9_ub_base = internal global [65536 x i64] zeroinitializer, align 8
@__fef9_ub_size = internal global [65536 x i64] zeroinitializer, align 8
@__fef9_ub_state = internal global [65536 x i8] zeroinitializer, align 1
@__fef9_ub_bitmap = internal global [65536 x ptr] zeroinitializer, align 8
@__fef9_ub_count = internal global i64 0, align 8

define internal void @__fef9_ub_trap(ptr %msg) noreturn nounwind {
entry:
  call i32 @puts(ptr %msg)
  call void @exit(i32 102)
  unreachable
}

define internal ptr @__fef9_ub_alloc(i64 %size, i1 %zeroed) nounwind {
entry:
  %pos = icmp sgt i64 %size, 0
  %eff = select i1 %pos, i64 %size, i64 1
  br i1 %zeroed, label %do_calloc, label %do_malloc
do_calloc:
  %pc = call ptr @calloc(i64 1, i64 %eff)
  br label %got_ptr
do_malloc:
  %pm = call ptr @malloc(i64 %eff)
  br label %got_ptr
got_ptr:
  %p = phi ptr [ %pc, %do_calloc ], [ %pm, %do_malloc ]
  %is_null = icmp eq ptr %p, null
  br i1 %is_null, label %ret_p, label %record
record:
  %bm = call ptr @calloc(i64 1, i64 %eff)
  br i1 %zeroed, label %mark_init, label %store_slot
mark_init:
  %bm_ok = icmp ne ptr %bm, null
  br i1 %bm_ok, label %do_memset, label %store_slot
do_memset:
  call void @llvm.memset.p0.i64(ptr %bm, i8 1, i64 %eff, i1 false)
  br label %store_slot
store_slot:
  %cnt = atomicrmw add ptr @__fef9_ub_count, i64 1 seq_cst, align 8
  %room = icmp slt i64 %cnt, 65536
  br i1 %room, label %write_slot, label %ret_p
write_slot:
  %addr = ptrtoint ptr %p to i64
  %bp = getelementptr inbounds [65536 x i64], ptr @__fef9_ub_base, i64 0, i64 %cnt
  store i64 %addr, ptr %bp, align 8
  %sp = getelementptr inbounds [65536 x i64], ptr @__fef9_ub_size, i64 0, i64 %cnt
  store i64 %size, ptr %sp, align 8
  %stp = getelementptr inbounds [65536 x i8], ptr @__fef9_ub_state, i64 0, i64 %cnt
  store i8 1, ptr %stp, align 1
  %bmp = getelementptr inbounds [65536 x ptr], ptr @__fef9_ub_bitmap, i64 0, i64 %cnt
  store ptr %bm, ptr %bmp, align 8
  br label %ret_p
ret_p:
  ret ptr %p
}

define internal void @__fef9_ub_free(ptr %p) nounwind {
entry:
  %i_slot = alloca i64, align 8
  %is_null = icmp eq ptr %p, null
  br i1 %is_null, label %done, label %init
init:
  %addr = ptrtoint ptr %p to i64
  %cnt = load i64, ptr @__fef9_ub_count, align 8
  %cnt_hi = icmp sgt i64 %cnt, 65536
  %clamped = select i1 %cnt_hi, i64 65536, i64 %cnt
  %start = sub i64 %clamped, 1
  store i64 %start, ptr %i_slot, align 8
  br label %loop_hdr
loop_hdr:
  %i = load i64, ptr %i_slot, align 8
  %cond = icmp sge i64 %i, 0
  br i1 %cond, label %loop_body, label %done
loop_body:
  %bp = getelementptr inbounds [65536 x i64], ptr @__fef9_ub_base, i64 0, i64 %i
  %b = load i64, ptr %bp, align 8
  %match = icmp eq i64 %b, %addr
  br i1 %match, label %found, label %step
found:
  %stp = getelementptr inbounds [65536 x i8], ptr @__fef9_ub_state, i64 0, i64 %i
  %st = load i8, ptr %stp, align 1
  %is_freed = icmp eq i8 %st, 2
  br i1 %is_freed, label %dfree, label %quarantine
dfree:
  call void @__fef9_ub_trap(ptr @.ub.msg.dfree)
  unreachable
quarantine:
  store i8 2, ptr %stp, align 1
  %sp = getelementptr inbounds [65536 x i64], ptr @__fef9_ub_size, i64 0, i64 %i
  %sz = load i64, ptr %sp, align 8
  %sz_pos = icmp sgt i64 %sz, 0
  br i1 %sz_pos, label %poison, label %done
poison:
  call void @llvm.memset.p0.i64(ptr %p, i8 -34, i64 %sz, i1 false)
  br label %done
step:
  %ni = sub i64 %i, 1
  store i64 %ni, ptr %i_slot, align 8
  br label %loop_hdr
done:
  ret void
}

define internal ptr @__fef9_ub_realloc(ptr %p, i64 %new_size) nounwind {
entry:
  %i_slot = alloca i64, align 8
  %is_null = icmp eq ptr %p, null
  br i1 %is_null, label %fresh_alloc, label %scan_init
fresh_alloc:
  %fp = call ptr @__fef9_ub_alloc(i64 %new_size, i1 false)
  ret ptr %fp
scan_init:
  %addr = ptrtoint ptr %p to i64
  %cnt = load i64, ptr @__fef9_ub_count, align 8
  %cnt_hi = icmp sgt i64 %cnt, 65536
  %clamped = select i1 %cnt_hi, i64 65536, i64 %cnt
  %start = sub i64 %clamped, 1
  store i64 %start, ptr %i_slot, align 8
  br label %loop_hdr
loop_hdr:
  %i = load i64, ptr %i_slot, align 8
  %cond = icmp sge i64 %i, 0
  br i1 %cond, label %loop_body, label %not_found
loop_body:
  %bp = getelementptr inbounds [65536 x i64], ptr @__fef9_ub_base, i64 0, i64 %i
  %b = load i64, ptr %bp, align 8
  %match = icmp eq i64 %b, %addr
  br i1 %match, label %found, label %step
found:
  %stp = getelementptr inbounds [65536 x i8], ptr @__fef9_ub_state, i64 0, i64 %i
  %st = load i8, ptr %stp, align 1
  %is_freed = icmp eq i8 %st, 2
  br i1 %is_freed, label %uaf, label %do_move
uaf:
  call void @__fef9_ub_trap(ptr @.ub.msg.uaf_realloc)
  unreachable
do_move:
  %np = call ptr @__fef9_ub_alloc(i64 %new_size, i1 false)
  %sp = getelementptr inbounds [65536 x i64], ptr @__fef9_ub_size, i64 0, i64 %i
  %old_sz = load i64, ptr %sp, align 8
  %lt = icmp slt i64 %old_sz, %new_size
  %cp_n = select i1 %lt, i64 %old_sz, i64 %new_size
  %cp_pos = icmp sgt i64 %cp_n, 0
  br i1 %cp_pos, label %do_copy, label %finish_move
do_copy:
  call void @llvm.memcpy.p0.p0.i64(ptr %np, ptr %p, i64 %cp_n, i1 false)
  %new_cnt = load i64, ptr @__fef9_ub_count, align 8
  %nidx = sub i64 %new_cnt, 1
  %nidx_lo = icmp sge i64 %nidx, 0
  %nidx_hi = icmp slt i64 %nidx, 65536
  %nidx_ok = and i1 %nidx_lo, %nidx_hi
  br i1 %nidx_ok, label %copy_bm_chk, label %finish_move
copy_bm_chk:
  %nbp = getelementptr inbounds [65536 x i64], ptr @__fef9_ub_base, i64 0, i64 %nidx
  %nb = load i64, ptr %nbp, align 8
  %naddr = ptrtoint ptr %np to i64
  %nb_match = icmp eq i64 %nb, %naddr
  br i1 %nb_match, label %copy_bm, label %finish_move
copy_bm:
  %obmp = getelementptr inbounds [65536 x ptr], ptr @__fef9_ub_bitmap, i64 0, i64 %i
  %obm = load ptr, ptr %obmp, align 8
  %nbmp = getelementptr inbounds [65536 x ptr], ptr @__fef9_ub_bitmap, i64 0, i64 %nidx
  %nbm = load ptr, ptr %nbmp, align 8
  %bms_ok = icmp ne ptr %obm, null
  %nbm_ok = icmp ne ptr %nbm, null
  %both_ok = and i1 %bms_ok, %nbm_ok
  br i1 %both_ok, label %do_bm_copy, label %finish_move
do_bm_copy:
  call void @llvm.memcpy.p0.p0.i64(ptr %nbm, ptr %obm, i64 %cp_n, i1 false)
  br label %finish_move
finish_move:
  store i8 2, ptr %stp, align 1
  %old_pos = icmp sgt i64 %old_sz, 0
  br i1 %old_pos, label %poison_old, label %ret_np
poison_old:
  call void @llvm.memset.p0.i64(ptr %p, i8 -34, i64 %old_sz, i1 false)
  br label %ret_np
ret_np:
  ret ptr %np
step:
  %ni = sub i64 %i, 1
  store i64 %ni, ptr %i_slot, align 8
  br label %loop_hdr
not_found:
  %fp2 = call ptr @__fef9_ub_alloc(i64 %new_size, i1 false)
  ret ptr %fp2
}

define internal void @__fef9_ub_check_access(ptr %base, i64 %byte_off, i64 %len, i1 %is_write) nounwind {
entry:
  %i_slot = alloca i64, align 8
  %k_slot = alloca i64, align 8
  %is_null = icmp eq ptr %base, null
  br i1 %is_null, label %trap_null, label %init
trap_null:
  call void @__fef9_ub_trap(ptr @.ub.msg.null)
  unreachable
init:
  %addr = ptrtoint ptr %base to i64
  %cnt = load i64, ptr @__fef9_ub_count, align 8
  %cnt_hi = icmp sgt i64 %cnt, 65536
  %clamped = select i1 %cnt_hi, i64 65536, i64 %cnt
  %start = sub i64 %clamped, 1
  store i64 %start, ptr %i_slot, align 8
  br label %loop_hdr
loop_hdr:
  %i = load i64, ptr %i_slot, align 8
  %cond = icmp sge i64 %i, 0
  br i1 %cond, label %loop_body, label %done
loop_body:
  %bp = getelementptr inbounds [65536 x i64], ptr @__fef9_ub_base, i64 0, i64 %i
  %b = load i64, ptr %bp, align 8
  %sp = getelementptr inbounds [65536 x i64], ptr @__fef9_ub_size, i64 0, i64 %i
  %sz = load i64, ptr %sp, align 8
  %sz_pos = icmp sgt i64 %sz, 0
  %eff = select i1 %sz_pos, i64 %sz, i64 1
  %bend = add i64 %b, %eff
  %ge_b = icmp uge i64 %addr, %b
  %lt_e = icmp ult i64 %addr, %bend
  %in_slot = and i1 %ge_b, %lt_e
  br i1 %in_slot, label %found, label %step
found:
  %stp = getelementptr inbounds [65536 x i8], ptr @__fef9_ub_state, i64 0, i64 %i
  %st = load i8, ptr %stp, align 1
  %is_freed = icmp eq i8 %st, 2
  br i1 %is_freed, label %trap_uaf, label %chk_bounds
trap_uaf:
  call void @__fef9_ub_trap(ptr @.ub.msg.uaf)
  unreachable
chk_bounds:
  %delta = sub i64 %addr, %b
  %rel = add i64 %delta, %byte_off
  %end = add i64 %rel, %len
  %bad_lo = icmp slt i64 %rel, 0
  %bad_len = icmp slt i64 %len, 0
  %bad_hi = icmp sgt i64 %end, %sz
  %oob1 = or i1 %bad_lo, %bad_len
  %oob = or i1 %oob1, %bad_hi
  br i1 %oob, label %trap_oob, label %bm_init
trap_oob:
  call void @__fef9_ub_trap(ptr @.ub.msg.oob)
  unreachable
bm_init:
  %bmp = getelementptr inbounds [65536 x ptr], ptr @__fef9_ub_bitmap, i64 0, i64 %i
  %bm = load ptr, ptr %bmp, align 8
  %bm_null = icmp eq ptr %bm, null
  br i1 %bm_null, label %done, label %bm_start
bm_start:
  store i64 0, ptr %k_slot, align 8
  br label %bm_hdr
bm_hdr:
  %k = load i64, ptr %k_slot, align 8
  %k_cond = icmp slt i64 %k, %len
  br i1 %k_cond, label %bm_body, label %done
bm_body:
  %bi = add i64 %rel, %k
  %bptr = getelementptr inbounds i8, ptr %bm, i64 %bi
  br i1 %is_write, label %bm_wr, label %bm_rd
bm_wr:
  store i8 1, ptr %bptr, align 1
  br label %bm_step
bm_rd:
  %iv = load i8, ptr %bptr, align 1
  %uninit = icmp eq i8 %iv, 0
  br i1 %uninit, label %trap_uninit, label %bm_step
trap_uninit:
  call void @__fef9_ub_trap(ptr @.ub.msg.uninit)
  unreachable
bm_step:
  %nk = add i64 %k, 1
  store i64 %nk, ptr %k_slot, align 8
  br label %bm_hdr
step:
  %ni = sub i64 %i, 1
  store i64 %ni, ptr %i_slot, align 8
  br label %loop_hdr
done:
  ret void
}

define internal void @__fef9_ub_check_live_bounds(ptr %base, i64 %byte_off, i64 %len) nounwind {
entry:
  %i_slot = alloca i64, align 8
  %is_null = icmp eq ptr %base, null
  br i1 %is_null, label %trap_null, label %init
trap_null:
  call void @__fef9_ub_trap(ptr @.ub.msg.null)
  unreachable
init:
  %addr = ptrtoint ptr %base to i64
  %cnt = load i64, ptr @__fef9_ub_count, align 8
  %cnt_hi = icmp sgt i64 %cnt, 65536
  %clamped = select i1 %cnt_hi, i64 65536, i64 %cnt
  %start = sub i64 %clamped, 1
  store i64 %start, ptr %i_slot, align 8
  br label %loop_hdr
loop_hdr:
  %i = load i64, ptr %i_slot, align 8
  %cond = icmp sge i64 %i, 0
  br i1 %cond, label %loop_body, label %done
loop_body:
  %bp = getelementptr inbounds [65536 x i64], ptr @__fef9_ub_base, i64 0, i64 %i
  %b = load i64, ptr %bp, align 8
  %sp = getelementptr inbounds [65536 x i64], ptr @__fef9_ub_size, i64 0, i64 %i
  %sz = load i64, ptr %sp, align 8
  %sz_pos = icmp sgt i64 %sz, 0
  %eff = select i1 %sz_pos, i64 %sz, i64 1
  %bend = add i64 %b, %eff
  %ge_b = icmp uge i64 %addr, %b
  %lt_e = icmp ult i64 %addr, %bend
  %in_slot = and i1 %ge_b, %lt_e
  br i1 %in_slot, label %found, label %step
found:
  %stp = getelementptr inbounds [65536 x i8], ptr @__fef9_ub_state, i64 0, i64 %i
  %st = load i8, ptr %stp, align 1
  %is_freed = icmp eq i8 %st, 2
  br i1 %is_freed, label %trap_uaf, label %chk_bounds
trap_uaf:
  call void @__fef9_ub_trap(ptr @.ub.msg.uaf)
  unreachable
chk_bounds:
  %delta = sub i64 %addr, %b
  %rel = add i64 %delta, %byte_off
  %end = add i64 %rel, %len
  %bad_lo = icmp slt i64 %rel, 0
  %bad_len = icmp slt i64 %len, 0
  %bad_hi = icmp sgt i64 %end, %sz
  %oob1 = or i1 %bad_lo, %bad_len
  %oob = or i1 %oob1, %bad_hi
  br i1 %oob, label %trap_oob, label %done
trap_oob:
  call void @__fef9_ub_trap(ptr @.ub.msg.oob)
  unreachable
step:
  %ni = sub i64 %i, 1
  store i64 %ni, ptr %i_slot, align 8
  br label %loop_hdr
done:
  ret void
}

define internal void @__fef9_ub_check_slice(ptr %base, i64 %len) nounwind {
entry:
  %neg = icmp slt i64 %len, 0
  br i1 %neg, label %trap_oob, label %chk_empty
trap_oob:
  call void @__fef9_ub_trap(ptr @.ub.msg.oob)
  unreachable
chk_empty:
  %is_null = icmp eq ptr %base, null
  %is_zero = icmp eq i64 %len, 0
  %ok_empty = and i1 %is_null, %is_zero
  br i1 %ok_empty, label %done, label %chk
chk:
  call void @__fef9_ub_check_access(ptr %base, i64 0, i64 %len, i1 false)
  br label %done
done:
  ret void
}

define internal void @__fef9_ub_check_write_slice(ptr %base, i64 %len) nounwind {
entry:
  %neg = icmp slt i64 %len, 0
  br i1 %neg, label %trap_oob, label %chk_empty
trap_oob:
  call void @__fef9_ub_trap(ptr @.ub.msg.oob)
  unreachable
chk_empty:
  %is_null = icmp eq ptr %base, null
  %is_zero = icmp eq i64 %len, 0
  %ok_empty = and i1 %is_null, %is_zero
  br i1 %ok_empty, label %done, label %chk
chk:
  call void @__fef9_ub_check_access(ptr %base, i64 0, i64 %len, i1 true)
  br label %done
done:
  ret void
}

define internal void @__fef9_ub_check_noalias(ptr %a, ptr %b) nounwind {
entry:
  %an = icmp ne ptr %a, null
  %eq = icmp eq ptr %a, %b
  %bad = and i1 %an, %eq
  br i1 %bad, label %trap, label %ok
trap:
  call void @__fef9_ub_trap(ptr @.ub.msg.noalias)
  unreachable
ok:
  ret void
}

define internal void @__fef9_ub_check_slice_noalias(ptr %p1, i64 %b1, ptr %p2, i64 %b2) nounwind {
entry:
  %n1 = icmp ne ptr %p1, null
  %n2 = icmp ne ptr %p2, null
  %l1 = icmp sgt i64 %b1, 0
  %l2 = icmp sgt i64 %b2, 0
  %okp = and i1 %n1, %n2
  %okl = and i1 %l1, %l2
  %both = and i1 %okp, %okl
  br i1 %both, label %cmp, label %ok
cmp:
  %a0 = ptrtoint ptr %p1 to i64
  %a1 = add i64 %a0, %b1
  %c0 = ptrtoint ptr %p2 to i64
  %c1 = add i64 %c0, %b2
  %ov1 = icmp ult i64 %a0, %c1
  %ov2 = icmp ult i64 %c0, %a1
  %ov = and i1 %ov1, %ov2
  br i1 %ov, label %trap, label %ok
trap:
  call void @__fef9_ub_trap(ptr @.ub.msg.slice_alias)
  unreachable
ok:
  ret void
}
"#,
    );
    out
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum TargetPlatform {
    Windows,
    Linux,
    MacOs,
}

impl TargetPlatform {
    fn from_triple(triple: &str) -> Self {
        if triple.contains("windows") {
            TargetPlatform::Windows
        } else if triple.contains("apple") || triple.contains("darwin") {
            TargetPlatform::MacOs
        } else {
            TargetPlatform::Linux
        }
    }
}

fn render_concurrency_runtime_ir(plat: TargetPlatform) -> String {
    if plat == TargetPlatform::Windows {
        r#"
define internal i32 @__fef9_win_thread_trampoline(ptr %ctx) nounwind {
entry:
  %fn_slot = getelementptr inbounds i64, ptr %ctx, i64 0
  %fn_i64 = load i64, ptr %fn_slot, align 8
  %fn_p = inttoptr i64 %fn_i64 to ptr
  %arg_slot = getelementptr inbounds i64, ptr %ctx, i64 1
  %arg_val = load i64, ptr %arg_slot, align 8
  %res = call i64 %fn_p(i64 %arg_val)
  %res_slot = getelementptr inbounds i64, ptr %ctx, i64 2
  store i64 %res, ptr %res_slot, align 8
  ret i32 0
}

define internal ptr @__fef9_thread_spawn(ptr %fn_p, i64 %arg) nounwind {
entry:
  %ctx = call ptr @calloc(i64 1, i64 32)
  %fn_i64 = ptrtoint ptr %fn_p to i64
  %fn_slot = getelementptr inbounds i64, ptr %ctx, i64 0
  store i64 %fn_i64, ptr %fn_slot, align 8
  %arg_slot = getelementptr inbounds i64, ptr %ctx, i64 1
  store i64 %arg, ptr %arg_slot, align 8
  %h = call ptr @CreateThread(ptr null, i64 0, ptr @__fef9_win_thread_trampoline, ptr %ctx, i32 0, ptr null)
  %h_i64 = ptrtoint ptr %h to i64
  %h_slot = getelementptr inbounds i64, ptr %ctx, i64 3
  store i64 %h_i64, ptr %h_slot, align 8
  ret ptr %ctx
}

define internal i64 @__fef9_thread_join(ptr %ctx) nounwind {
entry:
  %is_null = icmp eq ptr %ctx, null
  br i1 %is_null, label %ret0, label %do_join
ret0:
  ret i64 0
do_join:
  %h_slot = getelementptr inbounds i64, ptr %ctx, i64 3
  %h_i64 = load i64, ptr %h_slot, align 8
  %h = inttoptr i64 %h_i64 to ptr
  %hn = icmp ne ptr %h, null
  br i1 %hn, label %wait_close, label %read_res
wait_close:
  call i32 @WaitForSingleObject(ptr %h, i32 -1)
  call i32 @CloseHandle(ptr %h)
  br label %read_res
read_res:
  %res_slot = getelementptr inbounds i64, ptr %ctx, i64 2
  %res = load i64, ptr %res_slot, align 8
  call void @free(ptr %ctx)
  ret i64 %res
}

define internal void @__fef9_thread_sleep_ms(i64 %ms) nounwind {
entry:
  %ms32 = trunc i64 %ms to i32
  call void @Sleep(i32 %ms32)
  ret void
}

define internal void @__fef9_thread_yield() nounwind {
entry:
  call i32 @SwitchToThread()
  ret void
}

define internal ptr @__fef9_mutex_new() nounwind {
entry:
  %m = call ptr @calloc(i64 1, i64 8)
  call void @InitializeSRWLock(ptr %m)
  ret ptr %m
}

define internal void @__fef9_mutex_lock(ptr %m) nounwind {
entry:
  call void @AcquireSRWLockExclusive(ptr %m)
  ret void
}

define internal void @__fef9_mutex_unlock(ptr %m) nounwind {
entry:
  call void @ReleaseSRWLockExclusive(ptr %m)
  ret void
}

define internal void @__fef9_mutex_free(ptr %m) nounwind {
entry:
  call void @free(ptr %m)
  ret void
}

define internal ptr @__fef9_rwlock_new() nounwind {
entry:
  %m = call ptr @calloc(i64 1, i64 8)
  call void @InitializeSRWLock(ptr %m)
  ret ptr %m
}

define internal void @__fef9_rwlock_read_lock(ptr %m) nounwind {
entry:
  call void @AcquireSRWLockShared(ptr %m)
  ret void
}

define internal void @__fef9_rwlock_read_unlock(ptr %m) nounwind {
entry:
  call void @ReleaseSRWLockShared(ptr %m)
  ret void
}

define internal void @__fef9_rwlock_write_lock(ptr %m) nounwind {
entry:
  call void @AcquireSRWLockExclusive(ptr %m)
  ret void
}

define internal void @__fef9_rwlock_write_unlock(ptr %m) nounwind {
entry:
  call void @ReleaseSRWLockExclusive(ptr %m)
  ret void
}

define internal void @__fef9_rwlock_free(ptr %m) nounwind {
entry:
  call void @free(ptr %m)
  ret void
}
"#.to_string()
    } else {
        r#"
define internal ptr @__fef9_posix_thread_trampoline(ptr %ctx) nounwind {
entry:
  %fn_slot = getelementptr inbounds i64, ptr %ctx, i64 0
  %fn_i64 = load i64, ptr %fn_slot, align 8
  %fn_p = inttoptr i64 %fn_i64 to ptr
  %arg_slot = getelementptr inbounds i64, ptr %ctx, i64 1
  %arg_val = load i64, ptr %arg_slot, align 8
  %res = call i64 %fn_p(i64 %arg_val)
  %res_slot = getelementptr inbounds i64, ptr %ctx, i64 2
  store i64 %res, ptr %res_slot, align 8
  ret ptr null
}

define internal ptr @__fef9_thread_spawn(ptr %fn_p, i64 %arg) nounwind {
entry:
  %ctx = call ptr @calloc(i64 1, i64 32)
  %fn_i64 = ptrtoint ptr %fn_p to i64
  store i64 %fn_i64, ptr %ctx, align 8
  %arg_slot = getelementptr inbounds i64, ptr %ctx, i64 1
  store i64 %arg, ptr %arg_slot, align 8
  %h_slot = getelementptr inbounds i64, ptr %ctx, i64 3
  call i32 @pthread_create(ptr %h_slot, ptr null, ptr @__fef9_posix_thread_trampoline, ptr %ctx)
  ret ptr %ctx
}

define internal i64 @__fef9_thread_join(ptr %ctx) nounwind {
entry:
  %is_null = icmp eq ptr %ctx, null
  br i1 %is_null, label %ret0, label %do_join
ret0:
  ret i64 0
do_join:
  %h_slot = getelementptr inbounds i64, ptr %ctx, i64 3
  %h = load ptr, ptr %h_slot, align 8
  call i32 @pthread_join(ptr %h, ptr null)
  %res_slot = getelementptr inbounds i64, ptr %ctx, i64 2
  %res = load i64, ptr %res_slot, align 8
  call void @free(ptr %ctx)
  ret i64 %res
}

define internal void @__fef9_thread_sleep_ms(i64 %ms) nounwind {
entry:
  %us = mul i64 %ms, 1000
  %us32 = trunc i64 %us to i32
  call i32 @usleep(i32 %us32)
  ret void
}

define internal void @__fef9_thread_yield() nounwind {
entry:
  call i32 @sched_yield()
  ret void
}

define internal ptr @__fef9_mutex_new() nounwind {
entry:
  %m = call ptr @calloc(i64 1, i64 256)
  call i32 @pthread_mutex_init(ptr %m, ptr null)
  ret ptr %m
}

define internal void @__fef9_mutex_lock(ptr %m) nounwind {
entry:
  call i32 @pthread_mutex_lock(ptr %m)
  ret void
}

define internal void @__fef9_mutex_unlock(ptr %m) nounwind {
entry:
  call i32 @pthread_mutex_unlock(ptr %m)
  ret void
}

define internal void @__fef9_mutex_free(ptr %m) nounwind {
entry:
  call i32 @pthread_mutex_destroy(ptr %m)
  call void @free(ptr %m)
  ret void
}

define internal ptr @__fef9_rwlock_new() nounwind {
entry:
  %m = call ptr @calloc(i64 1, i64 256)
  call i32 @pthread_rwlock_init(ptr %m, ptr null)
  ret ptr %m
}

define internal void @__fef9_rwlock_read_lock(ptr %m) nounwind {
entry:
  call i32 @pthread_rwlock_rdlock(ptr %m)
  ret void
}

define internal void @__fef9_rwlock_read_unlock(ptr %m) nounwind {
entry:
  call i32 @pthread_rwlock_unlock(ptr %m)
  ret void
}

define internal void @__fef9_rwlock_write_lock(ptr %m) nounwind {
entry:
  call i32 @pthread_rwlock_wrlock(ptr %m)
  ret void
}

define internal void @__fef9_rwlock_write_unlock(ptr %m) nounwind {
entry:
  call i32 @pthread_rwlock_unlock(ptr %m)
  ret void
}

define internal void @__fef9_rwlock_free(ptr %m) nounwind {
entry:
  call i32 @pthread_rwlock_destroy(ptr %m)
  call void @free(ptr %m)
  ret void
}
"#.to_string()
    }
}

fn render_os_time_ir(plat: TargetPlatform) -> String {
    if plat == TargetPlatform::Windows {
        r#"
define internal i64 @__fef9_time_monotonic_ns() nounwind {
entry:
  %cnt = alloca i64, align 8
  %frq = alloca i64, align 8
  store i64 0, ptr %cnt, align 8
  store i64 1, ptr %frq, align 8
  call i32 @QueryPerformanceCounter(ptr %cnt)
  call i32 @QueryPerformanceFrequency(ptr %frq)
  %c = load i64, ptr %cnt, align 8
  %f = load i64, ptr %frq, align 8
  %f_ok = icmp sgt i64 %f, 0
  %f_eff = select i1 %f_ok, i64 %f, i64 1
  %sec = sdiv i64 %c, %f_eff
  %rem = srem i64 %c, %f_eff
  %p1 = mul i64 %sec, 1000000000
  %rem_ns = mul i64 %rem, 1000000000
  %p2 = sdiv i64 %rem_ns, %f_eff
  %ns = add i64 %p1, %p2
  ret i64 %ns
}

define internal i64 @__fef9_time_unix_secs() nounwind {
entry:
  %t = call i64 @_time64(ptr null)
  ret i64 %t
}

define internal void @__fef9_time_sleep_ms(i64 %ms) nounwind {
entry:
  %ms32 = trunc i64 %ms to i32
  call void @Sleep(i32 %ms32)
  ret void
}
"#.to_string()
    } else {
        let clk_mono = if plat == TargetPlatform::MacOs { 6 } else { 1 };
        format!(
            r#"
define internal i64 @__fef9_time_monotonic_ns() nounwind {{
entry:
  %ts = alloca [2 x i64], align 8
  call i32 @clock_gettime(i32 {clk_mono}, ptr %ts)
  %sec = load i64, ptr %ts, align 8
  %nsp = getelementptr inbounds i64, ptr %ts, i64 1
  %nsec = load i64, ptr %nsp, align 8
  %s1 = mul i64 %sec, 1000000000
  %tot = add i64 %s1, %nsec
  ret i64 %tot
}}

define internal i64 @__fef9_time_unix_secs() nounwind {{
entry:
  %t = call i64 @time(ptr null)
  ret i64 %t
}}

define internal void @__fef9_time_sleep_ms(i64 %ms) nounwind {{
entry:
  %us = mul i64 %ms, 1000
  %us32 = trunc i64 %us to i32
  call i32 @usleep(i32 %us32)
  ret void
}}
"#
        )
    }
}

fn render_os_fs_ir(plat: TargetPlatform) -> String {
    if plat == TargetPlatform::Windows {
        r#"
@.str.fef9_dir_star = private unnamed_addr constant [3 x i8] c"\\*\00", align 1

define internal i64 @__fef9_fs_seek(ptr %fp, i64 %off, i32 %whence) nounwind {
entry:
  %rc = call i32 @_fseeki64(ptr %fp, i64 %off, i32 %whence)
  %ok = icmp eq i32 %rc, 0
  br i1 %ok, label %tell, label %fail
tell:
  %pos = call i64 @_ftelli64(ptr %fp)
  ret i64 %pos
fail:
  ret i64 -1
}

define internal i1 @__fef9_fs_exists(ptr %p) nounwind {
entry:
  %attr = call i32 @GetFileAttributesA(ptr %p)
  %ok = icmp ne i32 %attr, -1
  ret i1 %ok
}

define internal i1 @__fef9_fs_is_dir(ptr %p) nounwind {
entry:
  %attr = call i32 @GetFileAttributesA(ptr %p)
  %valid = icmp ne i32 %attr, -1
  %bit = and i32 %attr, 16
  %isdir = icmp ne i32 %bit, 0
  %res = and i1 %valid, %isdir
  ret i1 %res
}

define internal i1 @__fef9_fs_mkdir(ptr %p) nounwind {
entry:
  %rc = call i32 @CreateDirectoryA(ptr %p, ptr null)
  %ok = icmp ne i32 %rc, 0
  br i1 %ok, label %ret_true, label %chk_exists
chk_exists:
  %ex = call i1 @__fef9_fs_is_dir(ptr %p)
  ret i1 %ex
ret_true:
  ret i1 true
}

define internal ptr @__fef9_fs_list_dir(ptr %dir) nounwind {
entry:
  %fdata = alloca [320 x i8], align 8
  %cap_slot = alloca i64, align 8
  %len_slot = alloca i64, align 8
  %buf_slot = alloca ptr, align 8

  %dlen = call i64 @strlen(ptr %dir)
  %pat_sz = add i64 %dlen, 4
  %pat = call ptr @malloc(i64 %pat_sz)
  call void @llvm.memcpy.p0.p0.i64(ptr %pat, ptr %dir, i64 %dlen, i1 false)
  %p_tail = getelementptr inbounds i8, ptr %pat, i64 %dlen
  call void @llvm.memcpy.p0.p0.i64(ptr %p_tail, ptr @.str.fef9_dir_star, i64 3, i1 false)

  %init_buf = call ptr @calloc(i64 1, i64 4096)
  store ptr %init_buf, ptr %buf_slot, align 8
  store i64 4096, ptr %cap_slot, align 8
  store i64 0, ptr %len_slot, align 8

  %h = call ptr @FindFirstFileA(ptr %pat, ptr %fdata)
  call void @free(ptr %pat)
  %h_i64 = ptrtoint ptr %h to i64
  %bad = icmp eq i64 %h_i64, -1
  br i1 %bad, label %done, label %entry_body

entry_body:
  %name_ptr = getelementptr inbounds i8, ptr %fdata, i64 44
  %b0 = load i8, ptr %name_ptr, align 1
  %is_dot = icmp eq i8 %b0, 46
  br i1 %is_dot, label %chk_dot_end, label %append_entry
chk_dot_end:
  %np1 = getelementptr inbounds i8, ptr %name_ptr, i64 1
  %b1 = load i8, ptr %np1, align 1
  %is_dot_nul = icmp eq i8 %b1, 0
  br i1 %is_dot_nul, label %next_file, label %chk_dotdot
chk_dotdot:
  %is_dot2 = icmp eq i8 %b1, 46
  br i1 %is_dot2, label %chk_dotdot_end, label %append_entry
chk_dotdot_end:
  %np2 = getelementptr inbounds i8, ptr %name_ptr, i64 2
  %b2 = load i8, ptr %np2, align 1
  %is_dd_nul = icmp eq i8 %b2, 0
  br i1 %is_dd_nul, label %next_file, label %append_entry

append_entry:
  %nlen = call i64 @strlen(ptr %name_ptr)
  %cur_len = load i64, ptr %len_slot, align 8
  %cur_cap = load i64, ptr %cap_slot, align 8
  %need0 = add i64 %cur_len, %nlen
  %need = add i64 %need0, 2
  %fits = icmp sle i64 %need, %cur_cap
  br i1 %fits, label %do_copy, label %grow
grow:
  %dbl = mul i64 %cur_cap, 2
  %gt = icmp sgt i64 %dbl, %need
  %ncap0 = select i1 %gt, i64 %dbl, i64 %need
  %ncap = add i64 %ncap0, 256
  %ob = load ptr, ptr %buf_slot, align 8
  %nb = call ptr @realloc(ptr %ob, i64 %ncap)
  store ptr %nb, ptr %buf_slot, align 8
  store i64 %ncap, ptr %cap_slot, align 8
  br label %do_copy
do_copy:
  %cbuf = load ptr, ptr %buf_slot, align 8
  %dst = getelementptr inbounds i8, ptr %cbuf, i64 %cur_len
  call void @llvm.memcpy.p0.p0.i64(ptr %dst, ptr %name_ptr, i64 %nlen, i1 false)
  %nl_pos = add i64 %cur_len, %nlen
  %nl_ptr = getelementptr inbounds i8, ptr %cbuf, i64 %nl_pos
  store i8 10, ptr %nl_ptr, align 1
  %new_len = add i64 %nl_pos, 1
  %nul_ptr = getelementptr inbounds i8, ptr %cbuf, i64 %new_len
  store i8 0, ptr %nul_ptr, align 1
  store i64 %new_len, ptr %len_slot, align 8
  br label %next_file

next_file:
  %more = call i32 @FindNextFileA(ptr %h, ptr %fdata)
  %cont = icmp ne i32 %more, 0
  br i1 %cont, label %entry_body, label %close_h
close_h:
  call i32 @FindClose(ptr %h)
  br label %done
done:
  %out_buf = load ptr, ptr %buf_slot, align 8
  ret ptr %out_buf
}
"#.to_string()
    } else {
        let dname_off = if plat == TargetPlatform::MacOs { 21 } else { 19 };
        format!(
            r#"
define internal i64 @__fef9_fs_seek(ptr %fp, i64 %off, i32 %whence) nounwind {{
entry:
  %rc = call i32 @fseeko(ptr %fp, i64 %off, i32 %whence)
  %ok = icmp eq i32 %rc, 0
  br i1 %ok, label %tell, label %fail
tell:
  %pos = call i64 @ftello(ptr %fp)
  ret i64 %pos
fail:
  ret i64 -1
}}

define internal i1 @__fef9_fs_exists(ptr %p) nounwind {{
entry:
  %rc = call i32 @access(ptr %p, i32 0)
  %ok = icmp eq i32 %rc, 0
  ret i1 %ok
}}

define internal i1 @__fef9_fs_is_dir(ptr %p) nounwind {{
entry:
  %d = call ptr @opendir(ptr %p)
  %is_null = icmp eq ptr %d, null
  br i1 %is_null, label %nope, label %yep
yep:
  call i32 @closedir(ptr %d)
  ret i1 true
nope:
  ret i1 false
}}

define internal i1 @__fef9_fs_mkdir(ptr %p) nounwind {{
entry:
  %rc = call i32 @mkdir(ptr %p, i32 493)
  %ok = icmp eq i32 %rc, 0
  br i1 %ok, label %ret_true, label %chk_exists
chk_exists:
  %ex = call i1 @__fef9_fs_is_dir(ptr %p)
  ret i1 %ex
ret_true:
  ret i1 true
}}

define internal ptr @__fef9_fs_list_dir(ptr %dir) nounwind {{
entry:
  %cap_slot = alloca i64, align 8
  %len_slot = alloca i64, align 8
  %buf_slot = alloca ptr, align 8
  %init_buf = call ptr @calloc(i64 1, i64 4096)
  store ptr %init_buf, ptr %buf_slot, align 8
  store i64 4096, ptr %cap_slot, align 8
  store i64 0, ptr %len_slot, align 8
  %d = call ptr @opendir(ptr %dir)
  %bad = icmp eq ptr %d, null
  br i1 %bad, label %done, label %next_entry
next_entry:
  %ent = call ptr @readdir(ptr %d)
  %end = icmp eq ptr %ent, null
  br i1 %end, label %close_d, label %check_dot
check_dot:
  %name_ptr = getelementptr inbounds i8, ptr %ent, i64 {dname_off}
  %b0 = load i8, ptr %name_ptr, align 1
  %is_dot = icmp eq i8 %b0, 46
  br i1 %is_dot, label %chk_dot_end, label %append_entry
chk_dot_end:
  %np1 = getelementptr inbounds i8, ptr %name_ptr, i64 1
  %b1 = load i8, ptr %np1, align 1
  %is_dot_nul = icmp eq i8 %b1, 0
  br i1 %is_dot_nul, label %next_entry, label %chk_dotdot
chk_dotdot:
  %is_dot2 = icmp eq i8 %b1, 46
  br i1 %is_dot2, label %chk_dotdot_end, label %append_entry
chk_dotdot_end:
  %np2 = getelementptr inbounds i8, ptr %name_ptr, i64 2
  %b2 = load i8, ptr %np2, align 1
  %is_dd_nul = icmp eq i8 %b2, 0
  br i1 %is_dd_nul, label %next_entry, label %append_entry
append_entry:
  %nlen = call i64 @strlen(ptr %name_ptr)
  %cur_len = load i64, ptr %len_slot, align 8
  %cur_cap = load i64, ptr %cap_slot, align 8
  %need0 = add i64 %cur_len, %nlen
  %need = add i64 %need0, 2
  %fits = icmp sle i64 %need, %cur_cap
  br i1 %fits, label %do_copy, label %grow
grow:
  %dbl = mul i64 %cur_cap, 2
  %gt = icmp sgt i64 %dbl, %need
  %ncap0 = select i1 %gt, i64 %dbl, i64 %need
  %ncap = add i64 %ncap0, 256
  %ob = load ptr, ptr %buf_slot, align 8
  %nb = call ptr @realloc(ptr %ob, i64 %ncap)
  store ptr %nb, ptr %buf_slot, align 8
  store i64 %ncap, ptr %cap_slot, align 8
  br label %do_copy
do_copy:
  %cbuf = load ptr, ptr %buf_slot, align 8
  %dst = getelementptr inbounds i8, ptr %cbuf, i64 %cur_len
  call void @llvm.memcpy.p0.p0.i64(ptr %dst, ptr %name_ptr, i64 %nlen, i1 false)
  %nl_pos = add i64 %cur_len, %nlen
  %nl_ptr = getelementptr inbounds i8, ptr %cbuf, i64 %nl_pos
  store i8 10, ptr %nl_ptr, align 1
  %new_len = add i64 %nl_pos, 1
  %nul_ptr = getelementptr inbounds i8, ptr %cbuf, i64 %new_len
  store i8 0, ptr %nul_ptr, align 1
  store i64 %new_len, ptr %len_slot, align 8
  br label %next_entry
close_d:
  call i32 @closedir(ptr %d)
  br label %done
done:
  %out_buf = load ptr, ptr %buf_slot, align 8
  ret ptr %out_buf
}}
"#
        )
    }
}

fn render_os_io_ir(plat: TargetPlatform) -> String {
    if plat == TargetPlatform::Windows {
        r#"
define internal i64 @__fef9_io_write_std(i32 %std_id, ptr %buf, i64 %len) nounwind {
entry:
  %written = alloca i32, align 4
  store i32 0, ptr %written, align 4
  %h = call ptr @GetStdHandle(i32 %std_id)
  %n32 = trunc i64 %len to i32
  %ok = call i32 @WriteFile(ptr %h, ptr %buf, i32 %n32, ptr %written, ptr null)
  %is_ok = icmp ne i32 %ok, 0
  br i1 %is_ok, label %ret_n, label %ret_err
ret_n:
  %w = load i32, ptr %written, align 4
  %w64 = zext i32 %w to i64
  ret i64 %w64
ret_err:
  ret i64 -1
}

define internal i64 @__fef9_io_read_stdin(ptr %buf, i64 %max_len) nounwind {
entry:
  %got = alloca i32, align 4
  store i32 0, ptr %got, align 4
  %h = call ptr @GetStdHandle(i32 -10)
  %n32 = trunc i64 %max_len to i32
  %ok = call i32 @ReadFile(ptr %h, ptr %buf, i32 %n32, ptr %got, ptr null)
  %is_ok = icmp ne i32 %ok, 0
  br i1 %is_ok, label %ret_n, label %ret_err
ret_n:
  %g = load i32, ptr %got, align 4
  %g64 = zext i32 %g to i64
  ret i64 %g64
ret_err:
  ret i64 -1
}
"#.to_string()
    } else {
        r#"
define internal i64 @__fef9_io_write_std(i32 %std_id, ptr %buf, i64 %len) nounwind {
entry:
  %is_err = icmp eq i32 %std_id, -12
  %fd = select i1 %is_err, i32 2, i32 1
  %n = call i64 @write(i32 %fd, ptr %buf, i64 %len)
  ret i64 %n
}

define internal i64 @__fef9_io_read_stdin(ptr %buf, i64 %max_len) nounwind {
entry:
  %n = call i64 @read(i32 0, ptr %buf, i64 %max_len)
  ret i64 %n
}
"#.to_string()
    }
}

fn render_os_env_ir(plat: TargetPlatform) -> String {
    if plat == TargetPlatform::Windows {
        r#"
define internal ptr @__fef9_env_get(ptr %k) nounwind {
entry:
  %buf = call ptr @calloc(i64 1, i64 4096)
  %n = call i32 @GetEnvironmentVariableA(ptr %k, ptr %buf, i32 4095)
  %ok = icmp sgt i32 %n, 0
  br i1 %ok, label %found, label %missing
found:
  ret ptr %buf
missing:
  call void @free(ptr %buf)
  ret ptr null
}

define internal i1 @__fef9_env_set(ptr %k, ptr %v) nounwind {
entry:
  %rc = call i32 @SetEnvironmentVariableA(ptr %k, ptr %v)
  %ok = icmp ne i32 %rc, 0
  ret i1 %ok
}

define internal ptr @__fef9_env_current_dir() nounwind {
entry:
  %buf = call ptr @calloc(i64 1, i64 1024)
  call i32 @GetCurrentDirectoryA(i32 1023, ptr %buf)
  ret ptr %buf
}

define internal ptr @__fef9_env_temp_dir() nounwind {
entry:
  %buf = call ptr @calloc(i64 1, i64 1024)
  call i32 @GetTempPathA(i32 1023, ptr %buf)
  ret ptr %buf
}

define internal ptr @__fef9_env_args_raw() nounwind {
entry:
  %cl = call ptr @GetCommandLineA()
  ret ptr %cl
}
"#.to_string()
    } else {
        let args_fn = if plat == TargetPlatform::Linux {
            r#"@.str.fef9_cmdline = private unnamed_addr constant [19 x i8] c"/proc/self/cmdline\00", align 1
@.str.fef9_env_rb = private unnamed_addr constant [3 x i8] c"rb\00", align 1

define internal ptr @__fef9_env_args_raw() nounwind {
entry:
  %buf_slot = alloca ptr, align 8
  %cap_slot = alloca i64, align 8
  %len_slot = alloca i64, align 8
  %i_slot = alloca i64, align 8
  %init_buf = call ptr @calloc(i64 1, i64 4096)
  store ptr %init_buf, ptr %buf_slot, align 8
  store i64 4096, ptr %cap_slot, align 8
  store i64 0, ptr %len_slot, align 8
  %fp = call ptr @fopen(ptr @.str.fef9_cmdline, ptr @.str.fef9_env_rb)
  %bad = icmp eq ptr %fp, null
  br i1 %bad, label %done, label %read_loop
read_loop:
  %cur_len = load i64, ptr %len_slot, align 8
  %cur_cap = load i64, ptr %cap_slot, align 8
  %avail = sub i64 %cur_cap, %cur_len
  %need_grow = icmp slt i64 %avail, 512
  br i1 %need_grow, label %grow, label %do_read
grow:
  %ncap = mul i64 %cur_cap, 2
  %ob = load ptr, ptr %buf_slot, align 8
  %nb = call ptr @realloc(ptr %ob, i64 %ncap)
  store ptr %nb, ptr %buf_slot, align 8
  store i64 %ncap, ptr %cap_slot, align 8
  br label %do_read
do_read:
  %cbuf = load ptr, ptr %buf_slot, align 8
  %clen = load i64, ptr %len_slot, align 8
  %ccap = load i64, ptr %cap_slot, align 8
  %rem0 = sub i64 %ccap, %clen
  %rem = sub i64 %rem0, 1
  %dst = getelementptr inbounds i8, ptr %cbuf, i64 %clen
  %got = call i64 @fread(ptr %dst, i64 1, i64 %rem, ptr %fp)
  %nlen = add i64 %clen, %got
  store i64 %nlen, ptr %len_slot, align 8
  %more = icmp sgt i64 %got, 0
  br i1 %more, label %read_loop, label %finish_read
finish_read:
  call i32 @fclose(ptr %fp)
  %tbuf = load ptr, ptr %buf_slot, align 8
  %tlen = load i64, ptr %len_slot, align 8
  store i64 0, ptr %i_slot, align 8
  br label %replace_cond
replace_cond:
  %i = load i64, ptr %i_slot, align 8
  %lt = icmp slt i64 %i, %tlen
  br i1 %lt, label %replace_body, label %terminate
replace_body:
  %bp = getelementptr inbounds i8, ptr %tbuf, i64 %i
  %b = load i8, ptr %bp, align 1
  %is_z = icmp eq i8 %b, 0
  br i1 %is_z, label %write_sp, label %next_i
write_sp:
  store i8 32, ptr %bp, align 1
  br label %next_i
next_i:
  %ni = add i64 %i, 1
  store i64 %ni, ptr %i_slot, align 8
  br label %replace_cond
terminate:
  %np = getelementptr inbounds i8, ptr %tbuf, i64 %tlen
  store i8 0, ptr %np, align 1
  br label %done
done:
  %out_buf = load ptr, ptr %buf_slot, align 8
  ret ptr %out_buf
}"#
        } else {
            r#"declare ptr @_NSGetArgc()
declare ptr @_NSGetArgv()

define internal ptr @__fef9_env_args_raw() nounwind {
entry:
  %buf_slot = alloca ptr, align 8
  %cap_slot = alloca i64, align 8
  %len_slot = alloca i64, align 8
  %i_slot = alloca i64, align 8
  %argc_p = call ptr @_NSGetArgc()
  %argc32 = load i32, ptr %argc_p, align 4
  %argc = sext i32 %argc32 to i64
  %argv_pp = call ptr @_NSGetArgv()
  %argv = load ptr, ptr %argv_pp, align 8
  %init_buf = call ptr @calloc(i64 1, i64 4096)
  store ptr %init_buf, ptr %buf_slot, align 8
  store i64 4096, ptr %cap_slot, align 8
  store i64 0, ptr %len_slot, align 8
  store i64 0, ptr %i_slot, align 8
  br label %loop_hdr
loop_hdr:
  %i = load i64, ptr %i_slot, align 8
  %more = icmp slt i64 %i, %argc
  br i1 %more, label %loop_body, label %done
loop_body:
  %arg_pp = getelementptr inbounds ptr, ptr %argv, i64 %i
  %arg_p = load ptr, ptr %arg_pp, align 8
  %arg_len = call i64 @strlen(ptr %arg_p)
  %need_add = add i64 %arg_len, 4
  %clen = load i64, ptr %len_slot, align 8
  %req_cap = add i64 %clen, %need_add
  br label %ensure_cap
ensure_cap:
  %cur_cap = load i64, ptr %cap_slot, align 8
  %too_small = icmp uge i64 %req_cap, %cur_cap
  br i1 %too_small, label %grow, label %append
grow:
  %ncap = mul i64 %cur_cap, 2
  %ob = load ptr, ptr %buf_slot, align 8
  %nb = call ptr @realloc(ptr %ob, i64 %ncap)
  store ptr %nb, ptr %buf_slot, align 8
  store i64 %ncap, ptr %cap_slot, align 8
  br label %ensure_cap
append:
  %cbuf = load ptr, ptr %buf_slot, align 8
  %pos0 = load i64, ptr %len_slot, align 8
  %has_prev = icmp sgt i64 %i, 0
  br i1 %has_prev, label %put_sp, label %put_q1
put_sp:
  %sp_p = getelementptr inbounds i8, ptr %cbuf, i64 %pos0
  store i8 32, ptr %sp_p, align 1
  %pos1 = add i64 %pos0, 1
  store i64 %pos1, ptr %len_slot, align 8
  br label %put_q1
put_q1:
  %pq1 = load i64, ptr %len_slot, align 8
  %q1p = getelementptr inbounds i8, ptr %cbuf, i64 %pq1
  store i8 34, ptr %q1p, align 1
  %pq2 = add i64 %pq1, 1
  %dst = getelementptr inbounds i8, ptr %cbuf, i64 %pq2
  call void @llvm.memcpy.p0.p0.i64(ptr %dst, ptr %arg_p, i64 %arg_len, i1 false)
  %pq3 = add i64 %pq2, %arg_len
  %q2p = getelementptr inbounds i8, ptr %cbuf, i64 %pq3
  store i8 34, ptr %q2p, align 1
  %pq4 = add i64 %pq3, 1
  %z_p = getelementptr inbounds i8, ptr %cbuf, i64 %pq4
  store i8 0, ptr %z_p, align 1
  store i64 %pq4, ptr %len_slot, align 8
  %next_i = add i64 %i, 1
  store i64 %next_i, ptr %i_slot, align 8
  br label %loop_hdr
done:
  %out_buf = load ptr, ptr %buf_slot, align 8
  ret ptr %out_buf
}"#
        };
        format!(
            r#"
@.str.fef9_tmpdir = private unnamed_addr constant [7 x i8] c"TMPDIR\00", align 1

define internal ptr @__fef9_env_get(ptr %k) nounwind {{
entry:
  %p = call ptr @getenv(ptr %k)
  ret ptr %p
}}

define internal i1 @__fef9_env_set(ptr %k, ptr %v) nounwind {{
entry:
  %rc = call i32 @setenv(ptr %k, ptr %v, i32 1)
  %ok = icmp eq i32 %rc, 0
  ret i1 %ok
}}

define internal ptr @__fef9_env_current_dir() nounwind {{
entry:
  %buf = call ptr @calloc(i64 1, i64 1024)
  call ptr @getcwd(ptr %buf, i64 1023)
  ret ptr %buf
}}

define internal ptr @__fef9_env_temp_dir() nounwind {{
entry:
  %ev = call ptr @getenv(ptr @.str.fef9_tmpdir)
  %ev_null = icmp eq ptr %ev, null
  br i1 %ev_null, label %fallback, label %chk_empty
chk_empty:
  %c0 = load i8, ptr %ev, align 1
  %is_empty = icmp eq i8 %c0, 0
  br i1 %is_empty, label %fallback, label %copy_ev
copy_ev:
  %len = call i64 @strlen(ptr %ev)
  %sz = add i64 %len, 1
  %cbuf = call ptr @calloc(i64 1, i64 %sz)
  call void @llvm.memcpy.p0.p0.i64(ptr %cbuf, ptr %ev, i64 %len, i1 false)
  ret ptr %cbuf
fallback:
  %buf = call ptr @calloc(i64 1, i64 16)
  store i8 47, ptr %buf, align 1
  %p1 = getelementptr inbounds i8, ptr %buf, i64 1
  store i8 116, ptr %p1, align 1
  %p2 = getelementptr inbounds i8, ptr %buf, i64 2
  store i8 109, ptr %p2, align 1
  %p3 = getelementptr inbounds i8, ptr %buf, i64 3
  store i8 112, ptr %p3, align 1
  ret ptr %buf
}}

{args_fn}
"#
        )
    }
}

fn render_os_proc_ir(plat: TargetPlatform) -> String {
    let (popen_fn, pclose_fn, mode_decl, mode_ref) = if plat == TargetPlatform::Windows {
        (
            "@_popen",
            "@_pclose",
            r#"@.str.fef9_prb = private unnamed_addr constant [3 x i8] c"rb\00", align 1"#,
            "@.str.fef9_prb",
        )
    } else {
        (
            "@popen",
            "@pclose",
            r#"@.str.fef9_pr = private unnamed_addr constant [2 x i8] c"r\00", align 1"#,
            "@.str.fef9_pr",
        )
    };
    format!(
        r#"{mode_decl}

define internal ptr @__fef9_proc_run_capture(ptr %cmd, ptr %out_code) nounwind {{
entry:
  %buf_slot = alloca ptr, align 8
  %cap_slot = alloca i64, align 8
  %len_slot = alloca i64, align 8
  %init_buf = call ptr @calloc(i64 1, i64 4096)
  store ptr %init_buf, ptr %buf_slot, align 8
  store i64 4096, ptr %cap_slot, align 8
  store i64 0, ptr %len_slot, align 8
  %fp = call ptr {popen_fn}(ptr %cmd, ptr {mode_ref})
  %is_null = icmp eq ptr %fp, null
  br i1 %is_null, label %fail, label %read_loop
fail:
  store i32 -1, ptr %out_code, align 4
  ret ptr %init_buf
read_loop:
  %cur_len = load i64, ptr %len_slot, align 8
  %cur_cap = load i64, ptr %cap_slot, align 8
  %avail = sub i64 %cur_cap, %cur_len
  %need_grow = icmp slt i64 %avail, 512
  br i1 %need_grow, label %grow, label %do_read
grow:
  %ncap = mul i64 %cur_cap, 2
  %ob = load ptr, ptr %buf_slot, align 8
  %nb = call ptr @realloc(ptr %ob, i64 %ncap)
  store ptr %nb, ptr %buf_slot, align 8
  store i64 %ncap, ptr %cap_slot, align 8
  br label %do_read
do_read:
  %cbuf = load ptr, ptr %buf_slot, align 8
  %clen = load i64, ptr %len_slot, align 8
  %ccap = load i64, ptr %cap_slot, align 8
  %rem0 = sub i64 %ccap, %clen
  %rem = sub i64 %rem0, 1
  %dst = getelementptr inbounds i8, ptr %cbuf, i64 %clen
  %got = call i64 @fread(ptr %dst, i64 1, i64 %rem, ptr %fp)
  %nlen = add i64 %clen, %got
  store i64 %nlen, ptr %len_slot, align 8
  %np = getelementptr inbounds i8, ptr %cbuf, i64 %nlen
  store i8 0, ptr %np, align 1
  %more = icmp sgt i64 %got, 0
  br i1 %more, label %read_loop, label %finish
finish:
  %rc = call i32 {pclose_fn}(ptr %fp)
  store i32 %rc, ptr %out_code, align 4
  %ret_buf = load ptr, ptr %buf_slot, align 8
  ret ptr %ret_buf
}}
"#
    )
}

fn render_os_rand_ir(plat: TargetPlatform) -> String {
    match plat {
        TargetPlatform::Windows => r#"
define internal i1 @__fef9_os_rand_bytes(ptr %buf, i64 %len) nounwind {
entry:
  %n32 = trunc i64 %len to i32
  %rc = call i32 @BCryptGenRandom(ptr null, ptr %buf, i32 %n32, i32 2)
  %ok = icmp eq i32 %rc, 0
  ret i1 %ok
}

define internal i64 @__fef9_os_rand_u64() nounwind {
entry:
  %slot = alloca i64, align 8
  store i64 0, ptr %slot, align 8
  call i32 @BCryptGenRandom(ptr null, ptr %slot, i32 8, i32 2)
  %v = load i64, ptr %slot, align 8
  ret i64 %v
}
"#.to_string(),
        TargetPlatform::MacOs => r#"
define internal i1 @__fef9_os_rand_bytes(ptr %buf, i64 %len) nounwind {
entry:
  call void @arc4random_buf(ptr %buf, i64 %len)
  ret i1 true
}

define internal i64 @__fef9_os_rand_u64() nounwind {
entry:
  %slot = alloca i64, align 8
  store i64 0, ptr %slot, align 8
  call void @arc4random_buf(ptr %slot, i64 8)
  %v = load i64, ptr %slot, align 8
  ret i64 %v
}
"#.to_string(),
        TargetPlatform::Linux => r#"
define internal i1 @__fef9_os_rand_bytes(ptr %buf, i64 %len) nounwind {
entry:
  %rc = call i64 @getrandom(ptr %buf, i64 %len, i32 0)
  %ok = icmp eq i64 %rc, %len
  ret i1 %ok
}

define internal i64 @__fef9_os_rand_u64() nounwind {
entry:
  %slot = alloca i64, align 8
  store i64 0, ptr %slot, align 8
  call i64 @getrandom(ptr %slot, i64 8, i32 0)
  %v = load i64, ptr %slot, align 8
  ret i64 %v
}
"#.to_string(),
    }
}

fn render_os_net_ir(plat: TargetPlatform) -> String {
    if plat == TargetPlatform::Windows {
        let sol_sock = "65535";
        let so_reuse = "4";
        let ai_addr_off = "32";
        let close_fn = "@closesocket";
        let init_body = r#"  %old = atomicrmw xchg ptr @__fef9_wsa_ready, i64 1 seq_cst, align 8
  %need = icmp eq i64 %old, 0
  br i1 %need, label %do_init, label %done
do_init:
  %wsa = alloca [512 x i8], align 8
  call i32 @WSAStartup(i16 514, ptr %wsa)
  br label %done
done:
  ret void"#;
        let extra_decls = "@__fef9_wsa_ready = internal global i64 0, align 8\n";
        return format!(
            r#"{extra_decls}
define internal void @__fef9_net_init() nounwind {{
entry:
{init_body}
}}

define internal i32 @__fef9_net_resolve_ip4_u32(ptr %host) nounwind {{
entry:
  %hints = alloca [48 x i8], align 8
  %res_slot = alloca ptr, align 8
  call void @__fef9_net_init()
  %direct = call i32 @inet_addr(ptr %host)
  %is_bad = icmp eq i32 %direct, -1
  br i1 %is_bad, label %do_dns, label %ret_ok
ret_ok:
  ret i32 %direct
do_dns:
  call void @llvm.memset.p0.i64(ptr %hints, i8 0, i64 48, i1 false)
  %fam_p = getelementptr inbounds i8, ptr %hints, i64 4
  store i32 2, ptr %fam_p, align 4
  store ptr null, ptr %res_slot, align 8
  %rc = call i32 @getaddrinfo(ptr %host, ptr null, ptr %hints, ptr %res_slot)
  %ok = icmp eq i32 %rc, 0
  br i1 %ok, label %got_res, label %ret_fail
got_res:
  %res = load ptr, ptr %res_slot, align 8
  %rn = icmp ne ptr %res, null
  br i1 %rn, label %read_ai, label %ret_fail
read_ai:
  %ap = getelementptr inbounds i8, ptr %res, i64 {ai_addr_off}
  %sa = load ptr, ptr %ap, align 8
  %ip_p = getelementptr inbounds i8, ptr %sa, i64 4
  %ip = load i32, ptr %ip_p, align 4
  call void @freeaddrinfo(ptr %res)
  ret i32 %ip
ret_fail:
  ret i32 -1
}}

define internal void @__fef9_fill_sockaddr_in(ptr %sa, i32 %ip, i32 %port) nounwind {{
entry:
  call void @llvm.memset.p0.i64(ptr %sa, i8 0, i64 16, i1 false)
  store i16 2, ptr %sa, align 2
  %p16 = trunc i32 %port to i16
  %np = call i16 @htons(i16 %p16)
  %pp = getelementptr inbounds i8, ptr %sa, i64 2
  store i16 %np, ptr %pp, align 2
  %ip_p = getelementptr inbounds i8, ptr %sa, i64 4
  store i32 %ip, ptr %ip_p, align 4
  ret void
}}

define internal i64 @__fef9_net_tcp_listen(ptr %host, i32 %port) nounwind {{
entry:
  %sa = alloca [16 x i8], align 4
  %opt = alloca i32, align 4
  call void @__fef9_net_init()
  %ip = call i32 @__fef9_net_resolve_ip4_u32(ptr %host)
  %fd = call i64 @socket(i32 2, i32 1, i32 6)
  %bad = icmp eq i64 %fd, -1
  br i1 %bad, label %fail, label %setup
setup:
  store i32 1, ptr %opt, align 4
  call i32 @setsockopt(i64 %fd, i32 {sol_sock}, i32 {so_reuse}, ptr %opt, i32 4)
  call void @__fef9_fill_sockaddr_in(ptr %sa, i32 %ip, i32 %port)
  %br = call i32 @bind(i64 %fd, ptr %sa, i32 16)
  %b_ok = icmp eq i32 %br, 0
  br i1 %b_ok, label %do_listen, label %close_fail
do_listen:
  %lr = call i32 @listen(i64 %fd, i32 16)
  %l_ok = icmp eq i32 %lr, 0
  br i1 %l_ok, label %ret_fd, label %close_fail
ret_fd:
  ret i64 %fd
close_fail:
  call i32 {close_fn}(i64 %fd)
  ret i64 -1
fail:
  ret i64 -1
}}

define internal i32 @__fef9_net_tcp_local_port(i64 %fd) nounwind {{
entry:
  %sa = alloca [16 x i8], align 4
  %len = alloca i32, align 4
  call void @llvm.memset.p0.i64(ptr %sa, i8 0, i64 16, i1 false)
  store i32 16, ptr %len, align 4
  %rc = call i32 @getsockname(i64 %fd, ptr %sa, ptr %len)
  %ok = icmp eq i32 %rc, 0
  br i1 %ok, label %read_p, label %fail
read_p:
  %pp = getelementptr inbounds i8, ptr %sa, i64 2
  %np = load i16, ptr %pp, align 2
  %hp = call i16 @ntohs(i16 %np)
  %p32 = zext i16 %hp to i32
  ret i32 %p32
fail:
  ret i32 -1
}}

define internal i64 @__fef9_net_tcp_accept(i64 %fd) nounwind {{
entry:
  %c = call i64 @accept(i64 %fd, ptr null, ptr null)
  ret i64 %c
}}

define internal i64 @__fef9_net_tcp_connect(ptr %host, i32 %port) nounwind {{
entry:
  %sa = alloca [16 x i8], align 4
  call void @__fef9_net_init()
  %ip = call i32 @__fef9_net_resolve_ip4_u32(ptr %host)
  %ip_bad = icmp eq i32 %ip, -1
  br i1 %ip_bad, label %fail, label %open
open:
  %fd = call i64 @socket(i32 2, i32 1, i32 6)
  %bad = icmp eq i64 %fd, -1
  br i1 %bad, label %fail, label %do_conn
do_conn:
  call void @__fef9_fill_sockaddr_in(ptr %sa, i32 %ip, i32 %port)
  %rc = call i32 @connect(i64 %fd, ptr %sa, i32 16)
  %ok = icmp eq i32 %rc, 0
  br i1 %ok, label %ret_fd, label %close_fail
ret_fd:
  ret i64 %fd
close_fail:
  call i32 {close_fn}(i64 %fd)
  ret i64 -1
fail:
  ret i64 -1
}}

define internal i64 @__fef9_net_tcp_read(i64 %fd, ptr %buf, i64 %len) nounwind {{
entry:
  %n32 = trunc i64 %len to i32
  %r = call i32 @recv(i64 %fd, ptr %buf, i32 %n32, i32 0)
  %r64 = sext i32 %r to i64
  ret i64 %r64
}}

define internal i64 @__fef9_net_tcp_write(i64 %fd, ptr %buf, i64 %len) nounwind {{
entry:
  %n32 = trunc i64 %len to i32
  %w = call i32 @send(i64 %fd, ptr %buf, i32 %n32, i32 0)
  %w64 = sext i32 %w to i64
  ret i64 %w64
}}

define internal i32 @__fef9_net_close(i64 %fd) nounwind {{
entry:
  %r = call i32 {close_fn}(i64 %fd)
  ret i32 %r
}}

define internal i64 @__fef9_net_udp_bind(ptr %host, i32 %port) nounwind {{
entry:
  %sa = alloca [16 x i8], align 4
  call void @__fef9_net_init()
  %ip = call i32 @__fef9_net_resolve_ip4_u32(ptr %host)
  %fd = call i64 @socket(i32 2, i32 2, i32 17)
  %bad = icmp eq i64 %fd, -1
  br i1 %bad, label %fail, label %do_bind
do_bind:
  call void @__fef9_fill_sockaddr_in(ptr %sa, i32 %ip, i32 %port)
  %rc = call i32 @bind(i64 %fd, ptr %sa, i32 16)
  %ok = icmp eq i32 %rc, 0
  br i1 %ok, label %ret_fd, label %close_fail
ret_fd:
  ret i64 %fd
close_fail:
  call i32 {close_fn}(i64 %fd)
  ret i64 -1
fail:
  ret i64 -1
}}

define internal i64 @__fef9_net_udp_send_to(i64 %fd, ptr %host, i32 %port, ptr %buf, i64 %len) nounwind {{
entry:
  %sa = alloca [16 x i8], align 4
  %ip = call i32 @__fef9_net_resolve_ip4_u32(ptr %host)
  call void @__fef9_fill_sockaddr_in(ptr %sa, i32 %ip, i32 %port)
  %n32 = trunc i64 %len to i32
  %s = call i32 @sendto(i64 %fd, ptr %buf, i32 %n32, i32 0, ptr %sa, i32 16)
  %s64 = sext i32 %s to i64
  ret i64 %s64
}}

define internal i64 @__fef9_net_udp_recv_from(i64 %fd, ptr %buf, i64 %len, ptr %out_port) nounwind {{
entry:
  %sa = alloca [16 x i8], align 4
  %salen = alloca i32, align 4
  call void @llvm.memset.p0.i64(ptr %sa, i8 0, i64 16, i1 false)
  store i32 16, ptr %salen, align 4
  %n32 = trunc i64 %len to i32
  %r = call i32 @recvfrom(i64 %fd, ptr %buf, i32 %n32, i32 0, ptr %sa, ptr %salen)
  %pp = getelementptr inbounds i8, ptr %sa, i64 2
  %np = load i16, ptr %pp, align 2
  %hp = call i16 @ntohs(i16 %np)
  %p32 = zext i16 %hp to i32
  store i32 %p32, ptr %out_port, align 4
  %r64 = sext i32 %r to i64
  ret i64 %r64
}}

define internal i64 @__fef9_net_dns_resolve_v4(ptr %host, ptr %out_buf, i64 %max_len) nounwind {{
entry:
  call void @__fef9_net_init()
  %ip = call i32 @__fef9_net_resolve_ip4_u32(ptr %host)
  %bad = icmp eq i32 %ip, -1
  br i1 %bad, label %fail, label %fmt
fmt:
  %s = call ptr @inet_ntoa(i32 %ip)
  %sn = icmp eq ptr %s, null
  br i1 %sn, label %fail, label %copy
copy:
  %slen = call i64 @strlen(ptr %s)
  %lim = sub i64 %max_len, 1
  %lt = icmp slt i64 %slen, %lim
  %cp = select i1 %lt, i64 %slen, i64 %lim
  call void @llvm.memcpy.p0.p0.i64(ptr %out_buf, ptr %s, i64 %cp, i1 false)
  %np = getelementptr inbounds i8, ptr %out_buf, i64 %cp
  store i8 0, ptr %np, align 1
  ret i64 %cp
fail:
  ret i64 -1
}}
"#
        );
    }

    let (sol_sock, so_reuse, ai_addr_off, fill_family_ir) = if plat == TargetPlatform::MacOs {
        (
            "65535",
            "4",
            "32",
            "  store i8 16, ptr %sa, align 1\n  %sa_fam = getelementptr inbounds i8, ptr %sa, i64 1\n  store i8 2, ptr %sa_fam, align 1",
        )
    } else {
        ("1", "2", "24", "  store i16 2, ptr %sa, align 2")
    };
    format!(
        r#"
define internal void @__fef9_net_init() nounwind {{
entry:
  ret void
}}

define internal i32 @__fef9_net_resolve_ip4_u32(ptr %host) nounwind {{
entry:
  %hints = alloca [48 x i8], align 8
  %res_slot = alloca ptr, align 8
  %direct = call i32 @inet_addr(ptr %host)
  %is_bad = icmp eq i32 %direct, -1
  br i1 %is_bad, label %do_dns, label %ret_ok
ret_ok:
  ret i32 %direct
do_dns:
  call void @llvm.memset.p0.i64(ptr %hints, i8 0, i64 48, i1 false)
  %fam_p = getelementptr inbounds i8, ptr %hints, i64 4
  store i32 2, ptr %fam_p, align 4
  store ptr null, ptr %res_slot, align 8
  %rc = call i32 @getaddrinfo(ptr %host, ptr null, ptr %hints, ptr %res_slot)
  %ok = icmp eq i32 %rc, 0
  br i1 %ok, label %got_res, label %ret_fail
got_res:
  %res = load ptr, ptr %res_slot, align 8
  %rn = icmp ne ptr %res, null
  br i1 %rn, label %read_ai, label %ret_fail
read_ai:
  %ap = getelementptr inbounds i8, ptr %res, i64 {ai_addr_off}
  %sa = load ptr, ptr %ap, align 8
  %ip_p = getelementptr inbounds i8, ptr %sa, i64 4
  %ip = load i32, ptr %ip_p, align 4
  call void @freeaddrinfo(ptr %res)
  ret i32 %ip
ret_fail:
  ret i32 -1
}}

define internal void @__fef9_fill_sockaddr_in(ptr %sa, i32 %ip, i32 %port) nounwind {{
entry:
  call void @llvm.memset.p0.i64(ptr %sa, i8 0, i64 16, i1 false)
{fill_family_ir}
  %p16 = trunc i32 %port to i16
  %np = call i16 @llvm.bswap.i16(i16 %p16)
  %pp = getelementptr inbounds i8, ptr %sa, i64 2
  store i16 %np, ptr %pp, align 2
  %ip_p = getelementptr inbounds i8, ptr %sa, i64 4
  store i32 %ip, ptr %ip_p, align 4
  ret void
}}

define internal i64 @__fef9_net_tcp_listen(ptr %host, i32 %port) nounwind {{
entry:
  %sa = alloca [16 x i8], align 4
  %opt = alloca i32, align 4
  %ip = call i32 @__fef9_net_resolve_ip4_u32(ptr %host)
  %fd32 = call i32 @socket(i32 2, i32 1, i32 6)
  %bad = icmp slt i32 %fd32, 0
  br i1 %bad, label %fail, label %setup
setup:
  store i32 1, ptr %opt, align 4
  call i32 @setsockopt(i32 %fd32, i32 {sol_sock}, i32 {so_reuse}, ptr %opt, i32 4)
  call void @__fef9_fill_sockaddr_in(ptr %sa, i32 %ip, i32 %port)
  %br = call i32 @bind(i32 %fd32, ptr %sa, i32 16)
  %b_ok = icmp eq i32 %br, 0
  br i1 %b_ok, label %do_listen, label %close_fail
do_listen:
  %lr = call i32 @listen(i32 %fd32, i32 16)
  %l_ok = icmp eq i32 %lr, 0
  br i1 %l_ok, label %ret_fd, label %close_fail
ret_fd:
  %fd64 = sext i32 %fd32 to i64
  ret i64 %fd64
close_fail:
  call i32 @close(i32 %fd32)
  ret i64 -1
fail:
  ret i64 -1
}}

define internal i32 @__fef9_net_tcp_local_port(i64 %fd) nounwind {{
entry:
  %sa = alloca [16 x i8], align 4
  %len = alloca i32, align 4
  %fd32 = trunc i64 %fd to i32
  call void @llvm.memset.p0.i64(ptr %sa, i8 0, i64 16, i1 false)
  store i32 16, ptr %len, align 4
  %rc = call i32 @getsockname(i32 %fd32, ptr %sa, ptr %len)
  %ok = icmp eq i32 %rc, 0
  br i1 %ok, label %read_p, label %fail
read_p:
  %pp = getelementptr inbounds i8, ptr %sa, i64 2
  %np = load i16, ptr %pp, align 2
  %hp = call i16 @llvm.bswap.i16(i16 %np)
  %p32 = zext i16 %hp to i32
  ret i32 %p32
fail:
  ret i32 -1
}}

define internal i64 @__fef9_net_tcp_accept(i64 %fd) nounwind {{
entry:
  %fd32 = trunc i64 %fd to i32
  %c32 = call i32 @accept(i32 %fd32, ptr null, ptr null)
  %c64 = sext i32 %c32 to i64
  ret i64 %c64
}}

define internal i64 @__fef9_net_tcp_connect(ptr %host, i32 %port) nounwind {{
entry:
  %sa = alloca [16 x i8], align 4
  %ip = call i32 @__fef9_net_resolve_ip4_u32(ptr %host)
  %ip_bad = icmp eq i32 %ip, -1
  br i1 %ip_bad, label %fail, label %open
open:
  %fd32 = call i32 @socket(i32 2, i32 1, i32 6)
  %bad = icmp slt i32 %fd32, 0
  br i1 %bad, label %fail, label %do_conn
do_conn:
  call void @__fef9_fill_sockaddr_in(ptr %sa, i32 %ip, i32 %port)
  %rc = call i32 @connect(i32 %fd32, ptr %sa, i32 16)
  %ok = icmp eq i32 %rc, 0
  br i1 %ok, label %ret_fd, label %close_fail
ret_fd:
  %fd64 = sext i32 %fd32 to i64
  ret i64 %fd64
close_fail:
  call i32 @close(i32 %fd32)
  ret i64 -1
fail:
  ret i64 -1
}}

define internal i64 @__fef9_net_tcp_read(i64 %fd, ptr %buf, i64 %len) nounwind {{
entry:
  %fd32 = trunc i64 %fd to i32
  %r = call i64 @recv(i32 %fd32, ptr %buf, i64 %len, i32 0)
  ret i64 %r
}}

define internal i64 @__fef9_net_tcp_write(i64 %fd, ptr %buf, i64 %len) nounwind {{
entry:
  %fd32 = trunc i64 %fd to i32
  %w = call i64 @send(i32 %fd32, ptr %buf, i64 %len, i32 0)
  ret i64 %w
}}

define internal i32 @__fef9_net_close(i64 %fd) nounwind {{
entry:
  %fd32 = trunc i64 %fd to i32
  %r = call i32 @close(i32 %fd32)
  ret i32 %r
}}

define internal i64 @__fef9_net_udp_bind(ptr %host, i32 %port) nounwind {{
entry:
  %sa = alloca [16 x i8], align 4
  %ip = call i32 @__fef9_net_resolve_ip4_u32(ptr %host)
  %fd32 = call i32 @socket(i32 2, i32 2, i32 17)
  %bad = icmp slt i32 %fd32, 0
  br i1 %bad, label %fail, label %do_bind
do_bind:
  call void @__fef9_fill_sockaddr_in(ptr %sa, i32 %ip, i32 %port)
  %rc = call i32 @bind(i32 %fd32, ptr %sa, i32 16)
  %ok = icmp eq i32 %rc, 0
  br i1 %ok, label %ret_fd, label %close_fail
ret_fd:
  %fd64 = sext i32 %fd32 to i64
  ret i64 %fd64
close_fail:
  call i32 @close(i32 %fd32)
  ret i64 -1
fail:
  ret i64 -1
}}

define internal i64 @__fef9_net_udp_send_to(i64 %fd, ptr %host, i32 %port, ptr %buf, i64 %len) nounwind {{
entry:
  %sa = alloca [16 x i8], align 4
  %fd32 = trunc i64 %fd to i32
  %ip = call i32 @__fef9_net_resolve_ip4_u32(ptr %host)
  call void @__fef9_fill_sockaddr_in(ptr %sa, i32 %ip, i32 %port)
  %s = call i64 @sendto(i32 %fd32, ptr %buf, i64 %len, i32 0, ptr %sa, i32 16)
  ret i64 %s
}}

define internal i64 @__fef9_net_udp_recv_from(i64 %fd, ptr %buf, i64 %len, ptr %out_port) nounwind {{
entry:
  %sa = alloca [16 x i8], align 4
  %salen = alloca i32, align 4
  %fd32 = trunc i64 %fd to i32
  call void @llvm.memset.p0.i64(ptr %sa, i8 0, i64 16, i1 false)
  store i32 16, ptr %salen, align 4
  %r = call i64 @recvfrom(i32 %fd32, ptr %buf, i64 %len, i32 0, ptr %sa, ptr %salen)
  %pp = getelementptr inbounds i8, ptr %sa, i64 2
  %np = load i16, ptr %pp, align 2
  %hp = call i16 @llvm.bswap.i16(i16 %np)
  %p32 = zext i16 %hp to i32
  store i32 %p32, ptr %out_port, align 4
  ret i64 %r
}}

define internal i64 @__fef9_net_dns_resolve_v4(ptr %host, ptr %out_buf, i64 %max_len) nounwind {{
entry:
  %ip = call i32 @__fef9_net_resolve_ip4_u32(ptr %host)
  %bad = icmp eq i32 %ip, -1
  br i1 %bad, label %fail, label %fmt
fmt:
  %s = call ptr @inet_ntoa(i32 %ip)
  %sn = icmp eq ptr %s, null
  br i1 %sn, label %fail, label %copy
copy:
  %slen = call i64 @strlen(ptr %s)
  %lim = sub i64 %max_len, 1
  %lt = icmp slt i64 %slen, %lim
  %cp = select i1 %lt, i64 %slen, i64 %lim
  call void @llvm.memcpy.p0.p0.i64(ptr %out_buf, ptr %s, i64 %cp, i1 false)
  %np = getelementptr inbounds i8, ptr %out_buf, i64 %cp
  store i8 0, ptr %np, align 1
  ret i64 %cp
fail:
  ret i64 -1
}}
"#
    )
}

fn render_os_tls_ir(plat: TargetPlatform) -> String {
    if plat == TargetPlatform::Windows {
        r#"
@.str.fef9_wagent = private unnamed_addr constant [9 x i16] [ i16 70, i16 69, i16 70, i16 57, i16 47, i16 48, i16 46, i16 55, i16 0 ], align 2
@.str.fef9_wget = private unnamed_addr constant [4 x i16] [ i16 71, i16 69, i16 84, i16 0 ], align 2

define internal ptr @__fef9_ascii_to_utf16(ptr %src) nounwind {
entry:
  %i_slot = alloca i64, align 8
  %len = call i64 @strlen(ptr %src)
  %cnt = add i64 %len, 1
  %buf = call ptr @calloc(i64 %cnt, i64 2)
  store i64 0, ptr %i_slot, align 8
  br label %lh
lh:
  %i = load i64, ptr %i_slot, align 8
  %cond = icmp slt i64 %i, %len
  br i1 %cond, label %lb, label %done
lb:
  %sp = getelementptr inbounds i8, ptr %src, i64 %i
  %b = load i8, ptr %sp, align 1
  %w = zext i8 %b to i16
  %dp = getelementptr inbounds i16, ptr %buf, i64 %i
  store i16 %w, ptr %dp, align 2
  %ni = add i64 %i, 1
  store i64 %ni, ptr %i_slot, align 8
  br label %lh
done:
  ret ptr %buf
}

define internal ptr @__fef9_tls_https_get(ptr %host, ptr %path, ptr %out_status, ptr %out_len) nounwind {
entry:
  %buf_slot = alloca ptr, align 8
  %cap_slot = alloca i64, align 8
  %len_slot = alloca i64, align 8
  %sc_slot = alloca i32, align 4
  %sc_sz = alloca i32, align 4
  %read_n = alloca i32, align 4

  store i32 0, ptr %out_status, align 4
  store i64 0, ptr %out_len, align 8
  %init_buf = call ptr @calloc(i64 1, i64 4096)
  store ptr %init_buf, ptr %buf_slot, align 8
  store i64 4096, ptr %cap_slot, align 8
  store i64 0, ptr %len_slot, align 8

  %whost = call ptr @__fef9_ascii_to_utf16(ptr %host)
  %wpath = call ptr @__fef9_ascii_to_utf16(ptr %path)

  %hses = call ptr @WinHttpOpen(ptr @.str.fef9_wagent, i32 0, ptr null, ptr null, i32 0)
  %sn_null = icmp eq ptr %hses, null
  br i1 %sn_null, label %free_w, label %do_conn
do_conn:
  %hcon = call ptr @WinHttpConnect(ptr %hses, ptr %whost, i16 443, i32 0)
  %cn_null = icmp eq ptr %hcon, null
  br i1 %cn_null, label %close_ses, label %do_req
do_req:
  %hreq = call ptr @WinHttpOpenRequest(ptr %hcon, ptr @.str.fef9_wget, ptr %wpath, ptr null, ptr null, ptr null, i32 8388608)
  %rq_null = icmp eq ptr %hreq, null
  br i1 %rq_null, label %close_con, label %do_send
do_send:
  %ok_s = call i32 @WinHttpSendRequest(ptr %hreq, ptr null, i32 0, ptr null, i32 0, i32 0, i64 0)
  %s_ok = icmp ne i32 %ok_s, 0
  br i1 %s_ok, label %do_recv, label %close_req
do_recv:
  %ok_r = call i32 @WinHttpReceiveResponse(ptr %hreq, ptr null)
  %r_ok = icmp ne i32 %ok_r, 0
  br i1 %r_ok, label %query_sc, label %close_req
query_sc:
  store i32 0, ptr %sc_slot, align 4
  store i32 4, ptr %sc_sz, align 4
  call i32 @WinHttpQueryHeaders(ptr %hreq, i32 536870931, ptr null, ptr %sc_slot, ptr %sc_sz, ptr null)
  %sc = load i32, ptr %sc_slot, align 4
  store i32 %sc, ptr %out_status, align 4
  br label %read_loop
read_loop:
  %cur_len = load i64, ptr %len_slot, align 8
  %cur_cap = load i64, ptr %cap_slot, align 8
  %avail = sub i64 %cur_cap, %cur_len
  %need_grow = icmp slt i64 %avail, 1024
  br i1 %need_grow, label %grow, label %do_read
grow:
  %ncap = mul i64 %cur_cap, 2
  %ob = load ptr, ptr %buf_slot, align 8
  %nb = call ptr @realloc(ptr %ob, i64 %ncap)
  store ptr %nb, ptr %buf_slot, align 8
  store i64 %ncap, ptr %cap_slot, align 8
  br label %do_read
do_read:
  store i32 0, ptr %read_n, align 4
  %cbuf = load ptr, ptr %buf_slot, align 8
  %clen = load i64, ptr %len_slot, align 8
  %ccap = load i64, ptr %cap_slot, align 8
  %rem0 = sub i64 %ccap, %clen
  %rem = sub i64 %rem0, 1
  %rem32 = trunc i64 %rem to i32
  %dst = getelementptr inbounds i8, ptr %cbuf, i64 %clen
  %rok = call i32 @WinHttpReadData(ptr %hreq, ptr %dst, i32 %rem32, ptr %read_n)
  %rn = load i32, ptr %read_n, align 4
  %rn64 = zext i32 %rn to i64
  %nlen = add i64 %clen, %rn64
  store i64 %nlen, ptr %len_slot, align 8
  %np = getelementptr inbounds i8, ptr %cbuf, i64 %nlen
  store i8 0, ptr %np, align 1
  %rok_b = icmp ne i32 %rok, 0
  %rn_pos = icmp ugt i32 %rn, 0
  %more = and i1 %rok_b, %rn_pos
  br i1 %more, label %read_loop, label %close_req
close_req:
  call i32 @WinHttpCloseHandle(ptr %hreq)
  br label %close_con
close_con:
  call i32 @WinHttpCloseHandle(ptr %hcon)
  br label %close_ses
close_ses:
  call i32 @WinHttpCloseHandle(ptr %hses)
  br label %free_w
free_w:
  call void @free(ptr %whost)
  call void @free(ptr %wpath)
  %flen = load i64, ptr %len_slot, align 8
  store i64 %flen, ptr %out_len, align 8
  %fbuf = load ptr, ptr %buf_slot, align 8
  ret ptr %fbuf
}
"#.to_string()
    } else {
        r#"
define internal ptr @__fef9_tls_https_get(ptr %host, ptr %path, ptr %out_status, ptr %out_len) nounwind {
entry:
  store i32 0, ptr %out_status, align 4
  store i64 0, ptr %out_len, align 8
  %buf = call ptr @calloc(i64 1, i64 16)
  ret ptr %buf
}
"#.to_string()
    }
}
