use std::fmt::Write;
fn main() {
    let n = std::hint::black_box(1000000i64);
    let mut x = 3i64;
    let mut csv = String::new();
    let c = |v: i64| (97 + v % 26) as u8 as char;
    for i in 0..n {
        x = (x * 1103515245 + 12345) % 2147483648;
        writeln!(csv, "{},{}{}{},{}", i, c(x), c(x / 26), c(x / 676), x % 100000).unwrap();
    }
    let (mut linhas, mut ids, mut soma, mut soma_a) = (0i64, 0i64, 0i64, 0i64);
    for l in csv.lines() {
        let mut campos = l.split(',');
        let ident: i64 = campos.next().unwrap().parse().unwrap();
        let nome = campos.next().unwrap();
        let valor: i64 = campos.next().unwrap().parse().unwrap();
        linhas += 1; ids += ident; soma += valor;
        if nome.as_bytes()[0] == b'a' { soma_a += valor; }
    }
    println!("{} {} {} {}", linhas, ids, soma, soma_a);
}
