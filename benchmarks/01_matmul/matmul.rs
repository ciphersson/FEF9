const N: usize = 1024;
fn bench_matmul(a: &[f64], b: &[f64], out: &mut [f64]) {
    for j in 0..N {
        for k in 0..N {
            let b_kj = b[j * N + k];
            let a_col = &a[k * N..(k + 1) * N];
            let c_col = &mut out[j * N..(j + 1) * N];
            for i in 0..N { c_col[i] += a_col[i] * b_kj; }
        }
    }
}
fn main() {
    let a = vec![1.0_f64; N * N];
    let b = vec![1.0_f64; N * N];
    let mut out = vec![0.0_f64; N * N];
    bench_matmul(&a, &b, &mut out);
    println!("{}", out[0]);
}
