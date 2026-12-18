fn main() {
    let n = std::hint::black_box(1600i64);
    let mut total = 0i64;
    for y in 0..n {
        let ci = 2.0 * y as f64 / n as f64 - 1.0;
        for x in 0..n {
            let cr = 2.0 * x as f64 / n as f64 - 1.5;
            let (mut zr, mut zi, mut k) = (0.0f64, 0.0f64, 0);
            while k < 50 && zr * zr + zi * zi <= 4.0 {
                let t = zr * zr - zi * zi + cr; zi = 2.0 * zr * zi + ci; zr = t; k += 1;
            }
            if k == 50 { total += 1; }
        }
    }
    println!("{}", total);
}
