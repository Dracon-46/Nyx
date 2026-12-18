fn main() {
    let lim = std::hint::black_box(3000000i64);
    let (mut melhor, mut quem) = (0i64, 0i64);
    for n in 1..lim {
        let (mut x, mut p) = (n, 0i64);
        while x != 1 { if x % 2 == 0 { x /= 2 } else { x = 3 * x + 1 } p += 1; }
        if p > melhor { melhor = p; quem = n; }
    }
    println!("{}\n{}", quem, melhor);
}
