const N: usize = 512;
fn lu_factorize(a: &mut [f64]) {
    for k in 0..N {
        let diag = a[k * N + k];
        let (left, right) = a.split_at_mut((k + 1) * N);
        let pivot_col = &mut left[k * N + (k + 1)..(k + 1) * N];
        for x in pivot_col.iter_mut() { *x /= diag; }
        for j in (k + 1)..N {
            let col_off = (j - (k + 1)) * N;
            let b_kj = right[col_off + k];
            let trailing = &mut right[col_off + (k + 1)..col_off + N];
            for (t, p) in trailing.iter_mut().zip(pivot_col.iter()) { *t -= *p * b_kj; }
        }
    }
}
fn main() {
    let mut a = vec![1.0_f64; N * N];
    for i in 0..N { a[i * N + i] = N as f64; }
    lu_factorize(&mut a);
    println!("{}", a[(N - 1) * N + (N - 1)]);
}
