fn main() {
    let n = std::hint::black_box(512usize);
    let mut g = vec![vec![0i64; n]; n];
    let mut h = vec![vec![0i64; n]; n];
    let mut x = 1i64;
    for i in 0..n { for j in 0..n { x = (x * 1103515245 + 12345) % 2147483648; g[i][j] = (x >> 16) & 1; } }
    for _ in 0..200 {
        for i in 1..n - 1 {
            for j in 1..n - 1 {
                let v = g[i-1][j-1] + g[i-1][j] + g[i-1][j+1] + g[i][j-1] + g[i][j+1] + g[i+1][j-1] + g[i+1][j] + g[i+1][j+1];
                h[i][j] = if v == 3 || (v == 2 && g[i][j] == 1) { 1 } else { 0 };
            }
        }
        std::mem::swap(&mut g, &mut h);
    }
    let vivas: i64 = g.iter().map(|l| l.iter().sum::<i64>()).sum();
    println!("{}", vivas);
}
