fn main() {
    let n = std::hint::black_box(2000000);
    let mut x = 7i64;
    let mut t = String::with_capacity(n * 4);
    let c = |v: i64| (97 + v % 26) as u8 as char;
    for _ in 0..n {
        x = (x * 1103515245 + 12345) % 2147483648;
        t.push(c(x)); t.push(c(x / 26)); t.push(c(x / 676)); t.push(' ');
    }
    let mut achou = 0;
    for _ in 0..300 {
        x = (x * 1103515245 + 12345) % 2147483648;
        let ag: String = [c(x), c(x / 26), ' ', c(x / 676), c(x / 17576)].iter().collect();
        if t.contains(ag.as_str()) { achou += 1; }
    }
    println!("{} {}", t.len(), achou);
}
