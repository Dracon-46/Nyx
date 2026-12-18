fn a(i: usize, j: usize) -> f64 { 1.0 / (((i + j) * (i + j + 1) / 2 + i + 1) as f64) }
fn mult_av(v: &[f64], av: &mut [f64], n: usize) { for i in 0..n { let mut s = 0.0; for j in 0..n { s += a(i, j) * v[j]; } av[i] = s; } }
fn mult_atv(v: &[f64], atv: &mut [f64], n: usize) { for i in 0..n { let mut s = 0.0; for j in 0..n { s += a(j, i) * v[j]; } atv[i] = s; } }
fn mult_atav(v: &[f64], out: &mut [f64], tmp: &mut [f64], n: usize) { mult_av(v, tmp, n); mult_atv(tmp, out, n); }
fn main() {
    let n = std::hint::black_box(2000usize);
    let mut u = vec![1.0f64; n]; let mut v = vec![0.0f64; n]; let mut tmp = vec![0.0f64; n];
    for _ in 0..10 { mult_atav(&u, &mut v, &mut tmp, n); mult_atav(&v, &mut u, &mut tmp, n); }
    let (mut vbv, mut vv) = (0.0, 0.0);
    for i in 0..n { vbv += u[i] * v[i]; vv += v[i] * v[i]; }
    let r = vbv / vv;
    let mut x = r;
    for _ in 0..60 { x = (x + r / x) / 2.0; }
    println!("{}", (x * 1000000000.0) as i64);
}
