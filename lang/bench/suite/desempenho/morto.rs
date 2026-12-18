fn registra(i: i64) { println!("nunca {}", i); }
#[allow(unused_variables)]
fn main() {
    let n = std::hint::black_box(300000000i64);
    let depurar = false;
    let mut s = 0i64;
    for i in 0..n {
        let nada = i * 3 + 7;
        let outra = nada * 2;
        if depurar { registra(i); }
        if i < 0 { s -= 1000; }
        s += i & 7;
    }
    println!("{}", s);
}
