fn main() {
    let n = std::hint::black_box(300000000i64);
    let m = 1000000007i64;
    let (mut a, mut b) = (0i64, 1i64);
    for _ in 0..n { let c = (a + b) % m; a = b; b = c; }
    println!("{}", a);
}
