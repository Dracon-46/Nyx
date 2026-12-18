fn main() {
    let n = std::hint::black_box(4096usize);
    let xs: Vec<f64> = (0..n).map(|i| (i % 17) as f64 * 0.25).collect();
    let mut ys = vec![0.0f64; n];
    let ks: Vec<i64> = (0..n).map(|i| (i % 31) as i64).collect();
    let mut t = 0i64;
    for r in 0..100000i64 {
        for i in 0..n { ys[i] = ys[i] * 0.5 + xs[i]; }
        for i in 0..n { t += ks[i] ^ r; }
    }
    let s: f64 = ys.iter().sum();
    println!("{} {}", (s * 1000.0) as i64, t);
}
