fn main() {
    let n = std::hint::black_box(200000000i64);
    let mut s = 0i64;
    for i in 0..n { s += (i * i + 3 * i) % 1000 + (i * i + 3 * i) % 1001 + (i * i + 3 * i) % 1002; }
    println!("{}", s);
}
