#include <math.h>
#include <stdio.h>
typedef struct { double x, y, z, vx, vy, vz, m; } Corpo;
#define PI 3.141592653589793
#define SM (4.0 * PI * PI)
#define DIAS 365.24
static double energia(Corpo *c, int n) {
    double e = 0.0;
    for (int i = 0; i < n; i++) {
        Corpo *a = &c[i];
        e += 0.5 * a->m * (a->vx * a->vx + a->vy * a->vy + a->vz * a->vz);
        for (int j = i + 1; j < n; j++) {
            Corpo *b = &c[j];
            double dx = a->x - b->x, dy = a->y - b->y, dz = a->z - b->z;
            e -= a->m * b->m / sqrt(dx * dx + dy * dy + dz * dz);
        }
    }
    return e;
}
static void avanca(Corpo *c, int n, double dt) {
    for (int i = 0; i < n; i++) {
        Corpo *a = &c[i];
        for (int j = i + 1; j < n; j++) {
            Corpo *b = &c[j];
            double dx = a->x - b->x, dy = a->y - b->y, dz = a->z - b->z;
            double d2 = dx * dx + dy * dy + dz * dz;
            double mag = dt / (d2 * sqrt(d2));
            a->vx -= dx * b->m * mag; a->vy -= dy * b->m * mag; a->vz -= dz * b->m * mag;
            b->vx += dx * a->m * mag; b->vy += dy * a->m * mag; b->vz += dz * a->m * mag;
        }
    }
    for (int i = 0; i < n; i++) { c[i].x += dt * c[i].vx; c[i].y += dt * c[i].vy; c[i].z += dt * c[i].vz; }
}
int main(void) {
    Corpo c[5] = {
        {0, 0, 0, 0, 0, 0, SM},
        {4.84143144246472090e+00, -1.16032004402742839e+00, -1.03622044471123109e-01, 1.66007664274403694e-03 * DIAS, 7.69901118419740425e-03 * DIAS, -6.90460016972063023e-05 * DIAS, 9.54791938424326609e-04 * SM},
        {8.34336671824457987e+00, 4.12479856412430479e+00, -4.03523417114321381e-01, -2.76742510726862411e-03 * DIAS, 4.99852801234917238e-03 * DIAS, 2.30417297573763929e-05 * DIAS, 2.85885980666130812e-04 * SM},
        {1.28943695621391310e+01, -1.51111514016986312e+01, -2.23307578892655734e-01, 2.96460137564761618e-03 * DIAS, 2.37847173959480950e-03 * DIAS, -2.96589568540237556e-05 * DIAS, 4.36624404335156298e-05 * SM},
        {1.53796971148509165e+01, -2.59193146099879641e+01, 1.79258772950371181e-01, 2.68067772490389322e-03 * DIAS, 1.62824170038242295e-03 * DIAS, -9.51592254519715870e-05 * DIAS, 5.15138902046611451e-05 * SM},
    };
    double px = 0, py = 0, pz = 0;
    for (int i = 0; i < 5; i++) { px += c[i].vx * c[i].m; py += c[i].vy * c[i].m; pz += c[i].vz * c[i].m; }
    c[0].vx = -px / SM; c[0].vy = -py / SM; c[0].vz = -pz / SM;
    printf("%lld\n", (long long)(energia(c, 5) * 1000000000.0));
    for (int k = 0; k < 5000000; k++) avanca(c, 5, 0.01);
    printf("%lld\n", (long long)(energia(c, 5) * 1000000000.0));
    return 0;
}
