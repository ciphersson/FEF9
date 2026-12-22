use fef9c::borrowck::BorrowChecker;
use fef9c::codegen::{CompileMode, LlvmEmitter};
use fef9c::effects::EffectChecker;
use fef9c::ffi_audit::audit_program;
use fef9c::frontend::parse_source;
use fef9c::typeck::TypeChecker;

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn next_usize(&mut self, bound: usize) -> usize {
        if bound == 0 { 0 } else { (self.next_u64() as usize) % bound }
    }
}

const SEEDS: &[&str] = &[
    "module m\npub fn main() -> i32 effects [no_alloc] { let x: i64 = 1 + 2 * 3\n return x as i32 }\n",
    "struct S { a: u3, b: u5, c: f32 }\npub fn f(p: &[i64], s: &str) -> i64 { return p[0] + s.len }\n",
    "pub fn g() -> u128 { let a: u128 = 123u128\n let b: u128 = 456u128\n return a / b }\n",
    "pub fn h() { let a: f64[2, 2] = [1.0, 2.0, 3.0, 4.0]\n let b = a @ a\n let x = b[0, 1] }\n",
    "extern \"C\" fn foo(x: ptr, ...) -> i32\npub fn k() effects [ffi] { unsafe { foo(\"hi\") } }\n",
    "@packed struct R { lo: u4, hi: u4 }\npub fn z() { let mut r = R { lo: 1, hi: 2 }\n r.lo = 3 }\n",
    "pub fn loopf(n: i64) -> i64 { let mut s = 0\n for i in 0..n { if i == 3 { break }\n s += i }\n return s }\n",
    "enum E { A = 1, B = 2 }\npub fn m(v: i64) { match v { E::A => print_i64(1), _ => print_i64(2) } }\n",
    "struct Pair<A, B> { a: A, b: B }\npub fn sw<T>(x: T) -> Option<T> { return Some(x) }\n",
    "trait Sc { fn sc(&self) -> i64 }\nenum Sh { C(f64), R { w: f64 }, P }\npub fn f(s: Sh) { if let Sh::C(r) = s { print_f64(r) } }\n",
    "pub fn g() -> Result<i64, i32> { let x: Option<i64> = None\n let r: Result<i64, i32> = Ok(1)\n let v = r?\n return Ok(v) }\n",
    "pub fn cl() -> i64 { let b = 5\n let f = |x: i64| -> i64 { return x + b }\n return f(3) }\n",
    "mod foo\n@json struct U { id: i64, name: String }\npub fn j() { let v: Vec<i64> = Vec::<i64>::new() }\n",
];

const TOKENS: &[&str] = &[
    "fn", "pub", "let", "mut", "struct", "enum", "impl", "for", "in", "while", "loop", "if",
    "else", "match", "arena", "unsafe", "return", "break", "continue", "effects", "pre", "post",
    "i64", "u128", "f32", "f64", "u3", "ptr", "&str", "&[i64]", "=>", "->", "::", "..", "@",
    "(", ")", "{", "}", "[", "]", "<", ">", ",", ":", "=", "+", "-", "*", "/", "%", "&", "|",
    "\"", "/*", "*/", "//", "\n", ";", "0x1", "1.5f32", "99u128", "x", "main", "foo", "sizeof",
    "trait", "Option<i64>", "Result<i64, i32>", "Some", "None", "Ok", "Err", "?", ">>", "::<i64>",
    "mod", "String", "Vec<i64>", "HashMap<i64, i64>", "Box<i64>", "fn(i64) -> i64", "||", "|x|",
];

fn run_pipeline(src: &str) {
    let (prog, _diags) = parse_source(src);
    let _ = TypeChecker::new().check_program(&prog);
    let _ = EffectChecker::new(CompileMode::Managed, &[]).check_program(&prog);
    let mut bc = BorrowChecker::new();
    bc.check_no_manual_lifetimes(src);
    bc.check_program(&prog);
    let _ = bc.finish();
    let _ = audit_program(&prog);
    let _ = LlvmEmitter::new("x86_64-pc-windows-msvc", CompileMode::Managed).emit_program_checked(&prog);
}

#[test]
fn fuzz_smoke_5000_inputs_zero_panics() {
    let mut rng = Rng(0xFEF9_6000_DEAD_BEEFu64);
    for i in 0..5000 {
        let input = match i % 4 {
            0 => {
                // Truncated + mutated seed bytes
                let seed = SEEDS[rng.next_usize(SEEDS.len())];
                let mut bytes = seed.as_bytes().to_vec();
                let flips = 1 + rng.next_usize(6);
                for _ in 0..flips {
                    if !bytes.is_empty() {
                        let idx = rng.next_usize(bytes.len());
                        let ch = 32u8 + (rng.next_usize(95) as u8);
                        bytes[idx] = ch;
                    }
                }
                if rng.next_usize(3) == 0 && bytes.len() > 4 {
                    let new_len = rng.next_usize(bytes.len());
                    bytes.truncate(new_len);
                }
                String::from_utf8_lossy(&bytes).into_owned()
            }
            1 => {
                // Random token soup
                let n = 1 + rng.next_usize(35);
                let mut s = String::new();
                for _ in 0..n {
                    s.push_str(TOKENS[rng.next_usize(TOKENS.len())]);
                    s.push(' ');
                }
                s
            }
            2 => {
                // Deep delimiter stress
                let d = 1 + rng.next_usize(40);
                let opens = ["(", "{", "[", "unsafe { "][rng.next_usize(4)];
                let closes = [")", "}", "]", "}"][rng.next_usize(4)];
                format!("{}{}", opens.repeat(d), closes.repeat(rng.next_usize(d + 2)))
            }
            _ => {
                // Unclosed strings, comments, weird escapes, wide ints
                let base = SEEDS[rng.next_usize(SEEDS.len())];
                let tail = ["\"abc\\x", "/* nested /*", "123456789012345678901234567890123456789", "a[1..][2,3]@b?", "let: = &mut []"][rng.next_usize(5)];
                format!("{}\n{}", base, tail)
            }
        };
        run_pipeline(&input);
    }
}
