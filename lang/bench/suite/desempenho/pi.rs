fn main() {
    let n = std::hint::black_box(400000000i64);
    let (mut s, mut sinal) = (0.0f64, 1.0f64);
    for k in 0..n { s += sinal / (2 * k + 1) as f64; sinal = -sinal; }
    println!("{}", (s * 4.0 * 100000000.0) as i64);
}
