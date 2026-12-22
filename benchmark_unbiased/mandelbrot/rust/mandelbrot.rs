use std::env;
use std::fs;

fn fnv1a_64(data: &[u8]) -> u64 {
    let mut h: u64 = 14695981039346656037;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let out_path = args.get(1).map(String::as_str).unwrap_or("out.pbm");
    const W: usize = 2000;
    const H: usize = 2000;
    const MAX_ITER: i32 = 50;
    let header = b"P4\n2000 2000\n";
    let row_bytes = W / 8;
    let mut buf = vec![0u8; header.len() + H * row_bytes];
    buf[..header.len()].copy_from_slice(header);

    let mut pos = header.len();
    for y in 0..H {
        let ci = (2.0 * y as f64) / H as f64 - 1.0;
        let mut byte_acc: u8 = 0;
        let mut bit_num = 0;
        for x in 0..W {
            let cr = (2.0 * x as f64) / W as f64 - 1.5;
            let (mut zr, mut zi, mut tr, mut ti) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            let mut iter = 0;
            while iter < MAX_ITER && tr + ti <= 4.0 {
                zi = 2.0 * zr * zi + ci;
                zr = tr - ti + cr;
                tr = zr * zr;
                ti = zi * zi;
                iter += 1;
            }
            byte_acc <<= 1;
            if tr + ti <= 4.0 {
                byte_acc |= 1;
            }
            bit_num += 1;
            if bit_num == 8 {
                buf[pos] = byte_acc;
                pos += 1;
                byte_acc = 0;
                bit_num = 0;
            }
        }
    }

    fs::write(out_path, &buf).expect("Failed to write PBM");
    println!("{}", fnv1a_64(&buf));
}
