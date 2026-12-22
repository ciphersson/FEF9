fn main() {
    const N: usize = 1024;
    let mut a = vec![0.0f64; N * N];
    let mut b = vec![0.0f64; N * N];
    let mut c = vec![0.0f64; N * N];

    for i in 0..N {
        let row = i * N;
        for j in 0..N {
            a[row + j] = ((i * 131 + j * 17) % 100) as f64 * 0.01;
            b[row + j] = ((i * 19 + j * 97) % 100) as f64 * 0.01;
        }
    }

    for i in 0..N {
        let i_off = i * N;
        for k in 0..N {
            let a_ik = a[i_off + k];
            let k_off = k * N;
            for j in 0..N {
                c[i_off + j] += a_ik * b[k_off + j];
            }
        }
    }

    let mut diag_sum = 0.0f64;
    for i in 0..N {
        diag_sum += c[i * N + i];
    }

    println!("diag_sum_scaled={}", (diag_sum * 1000.0) as i64);
    println!("c00_scaled={}", (c[0] * 1000.0) as i64);
    println!("clast_scaled={}", (c[(N - 1) * N + (N - 1)] * 1000.0) as i64);
}
