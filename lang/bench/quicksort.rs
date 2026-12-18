fn ordena(a: &mut [i64], lo: i64, hi: i64) {
    if lo >= hi { return; }
    let p = a[((lo + hi) / 2) as usize];
    let (mut i, mut j) = (lo, hi);
    while i <= j {
        while a[i as usize] < p { i += 1; }
        while a[j as usize] > p { j -= 1; }
        if i <= j { a.swap(i as usize, j as usize); i += 1; j -= 1; }
    }
    ordena(a, lo, j); ordena(a, i, hi);
}
fn main() {
    let n = std::hint::black_box(3000000usize);
    let mut a = vec![0i64; n];
    let mut x = 42i64;
    for i in 0..n { x = (x * 1103515245 + 12345) % 2147483648; a[i] = x; }
    ordena(&mut a, 0, n as i64 - 1);
    println!("{} {} {}", a[0], a[n / 2], a[n - 1]);
}
