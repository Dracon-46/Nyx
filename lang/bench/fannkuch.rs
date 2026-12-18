fn fk(n: usize) -> i64 {
    let mut perm1 = [0usize; 32]; let mut perm = [0usize; 32]; let mut count = [0usize; 32];
    for i in 0..n { perm1[i] = i; }
    let (mut maxflips, mut checksum, mut permcount, mut r) = (0i64, 0i64, 0i64, n);
    loop {
        while r != 1 { count[r - 1] = r; r -= 1; }
        perm[..n].copy_from_slice(&perm1[..n]);
        let mut flips = 0i64;
        let mut k = perm[0];
        while k != 0 {
            let (mut i, mut j) = (0usize, k);
            while i < j { perm.swap(i, j); i += 1; j -= 1; }
            flips += 1; k = perm[0];
        }
        if flips > maxflips { maxflips = flips; }
        if permcount % 2 == 0 { checksum += flips } else { checksum -= flips }
        loop {
            if r == n { println!("{}", checksum); return maxflips; }
            let p0 = perm1[0];
            for i in 0..r { perm1[i] = perm1[i + 1]; }
            perm1[r] = p0;
            count[r] -= 1;
            if count[r] > 0 { break; }
            r += 1;
        }
        permcount += 1;
    }
}
fn main() { println!("{}", fk(std::hint::black_box(10))); }
