fn main() {
    let n = std::hint::black_box(200000000i64);
    let mut total = 0i64;
    for i in 0..n { total += (i * 7) % 13 - 6; }
    println!("{}", total);
}
