use std::fmt::Write;
fn main() {
    let n = std::hint::black_box(2000000i64);
    let mut s = String::new();
    for i in 0..n {
        write!(s, "{}", i * 7919 - 5000000000).unwrap();
        s.push(',');
        write!(s, "{}", i as f64 + 0.125 * (1 + i % 7) as f64).unwrap();
        s.push(';');
    }
    let c = s.bytes().filter(|&b| b == b'5').count();
    println!("{} {}", s.len(), c);
}
