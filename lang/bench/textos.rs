use std::fmt::Write;
fn main() {
    let n = std::hint::black_box(300000i64);
    let mut s = String::new();
    for i in 0..n { write!(s, "{}", i).unwrap(); }
    let c = s.bytes().filter(|&b| b == b'7').count();
    println!("{} {}", s.len(), c);
}
