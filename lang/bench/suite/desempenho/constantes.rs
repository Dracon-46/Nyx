fn main() {
    let n = std::hint::black_box(300000000i64);
    let mut s = 0i64;
    for i in 0..n {
        let segundos = 60i64 * 60 * 24 * 365;
        let mascara = 2i64.pow(10) - 1;
        s += (segundos % 1000) + (i & mascara) - (1i64 << 4) * 3;
    }
    println!("{}", s);
}
