struct Ponto { x: i64, y: i64 }
fn main() {
    let n = std::hint::black_box(10000000i64);
    let mut anel: Vec<Box<Ponto>> = (0..1000).map(|_| Box::new(Ponto { x: 0, y: 0 })).collect();
    let mut s = 0i64;
    for i in 0..n {
        let k = (i % 1000) as usize;
        s += anel[k].x - anel[k].y;
        anel[k] = Box::new(Ponto { x: i, y: i % 7 });
    }
    println!("{}", s);
}
