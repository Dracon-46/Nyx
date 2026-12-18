const T: usize = 65536;
fn h(s: &[u8]) -> usize { let mut x: u32 = 2166136261; for &c in s { x ^= c as u32; x = x.wrapping_mul(16777619); } x as usize }
fn conta(s: &[u8], k: usize, alvo: &[u8]) {
    let mut chave: Vec<Option<usize>> = vec![None; T];
    let mut valor = vec![0i64; T];
    let mut tam = 0;
    let acha = |chave: &Vec<Option<usize>>, w: &[u8]| -> (usize, bool) {
        let mut i = h(w) & (T - 1);
        while let Some(p) = chave[i] { if &s[p..p + k] == w { return (i, true); } i = (i + 1) & (T - 1); }
        (i, false)
    };
    for i in 0..=s.len() - k {
        let (j, achou) = acha(&chave, &s[i..i + k]);
        if !achou { chave[j] = Some(i); tam += 1; }
        valor[j] += 1;
    }
    let (j, achou) = acha(&chave, &alvo[..k]);
    println!("{} {} {}", k, tam, if achou { valor[j] } else { 0 });
}
fn main() {
    let n = std::hint::black_box(5000000);
    let mut x = 42i64;
    let mut s = Vec::with_capacity(n);
    for _ in 0..n { x = (x * 1103515245 + 12345) % 2147483648; s.push(b"ACGT"[((x >> 16) % 4) as usize]); }
    for k in [1, 2, 3, 4, 6] { conta(&s, k, b"GGTATTTTAATT"); }
}
