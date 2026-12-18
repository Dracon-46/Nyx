enum Arvore { Folha, No(Box<Arvore>, Box<Arvore>) }
fn cria(d: i64) -> Box<Arvore> {
    if d == 0 { return Box::new(Arvore::Folha); }
    Box::new(Arvore::No(cria(d - 1), cria(d - 1)))
}
fn conta(t: &Arvore) -> i64 {
    match t { Arvore::No(e, d) => 1 + conta(e) + conta(d), Arvore::Folha => 1 }
}
fn main() {
    let maxd = std::hint::black_box(14i64);
    let mut total = 0i64;
    let mut d = 4;
    while d <= maxd {
        let it = 1i64 << (maxd - d + 4);
        for _ in 0..it { let t = cria(d); total += conta(&t); }
        d += 2;
    }
    println!("{}", total);
}
