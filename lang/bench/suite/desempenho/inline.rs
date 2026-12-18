fn mistura(a: i64, b: i64) -> i64 { (a ^ b) + (a & 255) }
fn limita(v: i64) -> i64 { v & 1023 }
fn main() {
    let n = std::hint::black_box(300000000i64);
    let mut s = 0i64;
    for i in 0..n { s += limita(mistura(i, i >> 3)); }
    println!("{}", s);
}
