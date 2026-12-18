const B: u32 = 21;
const T: usize = 1 << B;
struct Tab { k: Vec<i64>, v: Vec<i64>, u: Vec<bool>, tam: i64 }
fn h(x: i64) -> usize { ((x as u64).wrapping_mul(0x9E3779B97F4A7C15) >> (64 - B)) as usize }
impl Tab {
    fn acha(&self, x: i64) -> Option<usize> {
        let mut i = h(x);
        while self.u[i] { if self.k[i] == x { return Some(i); } i = (i + 1) & (T - 1); }
        None
    }
    fn get(&self, x: i64, p: i64) -> i64 { match self.acha(x) { Some(i) => self.v[i], None => p } }
    fn poe(&mut self, x: i64, val: i64) {
        let mut i = h(x);
        while self.u[i] { if self.k[i] == x { self.v[i] = val; return; } i = (i + 1) & (T - 1); }
        self.u[i] = true; self.k[i] = x; self.v[i] = val; self.tam += 1;
    }
}
fn main() {
    let mut t = Tab { k: vec![0; T], v: vec![0; T], u: vec![false; T], tam: 0 };
    let n = std::hint::black_box(2000000i64);
    for i in 0..n { let x = (i * 7919) % 1000003; let g = t.get(x, 0); t.poe(x, g + 1); }
    let mut s = 0i64;
    for i in 0..1000003i64 { s += t.get(i, 0) * (i % 7); }
    println!("{} {}", t.tam, s);
}
