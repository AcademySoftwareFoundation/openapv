#include "oapv.h"
#include "oapv_app_util.h"

/* Two rows, each with four active samples and two padding words. */
static int check_psnr(int depth, int du, int dv)
{
    unsigned short input[2][2][6] = { 0 }, recon[2][2][6] = { 0 };
    oapv_imgb_t    org = { 0 }, rec = { 0 };
    double         psnr[4] = { 0 };
    const int      delta[] = { 3, du, dv };
    const int      peak = 255 << (depth - 8);
    const int      shift = 16 - depth;

    org.cs = OAPV_CS_SET(OAPV_CF_PLANAR2, depth, 0);
    org.np = 2;
    for(int p = 0; p < org.np; p++) {
        org.w[p] = 4;
        org.h[p] = 2;
        org.s[p] = sizeof(input[p][0]);
        org.a[p] = input[p];
        for(int y = 0; y < 2; y++) {
            for(int x = 0; x < 4; x++) {
                int c = p == 0 ? 0 : 1 + (x & 1);
                input[p][y][x] = 512 << shift;
                recon[p][y][x] = (512 + (y ? delta[c] : -delta[c])) << shift;
            }
            recon[p][y][4] = recon[p][y][5] = 1 << shift;
        }
    }
    rec = org;
    rec.a[0] = recon[0];
    rec.a[1] = recon[1];
    measure_psnr(&org, &rec, psnr, depth);
    for(int c = 0; c < 3; c++) {
        double expected = delta[c] ? 20 * log10((double)peak / delta[c]) : 100.;
        if(!(fabs(psnr[c] - expected) < 1e-9)) {
            fprintf(stderr, "%d-bit %c: expected %.6f dB, got %.6f dB\n", depth, "YUV"[c], expected, psnr[c]);
            return 1;
        }
    }
    return 0;
}

int main(void)
{
    int failed = 0;
    for(int depth = 10; depth <= 12; depth += 2) {
        failed |= check_psnr(depth, 0, 0);
        failed |= check_psnr(depth, 1, 0);
        failed |= check_psnr(depth, 0, 1);
        failed |= check_psnr(depth, 2, 4);
    }
    return failed;
}
