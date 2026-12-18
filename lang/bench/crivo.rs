fn main() {
    let n = std::hint::black_box(50000000usize);
    let mut eh = vec![true; n + 1];
    eh[0] = false; eh[1] = false;
    let mut i = 2;
    while i * i <= n {
        if eh[i] { let mut j = i * i; while j <= n { eh[j] = false; j += i; } }
        i += 1;
    }
    let c = eh.iter().filter(|&&b| b).count();
    println!("{}", c);
}
