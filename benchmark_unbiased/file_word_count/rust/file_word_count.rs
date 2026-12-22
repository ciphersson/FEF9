use std::collections::HashMap;
use std::env;
use std::fs;

fn main() {
    let args: Vec<String> = env::args().collect();
    let path = args.get(1).map(String::as_str).unwrap_or("word_count_100mb.txt");
    let mut data = fs::read(path).expect("Failed to read input file");
    for b in data.iter_mut() {
        if *b >= b'A' && *b <= b'Z' {
            *b += 32;
        }
    }

    let mut counts: HashMap<&[u8], u64> = HashMap::with_capacity(4096);
    let mut start: Option<usize> = None;
    for (i, &b) in data.iter().enumerate() {
        if b >= b'a' && b <= b'z' {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(s) = start {
            *counts.entry(&data[s..i]).or_insert(0) += 1;
            start = None;
        }
    }
    if let Some(s) = start {
        *counts.entry(&data[s..]).or_insert(0) += 1;
    }

    let mut items: Vec<(&[u8], u64)> = counts.into_iter().collect();
    items.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));

    let limit = items.len().min(100);
    for (w, c) in &items[..limit] {
        let s = std::str::from_utf8(w).unwrap();
        println!("{} {}", s, c);
    }
}
