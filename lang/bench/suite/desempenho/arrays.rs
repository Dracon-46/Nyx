fn main() {
    let n = std::hint::black_box(30000000i64);
    let mut a: Vec<i64> = Vec::new();
    for i in 0..n { a.push((i * 7) % 1000); }
    let mut s = 0i64;
    for k in 0..10 { for i in 0..n as usize { s += a[i] * k; } }
    println!("{}", s);
}
