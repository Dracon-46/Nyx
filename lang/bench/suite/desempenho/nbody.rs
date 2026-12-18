#[derive(Clone, Copy)]
struct Corpo { x: f64, y: f64, z: f64, vx: f64, vy: f64, vz: f64, m: f64 }
const PI: f64 = 3.141592653589793;
const SM: f64 = 4.0 * PI * PI;
const DIAS: f64 = 365.24;
fn energia(c: &[Corpo]) -> f64 {
    let mut e = 0.0;
    for i in 0..c.len() {
        let a = c[i];
        e += 0.5 * a.m * (a.vx * a.vx + a.vy * a.vy + a.vz * a.vz);
        for b in &c[i + 1..] {
            let (dx, dy, dz) = (a.x - b.x, a.y - b.y, a.z - b.z);
            e -= a.m * b.m / (dx * dx + dy * dy + dz * dz).sqrt();
        }
    }
    e
}
fn avanca(c: &mut [Corpo], dt: f64) {
    let n = c.len();
    for i in 0..n {
        let (esq, dir) = c.split_at_mut(i + 1);
        let a = &mut esq[i];
        for b in dir.iter_mut() {
            let (dx, dy, dz) = (a.x - b.x, a.y - b.y, a.z - b.z);
            let d2 = dx * dx + dy * dy + dz * dz;
            let mag = dt / (d2 * d2.sqrt());
            a.vx -= dx * b.m * mag; a.vy -= dy * b.m * mag; a.vz -= dz * b.m * mag;
            b.vx += dx * a.m * mag; b.vy += dy * a.m * mag; b.vz += dz * a.m * mag;
        }
    }
    for a in c.iter_mut() { a.x += dt * a.vx; a.y += dt * a.vy; a.z += dt * a.vz; }
}
fn main() {
    let mut c = [
        Corpo { x: 0.0, y: 0.0, z: 0.0, vx: 0.0, vy: 0.0, vz: 0.0, m: SM },
        Corpo { x: 4.84143144246472090e+00, y: -1.16032004402742839e+00, z: -1.03622044471123109e-01, vx: 1.66007664274403694e-03 * DIAS, vy: 7.69901118419740425e-03 * DIAS, vz: -6.90460016972063023e-05 * DIAS, m: 9.54791938424326609e-04 * SM },
        Corpo { x: 8.34336671824457987e+00, y: 4.12479856412430479e+00, z: -4.03523417114321381e-01, vx: -2.76742510726862411e-03 * DIAS, vy: 4.99852801234917238e-03 * DIAS, vz: 2.30417297573763929e-05 * DIAS, m: 2.85885980666130812e-04 * SM },
        Corpo { x: 1.28943695621391310e+01, y: -1.51111514016986312e+01, z: -2.23307578892655734e-01, vx: 2.96460137564761618e-03 * DIAS, vy: 2.37847173959480950e-03 * DIAS, vz: -2.96589568540237556e-05 * DIAS, m: 4.36624404335156298e-05 * SM },
        Corpo { x: 1.53796971148509165e+01, y: -2.59193146099879641e+01, z: 1.79258772950371181e-01, vx: 2.68067772490389322e-03 * DIAS, vy: 1.62824170038242295e-03 * DIAS, vz: -9.51592254519715870e-05 * DIAS, m: 5.15138902046611451e-05 * SM },
    ];
    let (mut px, mut py, mut pz) = (0.0, 0.0, 0.0);
    for b in &c { px += b.vx * b.m; py += b.vy * b.m; pz += b.vz * b.m; }
    c[0].vx = -px / SM; c[0].vy = -py / SM; c[0].vz = -pz / SM;
    println!("{}", (energia(&c) * 1000000000.0) as i64);
    let passos = std::hint::black_box(5000000);
    for _ in 0..passos { avanca(&mut c, 0.01); }
    println!("{}", (energia(&c) * 1000000000.0) as i64);
}
