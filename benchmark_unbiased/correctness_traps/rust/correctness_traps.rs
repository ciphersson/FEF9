use std::env;
use std::fs;
use std::hint::black_box;

fn main() {
    let args: Vec<String> = env::args().collect();
    let dir = args.get(1).map(String::as_str).unwrap_or("inputs");

    // Trap 1: i64 overflow (wraps in release mode, panics in debug mode)
    let a: i64 = black_box(i64::MAX);
    let b: i64 = black_box(1);
    let ovf = a + b;
    println!("overflow_release={}", ovf);

    // Trap 2: empty file
    let empty_bytes = fs::read(format!("{}\\empty.txt", dir)).expect("open empty.txt");
    println!("empty_bytes={}", empty_bytes.len());

    // Trap 3: byte vs Unicode scalar length/indexing on UTF-8 "café🚀"
    let utf8_bytes = fs::read(format!("{}\\utf8_sample.txt", dir)).expect("open utf8_sample.txt");
    let s = String::from_utf8(utf8_bytes.clone()).expect("valid utf8");
    let idx3_char = s.chars().nth(3).unwrap();
    println!(
        "utf8_bytes={} str_len_bytes={} chars_count={} idx3_char={:?} idx3_byte=0x{:02x}",
        utf8_bytes.len(),
        s.len(),
        s.chars().count(),
        idx3_char,
        s.as_bytes()[3]
    );

    // Trap 4: sorting mixed-case strings (Unicode scalar / ASCII code-point order)
    let mut words = vec!["Banana", "apple", "Cherry", "apricot", "APPLE"];
    words.sort();
    println!("sorted={}", words.join(","));
}
