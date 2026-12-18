fn main() {
    let n = std::hint::black_box(10000000usize);
    let mut a: Vec<i64> = (0..n as i64).map(|i| i % 1000).collect();
    let mut b = vec![0i64; n];
    let mut s = 0i64;
    for r in 0..30usize {
        a[r] = r as i64 * 3;
        b.copy_from_slice(&a);
        s += b[(r * 7919) % n] + b[r];
    }
    println!("{}", s);
}
