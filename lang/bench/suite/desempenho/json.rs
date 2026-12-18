use std::fmt::Write;
struct Leitor<'a> { s: &'a [u8], p: usize, c: [i64; 3] }
impl<'a> Leitor<'a> {
    fn espacos(&mut self) { while self.p < self.s.len() && (self.s[self.p] == b' ' || self.s[self.p] == b'\n') { self.p += 1; } }
    fn espera(&mut self, b: u8) { if self.s[self.p] != b { println!("json inválido na posição {}", self.p); std::process::exit(1); } self.p += 1; }
    fn texto(&mut self) { self.espera(b'"'); while self.s[self.p] != b'"' { if self.s[self.p] == b'\\' { self.p += 1; } self.p += 1; } self.p += 1; }
    fn valor(&mut self) -> i64 {
        self.espacos();
        let b = self.s[self.p];
        if b == b'{' {
            self.p += 1; let mut total = 0; self.espacos();
            if self.s[self.p] == b'}' { self.p += 1; return 0; }
            loop {
                self.espacos(); self.texto(); self.c[0] += 1; self.espacos(); self.espera(b':');
                total += self.valor(); self.espacos();
                if self.s[self.p] == b',' { self.p += 1; } else { self.espera(b'}'); return total; }
            }
        }
        if b == b'[' {
            self.p += 1; let mut total = 0; self.espacos();
            if self.s[self.p] == b']' { self.p += 1; return 0; }
            loop {
                total += self.valor(); self.espacos();
                if self.s[self.p] == b',' { self.p += 1; } else { self.espera(b']'); return total; }
            }
        }
        if b == b'"' { self.texto(); self.c[0] += 1; return 0; }
        if b == b't' { self.p += 4; self.c[1] += 1; return 0; }
        if b == b'f' { self.p += 5; self.c[2] += 1; return 0; }
        let mut neg = false;
        if b == b'-' { neg = true; self.p += 1; }
        let mut v = 0i64;
        while self.p < self.s.len() && self.s[self.p].is_ascii_digit() { v = v * 10 + (self.s[self.p] - b'0') as i64; self.p += 1; }
        if neg { -v } else { v }
    }
}
fn main() {
    let n = std::hint::black_box(300000i64);
    let mut x = 5i64;
    let mut j = String::from("[");
    let c = |v: i64| (97 + v % 26) as u8 as char;
    for i in 0..n {
        x = (x * 1103515245 + 12345) % 2147483648;
        if i > 0 { j.push_str(", "); }
        write!(j, "{{\"id\": {}, \"nome\": \"{}{}{}\", \"valores\": [{}, {}, {}], \"ativo\": {}}}", i, c(x), c(x / 26), c(x / 676),
               x % 1000, -(x % 777), x % 13, if x % 3 == 0 { "true" } else { "false" }).unwrap();
    }
    j.push(']');
    let mut l = Leitor { s: j.as_bytes(), p: 0, c: [0; 3] };
    let total = l.valor();
    println!("{} {} {} {} {}", j.len(), total, l.c[0], l.c[1], l.c[2]);
}
