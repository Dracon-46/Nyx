const T: usize = 65536;
fn h(s: &[u8; 3]) -> usize {
    let mut x: u32 = 2166136261;
    for &c in s { x ^= c as u32; x = x.wrapping_mul(16777619); }
    x as usize
}
fn main() {
    let mut k = vec![[0u8; 3]; T]; let mut v = vec![0i64; T]; let mut u = vec![false; T];
    let mut tam = 0i64;
    let mut x = 7i64;
    let n = std::hint::black_box(2000000);
    for _ in 0..n {
        x = (x * 1103515245 + 12345) % 2147483648;
        let w = [(97 + x % 26) as u8, (97 + (x / 26) % 26) as u8, (97 + (x / 676) % 26) as u8];
        let mut i = h(&w) & (T - 1);
        loop {
            if !u[i] { u[i] = true; k[i] = w; v[i] = 0; tam += 1; break; }
            if k[i] == w { break; }
            i = (i + 1) & (T - 1);
        }
        v[i] += 1;
    }
    let get = |w: &[u8; 3]| { let mut i = h(w) & (T - 1); while u[i] { if &k[i] == w { return v[i]; } i = (i + 1) & (T - 1); } 0 };
    println!("{} {} {}", tam, get(b"abc"), get(b"zzz"));
}
