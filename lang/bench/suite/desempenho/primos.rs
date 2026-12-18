fn eh_primo(n: i64) -> bool {
    if n < 2 { return false; }
    if n % 2 == 0 { return n == 2; }
    let mut d = 3;
    while d * d <= n { if n % d == 0 { return false; } d += 2; }
    true
}
fn main() {
    let lim = std::hint::black_box(2000000i64);
    let c = (0..lim).filter(|&n| eh_primo(n)).count();
    println!("{}", c);
}
