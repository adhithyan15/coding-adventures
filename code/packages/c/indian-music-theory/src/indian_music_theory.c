/*
 * indian_music_theory.c - IND01 Indian Classical Music Theory (pure ISO C17).
 * ===========================================================================
 *
 * Self-contained pure ISO C17 implementation with zero <math.h>, zero -lm,
 * zero regexes (CWE-1333), and zero recursion (CWE-674).
 */
#include "indian_music_theory.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Constants & Pure IEEE-754 Math Helpers (Zero <math.h> / -lm)       */
/* ================================================================== */

#define IMT_PI        3.14159265358979323846264338327950288
#define IMT_TWO_PI    6.28318530717958647692528676655900577
#define IMT_PIO2      1.57079632679489661923132169163975144
#define IMT_INV_PIO2  0.63661977236758134307553505349005745
#define IMT_LN2       0.69314718055994530941723212145817657

static int imt_isfinite_d(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static double imt_abs_d(double x) {
    return x < 0.0 ? -x : x;
}

static double imt_canon_zero_d(double x) {
    return x == 0.0 ? 0.0 : x;
}

static double imt_ftz_d(double x) {
    if (!imt_isfinite_d(x)) {
        return x;
    }
    if (x == 0.0 || imt_abs_d(x) < IMT_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

static double imt_clamp_d(double x, double lo, double hi) {
    if (x < lo) {
        return lo;
    }
    if (x > hi) {
        return hi;
    }
    return imt_canon_zero_d(x);
}

static double imt_make_nan(void) {
    uint64_t u = UINT64_C(0x7FF8000000000000);
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static double imt_floor_d(double x) {
    double t;
    if (!imt_isfinite_d(x)) {
        return x;
    }
    if (imt_abs_d(x) >= 4503599627370496.0) {
        return x;
    }
    t = (double)(int64_t)x;
    return imt_canon_zero_d((x < t) ? (t - 1.0) : t);
}

static double imt_round_d(double x) {
    double ax;
    double fl;
    double frac;
    double r;
    if (!imt_isfinite_d(x)) {
        return x;
    }
    ax = imt_abs_d(x);
    if (ax >= 4503599627370496.0) {
        return x;
    }
    fl = imt_floor_d(ax);
    frac = ax - fl;
    r = (frac >= 0.5) ? (fl + 1.0) : fl;
    return imt_canon_zero_d((x < 0.0) ? -r : r);
}

static double imt_pow2i(int k) {
    double result = 1.0;
    double base = (k < 0) ? 0.5 : 2.0;
    unsigned int n = (k < 0) ? ((unsigned int)(-(k + 1)) + 1u) : (unsigned int)k;
    while (n > 0u) {
        if ((n & 1u) != 0u) {
            result *= base;
        }
        n >>= 1u;
        if (n > 0u) {
            base *= base;
        }
    }
    return result;
}

static double imt_powi(double base, int32_t exp_val) {
    double result = 1.0;
    double b = base;
    uint32_t n;
    if (exp_val == 0) {
        return 1.0;
    }
    if (exp_val < 0) {
        n = (uint32_t)(-(exp_val + 1)) + 1u;
        b = 1.0 / base;
    } else {
        n = (uint32_t)exp_val;
    }
    while (n > 0u) {
        if ((n & 1u) != 0u) {
            result *= b;
        }
        n >>= 1u;
        if (n > 0u) {
            b *= b;
        }
    }
    return result;
}

static void imt_sincos(double x, double *sin_out, double *cos_out) {
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    double q_raw;
    int64_t q;
    double r;
    double z;
    double s;
    double c;
    int quad;

    if (!imt_isfinite_d(x) || imt_abs_d(x) > 9.0e15) {
        *sin_out = 0.0;
        *cos_out = 1.0;
        return;
    }
    if (imt_abs_d(x) > 1e6) {
        int64_t turns = (int64_t)(x / IMT_TWO_PI);
        x -= (double)turns * IMT_TWO_PI;
    }

    q_raw = x * IMT_INV_PIO2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    if (r > IMT_PIO2) {
        r -= IMT_PIO2;
        q += 1;
    } else if (r < -IMT_PIO2) {
        r += IMT_PIO2;
        q -= 1;
    }
    z = r * r;

    s = 1.0 / 355687428096000.0;
    s = -1.0 / 1307674368000.0 + z * s;
    s = 1.0 / 6227020800.0 + z * s;
    s = -1.0 / 39916800.0 + z * s;
    s = 1.0 / 362880.0 + z * s;
    s = -1.0 / 5040.0 + z * s;
    s = 1.0 / 120.0 + z * s;
    s = -1.0 / 6.0 + z * s;
    s = r + r * z * s;

    c = -1.0 / 6402373705728000.0;
    c = 1.0 / 20922789888000.0 + z * c;
    c = -1.0 / 87178291200.0 + z * c;
    c = 1.0 / 479001600.0 + z * c;
    c = -1.0 / 3628800.0 + z * c;
    c = 1.0 / 40320.0 + z * c;
    c = -1.0 / 720.0 + z * c;
    c = 1.0 / 24.0 + z * c;
    c = 1.0 - 0.5 * z + z * z * c;

    quad = (int)(q & 3);
    if (quad < 0) {
        quad += 4;
    }
    switch (quad) {
        case 0:  *sin_out = s;  *cos_out = c;  break;
        case 1:  *sin_out = c;  *cos_out = -s; break;
        case 2:  *sin_out = -s; *cos_out = -c; break;
        default: *sin_out = -c; *cos_out = s;  break;
    }
}

static double imt_sin(double x) {
    double s = 0.0;
    double c = 1.0;
    imt_sincos(x, &s, &c);
    return s;
}

static double imt_cos(double x) {
    double s = 0.0;
    double c = 1.0;
    imt_sincos(x, &s, &c);
    return c;
}

static double imt_exp(double x) {
    static const double INV_LN2 = 1.44269504088896340736;
    static const double C1 = 0.693359375;
    static const double C2 = -2.1219444005469058277e-4;
    double kf;
    int k;
    double r;
    double term = 1.0;
    double sum = 1.0;
    int i;

    if (!imt_isfinite_d(x)) {
        return x;
    }
    if (x == 0.0) {
        return 1.0;
    }
    if (x < -745.13321910194) {
        return 0.0;
    }
    if (x > 709.782712893384) {
        return DBL_MAX;
    }
    kf = x * INV_LN2;
    k = (int)(kf >= 0.0 ? (kf + 0.5) : (kf - 0.5));
    r = (x - (double)k * C1) - (double)k * C2;
    for (i = 1; i <= 20; ++i) {
        term *= r / (double)i;
        sum += term;
    }
    if (k >= 1024) {
        double v = (sum * imt_pow2i(1023)) * 2.0;
        return imt_isfinite_d(v) ? v : DBL_MAX;
    }
    return sum * imt_pow2i(k);
}

static double imt_exp2(double x) {
    double rk;
    int k;
    double f;
    if (!imt_isfinite_d(x)) {
        return x;
    }
    if (x < -1020.0) {
        return 0.0;
    }
    if (x > 1020.0) {
        return DBL_MAX;
    }
    rk = imt_round_d(x);
    k = (int)rk;
    f = x - rk;
    return imt_exp(f * IMT_LN2) * imt_pow2i(k);
}

static double imt_log2(double x) {
    static const double SQRT_HALF = 0.70710678118654752440;
    static const double SQRT_TWO  = 1.41421356237309504880;
    double m;
    int k = 0;
    double u;
    double u2;
    double term;
    double sum = 0.0;
    int i;

    if (!imt_isfinite_d(x) || x <= 0.0) {
        return imt_make_nan();
    }
    m = x;
    while (m < SQRT_HALF) {
        m *= 2.0;
        --k;
    }
    while (m >= SQRT_TWO) {
        m *= 0.5;
        ++k;
    }
    u = (m - 1.0) / (m + 1.0);
    u2 = u * u;
    term = u;
    for (i = 0; i < 18; ++i) {
        sum += term / (double)(2 * i + 1);
        term *= u2;
    }
    return imt_canon_zero_d((double)k + (2.0 * sum) / IMT_LN2);
}

/* ================================================================== */
/* Checked Integer, Overlap, & Volatile Zero Helpers                  */
/* ================================================================== */

static void imt_secure_zero(void *ptr, size_t byte_len) {
    volatile unsigned char *vp = (volatile unsigned char *)ptr;
    size_t i;
    if (vp == NULL) {
        return;
    }
    for (i = 0u; i < byte_len; ++i) {
        vp[i] = 0u;
    }
}

static int imt_checked_add_sz(size_t a, size_t b, size_t *out) {
    if (SIZE_MAX - a < b) {
        return 0;
    }
    *out = a + b;
    return 1;
}

static int imt_checked_mul_sz(size_t a, size_t b, size_t *out) {
    if (a != 0u && b > SIZE_MAX / a) {
        return 0;
    }
    *out = a * b;
    return 1;
}

static int imt_checked_add_u64(uint64_t a, uint64_t b, uint64_t *out) {
    if (UINT64_MAX - a < b) {
        return 0;
    }
    *out = a + b;
    return 1;
}

static int imt_checked_mul_u64(uint64_t a, uint64_t b, uint64_t *out) {
    if (a != 0u && b > UINT64_MAX / a) {
        return 0;
    }
    *out = a * b;
    return 1;
}

static int imt_ranges_overlap(const void *a, size_t a_bytes,
                              const void *b, size_t b_bytes) {
    uintptr_t a_start;
    uintptr_t a_end;
    uintptr_t b_start;
    uintptr_t b_end;
    if (a == NULL || b == NULL || a_bytes == 0u || b_bytes == 0u) {
        return 0;
    }
    a_start = (uintptr_t)a;
    b_start = (uintptr_t)b;
    if (a_start > UINTPTR_MAX - a_bytes || b_start > UINTPTR_MAX - b_bytes) {
        return 1;
    }
    a_end = a_start + a_bytes;
    b_end = b_start + b_bytes;
    return (a_start < b_end) && (b_start < a_end);
}

static void *imt_alloc_array(size_t count, size_t elem_size) {
    size_t total = 0u;
    void *p;
    if (count == 0u || elem_size == 0u) {
        return NULL;
    }
    if (!imt_checked_mul_sz(count, elem_size, &total)) {
        return NULL;
    }
    p = calloc(count, elem_size);
    return p;
}

/* ================================================================== */
/* Error & Hygiene Public Helpers                                     */
/* ================================================================== */

const char *imt_error_str(imt_error_t err) {
    switch (err) {
        case IMT_OK:                    return "ok";
        case IMT_ERR_INVALID_INPUT:     return "invalid input";
        case IMT_ERR_OVERFLOW:          return "arithmetic overflow";
        case IMT_ERR_MALFORMED_SCALE:   return "malformed scale";
        case IMT_ERR_CAPACITY_EXCEEDED: return "capacity exceeded";
        case IMT_ERR_NULL_POINTER:      return "null pointer";
        case IMT_ERR_ALLOC:             return "allocation failed";
        default:                        return "unknown error";
    }
}

static int imt_is_utf8_char_boundary(const char *s, size_t len, size_t pos) {
    unsigned char b;
    if (pos == 0u || pos >= len) {
        return pos == 0u || pos == len;
    }
    b = (unsigned char)s[pos];
    return (b & 0xC0u) != 0x80u;
}

imt_error_t imt_bound_error_message(const char *msg, size_t msg_len,
                                    char *out_buf, size_t out_cap,
                                    size_t *out_len) {
    size_t copy_len;
    if (msg == NULL || out_buf == NULL || out_len == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (out_cap == 0u) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    if (imt_ranges_overlap(msg, msg_len, out_buf, out_cap) ||
        imt_ranges_overlap(out_buf, out_cap, out_len, sizeof(size_t))) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (msg_len <= IMT_MAX_ERROR_MESSAGE_BYTES) {
        copy_len = msg_len;
        if (copy_len + 1u > out_cap) {
            return IMT_ERR_CAPACITY_EXCEEDED;
        }
        if (copy_len > 0u) {
            memcpy(out_buf, msg, copy_len);
        }
        out_buf[copy_len] = '\0';
        *out_len = copy_len;
        return IMT_OK;
    }
    {
        size_t max_prefix = IMT_MAX_ERROR_MESSAGE_BYTES - 3u;
        size_t end = max_prefix;
        while (end > 0u && !imt_is_utf8_char_boundary(msg, msg_len, end)) {
            end -= 1u;
        }
        copy_len = end + 3u;
        if (copy_len + 1u > out_cap) {
            return IMT_ERR_CAPACITY_EXCEEDED;
        }
        if (end > 0u) {
            memcpy(out_buf, msg, end);
        }
        memcpy(out_buf + end, "...", 3u);
        out_buf[copy_len] = '\0';
        *out_len = copy_len;
    }
    return IMT_OK;
}

imt_error_t imt_flush_denormal(double x, double *out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (!imt_isfinite_d(x)) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = imt_ftz_d(x);
    return IMT_OK;
}

imt_error_t imt_narrow_f32(double x, float *out) {
    double mag;
    double ftz;
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (!imt_isfinite_d(x)) {
        return IMT_ERR_INVALID_INPUT;
    }
    mag = imt_abs_d(x);
    if (mag > (double)FLT_MAX) {
        return IMT_ERR_OVERFLOW;
    }
    ftz = (mag < (double)FLT_MIN) ? 0.0 : x;
    *out = (ftz == 0.0) ? 0.0f : (float)ftz;
    return IMT_OK;
}

/* ================================================================== */
/* Portable 128-bit Unsigned Arithmetic & Iterative GCD               */
/* ================================================================== */

static imt_u128_t u128_make(uint64_t hi, uint64_t lo) {
    imt_u128_t r;
    r.hi = hi;
    r.lo = lo;
    return r;
}

static int u128_is_zero(imt_u128_t a) {
    return a.hi == 0u && a.lo == 0u;
}

static int u128_cmp(imt_u128_t a, imt_u128_t b) {
    if (a.hi < b.hi) {
        return -1;
    }
    if (a.hi > b.hi) {
        return 1;
    }
    if (a.lo < b.lo) {
        return -1;
    }
    if (a.lo > b.lo) {
        return 1;
    }
    return 0;
}

static imt_u128_t u128_sub(imt_u128_t a, imt_u128_t b) {
    uint64_t lo = a.lo - b.lo;
    uint64_t borrow = (a.lo < b.lo) ? UINT64_C(1) : UINT64_C(0);
    uint64_t hi = a.hi - b.hi - borrow;
    return u128_make(hi, lo);
}

static int u128_shl1_checked(imt_u128_t a, imt_u128_t *out) {
    if ((a.hi >> 63u) != 0u) {
        return 0;
    }
    out->hi = (a.hi << 1u) | (a.lo >> 63u);
    out->lo = a.lo << 1u;
    return 1;
}

static imt_u128_t u128_mul_u64(uint64_t a, uint64_t b) {
    uint64_t a0 = a & UINT64_C(0xFFFFFFFF);
    uint64_t a1 = a >> 32u;
    uint64_t b0 = b & UINT64_C(0xFFFFFFFF);
    uint64_t b1 = b >> 32u;

    uint64_t p00 = a0 * b0;
    uint64_t p01 = a0 * b1;
    uint64_t p10 = a1 * b0;
    uint64_t p11 = a1 * b1;

    uint64_t mid1 = (p00 >> 32u) + (p01 & UINT64_C(0xFFFFFFFF)) + (p10 & UINT64_C(0xFFFFFFFF));
    uint64_t lo = (p00 & UINT64_C(0xFFFFFFFF)) | (mid1 << 32u);
    uint64_t hi = p11 + (p01 >> 32u) + (p10 >> 32u) + (mid1 >> 32u);
    return u128_make(hi, lo);
}

static int u128_div_rem(imt_u128_t num, imt_u128_t den,
                        imt_u128_t *q_out, imt_u128_t *r_out) {
    imt_u128_t q = u128_make(0u, 0u);
    imt_u128_t r = u128_make(0u, 0u);
    int bit;
    if (u128_is_zero(den)) {
        return 0;
    }
    if (num.hi == 0u && den.hi == 0u) {
        *q_out = u128_make(0u, num.lo / den.lo);
        *r_out = u128_make(0u, num.lo % den.lo);
        return 1;
    }
    if (u128_cmp(num, den) < 0) {
        *q_out = u128_make(0u, 0u);
        *r_out = num;
        return 1;
    }
    for (bit = 127; bit >= 0; --bit) {
        uint64_t src_bit;
        if (bit >= 64) {
            src_bit = (num.hi >> (unsigned int)(bit - 64)) & 1u;
        } else {
            src_bit = (num.lo >> (unsigned int)bit) & 1u;
        }
        r.hi = (r.hi << 1u) | (r.lo >> 63u);
        r.lo = (r.lo << 1u) | src_bit;
        if (u128_cmp(r, den) >= 0) {
            r = u128_sub(r, den);
            if (bit >= 64) {
                q.hi |= (UINT64_C(1) << (unsigned int)(bit - 64));
            } else {
                q.lo |= (UINT64_C(1) << (unsigned int)bit);
            }
        }
    }
    *q_out = q;
    *r_out = r;
    return 1;
}

uint64_t imt_gcd_u64(uint64_t a, uint64_t b) {
    while (b != 0u) {
        uint64_t r = a % b;
        a = b;
        b = r;
    }
    return a;
}

imt_u128_t imt_gcd_u128(imt_u128_t a, imt_u128_t b) {
    while (!u128_is_zero(b)) {
        imt_u128_t q;
        imt_u128_t r;
        if (a.hi == 0u && b.hi == 0u) {
            return u128_make(0u, imt_gcd_u64(a.lo, b.lo));
        }
        (void)u128_div_rem(a, b, &q, &r);
        a = b;
        b = r;
    }
    return a;
}

/* ================================================================== */
/* 1. 22-Shruti Exact-Rational Tuning Engine                          */
/* ================================================================== */

static const imt_shruti_info_t g_shruti_table[IMT_SHRUTI_COUNT] = {
    { 0u,  "Shadja (Sa)",             "S",  { UINT64_C(1),   UINT64_C(1)   } },
    { 1u,  "Ekashruti Rishabh",       "r1", { UINT64_C(256), UINT64_C(243) } },
    { 2u,  "Dvishruti Rishabh",       "r2", { UINT64_C(16),  UINT64_C(15)  } },
    { 3u,  "Trishruti Rishabh",       "R1", { UINT64_C(10),  UINT64_C(9)   } },
    { 4u,  "Chatushruti Rishabh",     "R2", { UINT64_C(9),   UINT64_C(8)   } },
    { 5u,  "Ekashruti Gandhar",       "g1", { UINT64_C(32),  UINT64_C(27)  } },
    { 6u,  "Sadharana Gandhar",       "g2", { UINT64_C(6),   UINT64_C(5)   } },
    { 7u,  "Antara Gandhar",          "G1", { UINT64_C(5),   UINT64_C(4)   } },
    { 8u,  "Chyuta Madhyama Gandhar", "G2", { UINT64_C(81),  UINT64_C(64)  } },
    { 9u,  "Shuddha Madhyama",        "M1", { UINT64_C(4),   UINT64_C(3)   } },
    { 10u, "Ekashruti Madhyama",      "M2", { UINT64_C(27),  UINT64_C(20)  } },
    { 11u, "Prati Madhyama",          "m1", { UINT64_C(45),  UINT64_C(32)  } },
    { 12u, "Tivra Madhyama",          "m2", { UINT64_C(729), UINT64_C(512) } },
    { 13u, "Panchama (Pa)",           "P",  { UINT64_C(3),   UINT64_C(2)   } },
    { 14u, "Ekashruti Dhaivat",       "d1", { UINT64_C(128), UINT64_C(81)  } },
    { 15u, "Dvishruti Dhaivat",       "d2", { UINT64_C(8),   UINT64_C(5)   } },
    { 16u, "Trishruti Dhaivat",       "D1", { UINT64_C(5),   UINT64_C(3)   } },
    { 17u, "Chatushruti Dhaivat",     "D2", { UINT64_C(27),  UINT64_C(16)  } },
    { 18u, "Kaishiki Nishad",         "n1", { UINT64_C(16),  UINT64_C(9)   } },
    { 19u, "Komal Nishad",            "n2", { UINT64_C(9),   UINT64_C(5)   } },
    { 20u, "Kakali Nishad",           "N1", { UINT64_C(15),  UINT64_C(8)   } },
    { 21u, "Chyuta Shadja Nishad",    "N2", { UINT64_C(243), UINT64_C(128) } }
};

imt_error_t imt_validate_sa_hz(double sa_hz, double *out_sa_hz) {
    if (!imt_isfinite_d(sa_hz) || sa_hz < IMT_MIN_SA_HZ || sa_hz > IMT_MAX_SA_HZ) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (out_sa_hz != NULL) {
        *out_sa_hz = imt_canon_zero_d(sa_hz);
    }
    return IMT_OK;
}

static imt_error_t ensure_ratio_positive(imt_rational_ratio_t r) {
    if (r.num == 0u || r.den == 0u) {
        return IMT_ERR_INVALID_INPUT;
    }
    return IMT_OK;
}

imt_error_t imt_rational_new(uint64_t num, uint64_t den, imt_rational_ratio_t *out) {
    uint64_t g;
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (num == 0u || den == 0u) {
        return IMT_ERR_INVALID_INPUT;
    }
    g = imt_gcd_u64(num, den);
    out->num = num / g;
    out->den = den / g;
    return IMT_OK;
}

imt_error_t imt_rational_checked_mul(imt_rational_ratio_t a, imt_rational_ratio_t b,
                                     imt_rational_ratio_t *out) {
    uint64_t g1;
    uint64_t g2;
    uint64_t a_red;
    uint64_t b_red;
    uint64_t c_red;
    uint64_t d_red;
    imt_u128_t num_wide;
    imt_u128_t den_wide;
    imt_u128_t g;
    imt_u128_t num_q;
    imt_u128_t den_q;
    imt_u128_t rem_tmp;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (ensure_ratio_positive(a) != IMT_OK || ensure_ratio_positive(b) != IMT_OK) {
        return IMT_ERR_INVALID_INPUT;
    }
    g1 = imt_gcd_u64(a.num, b.den);
    g2 = imt_gcd_u64(b.num, a.den);
    a_red = a.num / g1;
    b_red = b.num / g2;
    c_red = a.den / g2;
    d_red = b.den / g1;

    num_wide = u128_mul_u64(a_red, b_red);
    den_wide = u128_mul_u64(c_red, d_red);
    g = imt_gcd_u128(num_wide, den_wide);
    (void)u128_div_rem(num_wide, g, &num_q, &rem_tmp);
    (void)u128_div_rem(den_wide, g, &den_q, &rem_tmp);

    if (num_q.hi != 0u || den_q.hi != 0u) {
        return IMT_ERR_OVERFLOW;
    }
    out->num = num_q.lo;
    out->den = den_q.lo;
    return IMT_OK;
}

imt_error_t imt_rational_recip(imt_rational_ratio_t a, imt_rational_ratio_t *out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (ensure_ratio_positive(a) != IMT_OK) {
        return IMT_ERR_INVALID_INPUT;
    }
    out->num = a.den;
    out->den = a.num;
    return IMT_OK;
}

imt_error_t imt_rational_checked_div(imt_rational_ratio_t a, imt_rational_ratio_t b,
                                     imt_rational_ratio_t *out) {
    imt_rational_ratio_t inv;
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (ensure_ratio_positive(a) != IMT_OK || ensure_ratio_positive(b) != IMT_OK) {
        return IMT_ERR_INVALID_INPUT;
    }
    inv.num = b.den;
    inv.den = b.num;
    return imt_rational_checked_mul(a, inv, out);
}

imt_error_t imt_rational_normalize_to_octave(imt_rational_ratio_t a,
                                             imt_rational_ratio_t *out) {
    imt_u128_t num;
    imt_u128_t den;
    imt_u128_t g;
    imt_u128_t q_num;
    imt_u128_t q_den;
    imt_u128_t rem_tmp;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (ensure_ratio_positive(a) != IMT_OK) {
        return IMT_ERR_INVALID_INPUT;
    }
    num = u128_make(0u, a.num);
    den = u128_make(0u, a.den);

    while (u128_cmp(num, den) < 0) {
        if (!u128_shl1_checked(num, &num)) {
            return IMT_ERR_OVERFLOW;
        }
    }
    for (;;) {
        imt_u128_t two_den;
        if (!u128_shl1_checked(den, &two_den)) {
            /* If 2 * den overflows u128, den is >= 2^127, so num < 2 * den. */
            break;
        }
        if (u128_cmp(num, two_den) < 0) {
            break;
        }
        den = two_den;
    }

    g = imt_gcd_u128(num, den);
    (void)u128_div_rem(num, g, &q_num, &rem_tmp);
    (void)u128_div_rem(den, g, &q_den, &rem_tmp);
    if (q_num.hi != 0u || q_den.hi != 0u) {
        return IMT_ERR_OVERFLOW;
    }
    out->num = q_num.lo;
    out->den = q_den.lo;
    return IMT_OK;
}

int imt_rational_cmp(imt_rational_ratio_t a, imt_rational_ratio_t b) {
    imt_u128_t lhs = u128_mul_u64(a.num, b.den);
    imt_u128_t rhs = u128_mul_u64(b.num, a.den);
    int c = u128_cmp(lhs, rhs);
    if (c != 0) {
        return c;
    }
    if (a.num < b.num) {
        return -1;
    }
    if (a.num > b.num) {
        return 1;
    }
    if (a.den < b.den) {
        return -1;
    }
    if (a.den > b.den) {
        return 1;
    }
    return 0;
}

int imt_rational_equals(imt_rational_ratio_t a, imt_rational_ratio_t b) {
    return a.num == b.num && a.den == b.den;
}

double imt_rational_to_f64(imt_rational_ratio_t a) {
    if (a.num == 0u || a.den == 0u) {
        return imt_make_nan();
    }
    return imt_ftz_d((double)a.num / (double)a.den);
}

double imt_rational_to_cents(imt_rational_ratio_t a) {
    if (a.num == 0u || a.den == 0u) {
        return imt_make_nan();
    }
    return imt_ftz_d(1200.0 * imt_log2((double)a.num / (double)a.den));
}

imt_error_t imt_rational_to_frequency_hz(imt_rational_ratio_t a, double sa_hz,
                                         int32_t octave_shift, double *out_hz) {
    double sa = 0.0;
    double hz;
    imt_error_t err;

    if (out_hz == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (ensure_ratio_positive(a) != IMT_OK) {
        return IMT_ERR_INVALID_INPUT;
    }
    err = imt_validate_sa_hz(sa_hz, &sa);
    if (err != IMT_OK) {
        return err;
    }
    if (octave_shift < IMT_MIN_OCTAVE_SHIFT || octave_shift > IMT_MAX_OCTAVE_SHIFT) {
        return IMT_ERR_INVALID_INPUT;
    }
    hz = sa * ((double)a.num / (double)a.den) * imt_pow2i((int)octave_shift);
    if (!imt_isfinite_d(hz) || hz < IMT_SUBNORMAL_THRESHOLD) {
        return IMT_ERR_OVERFLOW;
    }
    *out_hz = imt_canon_zero_d(hz);
    return IMT_OK;
}

imt_error_t imt_shruti_ratio(uint8_t index, imt_rational_ratio_t *out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if ((size_t)index >= IMT_SHRUTI_COUNT) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = g_shruti_table[index].ratio;
    return IMT_OK;
}

imt_error_t imt_shruti_info(uint8_t index, imt_shruti_info_t *out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if ((size_t)index >= IMT_SHRUTI_COUNT) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = g_shruti_table[index];
    return IMT_OK;
}

imt_error_t imt_shruti_frequency_hz(uint8_t index, double sa_hz,
                                    int32_t octave_shift, double *out_hz) {
    imt_rational_ratio_t ratio;
    imt_error_t err;
    if (out_hz == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    err = imt_shruti_ratio(index, &ratio);
    if (err != IMT_OK) {
        return err;
    }
    return imt_rational_to_frequency_hz(ratio, sa_hz, octave_shift, out_hz);
}

/* ================================================================== */
/* 2. Bounded Scala (.scl) Scale Parser & Exporter                    */
/* ================================================================== */

struct imt_scala_scale {
    char *description;
    size_t description_len;
    imt_scl_pitch_t *degrees;
    size_t degree_count;
};

double imt_scl_pitch_to_cents(imt_scl_pitch_t pitch) {
    if (pitch.kind == IMT_SCL_PITCH_RATIO) {
        return imt_rational_to_cents(pitch.ratio);
    }
    if (pitch.kind == IMT_SCL_PITCH_CENTS) {
        return imt_ftz_d(pitch.cents);
    }
    return imt_make_nan();
}

double imt_scl_pitch_to_multiplier(imt_scl_pitch_t pitch) {
    if (pitch.kind == IMT_SCL_PITCH_RATIO) {
        return imt_rational_to_f64(pitch.ratio);
    }
    if (pitch.kind == IMT_SCL_PITCH_CENTS) {
        if (!imt_isfinite_d(pitch.cents)) {
            return imt_make_nan();
        }
        return imt_ftz_d(imt_exp2(pitch.cents / 1200.0));
    }
    return imt_make_nan();
}

static int is_ascii_ws(char c) {
    return c == ' ' || c == '\t' || c == '\r' || c == '\n' || c == '\v' || c == '\f';
}

static void trim_span(const char *s, size_t len, size_t *start_out, size_t *end_out) {
    size_t a = 0u;
    size_t b = len;
    while (a < b && is_ascii_ws(s[a])) {
        ++a;
    }
    while (b > a && is_ascii_ws(s[b - 1u])) {
        --b;
    }
    *start_out = a;
    *end_out = b;
}

static imt_error_t parse_strict_u64(const char *s, size_t len, uint64_t *out) {
    uint64_t acc = 0u;
    size_t i;
    if (len == 0u) {
        return IMT_ERR_MALFORMED_SCALE;
    }
    for (i = 0u; i < len; ++i) {
        unsigned char c = (unsigned char)s[i];
        uint64_t digit;
        if (c < (unsigned char)'0' || c > (unsigned char)'9') {
            return IMT_ERR_MALFORMED_SCALE;
        }
        digit = (uint64_t)(c - (unsigned char)'0');
        if (acc > (UINT64_MAX - digit) / UINT64_C(10)) {
            return IMT_ERR_MALFORMED_SCALE;
        }
        acc = acc * UINT64_C(10) + digit;
    }
    *out = acc;
    return IMT_OK;
}

static imt_error_t parse_strict_cents(const char *s, size_t len, double *out) {
    size_t i = 0u;
    int seen_dot = 0;
    size_t digits_before = 0u;
    size_t digits_after = 0u;
    uint64_t mant = 0u;
    size_t sig_digits = 0u;
    int seen_nonzero = 0;
    int64_t exp10 = 0;
    double val;

    if (len == 0u || s[0] == '+' || s[0] == '-') {
        return IMT_ERR_MALFORMED_SCALE;
    }
    while (i < len) {
        char c = s[i];
        if (c >= '0' && c <= '9') {
            uint64_t d = (uint64_t)(unsigned char)(c - '0');
            if (!seen_dot) {
                ++digits_before;
            } else {
                ++digits_after;
            }
            if (d != 0u || seen_nonzero) {
                seen_nonzero = 1;
                if (sig_digits < 18u) {
                    mant = mant * UINT64_C(10) + d;
                    ++sig_digits;
                    if (seen_dot) {
                        exp10 -= 1;
                    }
                } else {
                    if (!seen_dot) {
                        if (exp10 > 1000) {
                            return IMT_ERR_MALFORMED_SCALE;
                        }
                        exp10 += 1;
                    }
                }
            } else {
                if (seen_dot) {
                    if (exp10 < -1000) {
                        return IMT_ERR_MALFORMED_SCALE;
                    }
                    exp10 -= 1;
                }
            }
            ++i;
        } else if (c == '.') {
            if (seen_dot) {
                return IMT_ERR_MALFORMED_SCALE;
            }
            seen_dot = 1;
            ++i;
        } else if (c == 'e' || c == 'E') {
            int exp_neg = 0;
            int64_t exp_val = 0;
            size_t exp_digits = 0u;
            ++i;
            if (i < len && (s[i] == '+' || s[i] == '-')) {
                exp_neg = (s[i] == '-');
                ++i;
            }
            while (i < len) {
                char ec = s[i];
                if (ec < '0' || ec > '9') {
                    return IMT_ERR_MALFORMED_SCALE;
                }
                if (exp_val < 10000) {
                    exp_val = exp_val * 10 + (int64_t)(ec - '0');
                }
                ++exp_digits;
                ++i;
            }
            if (exp_digits == 0u) {
                return IMT_ERR_MALFORMED_SCALE;
            }
            if (exp_neg) {
                exp10 -= exp_val;
            } else {
                exp10 += exp_val;
            }
            break;
        } else {
            return IMT_ERR_MALFORMED_SCALE;
        }
    }

    if (!seen_dot || (digits_before + digits_after) == 0u) {
        return IMT_ERR_MALFORMED_SCALE;
    }
    if (mant == 0u) {
        return IMT_ERR_MALFORMED_SCALE;
    }
    if (exp10 > 20 || exp10 < -50) {
        return IMT_ERR_MALFORMED_SCALE;
    }

    val = (double)mant;
    while (exp10 > 0) {
        val *= 10.0;
        --exp10;
        if (!imt_isfinite_d(val) || val > IMT_MAX_SCL_CENTS * 10.0) {
            return IMT_ERR_MALFORMED_SCALE;
        }
    }
    while (exp10 < 0) {
        val /= 10.0;
        ++exp10;
    }
    if (!imt_isfinite_d(val) || val < IMT_SUBNORMAL_THRESHOLD || val > IMT_MAX_SCL_CENTS) {
        return IMT_ERR_MALFORMED_SCALE;
    }
    *out = val;
    return IMT_OK;
}

static imt_error_t parse_scl_pitch_line(const char *line, size_t len,
                                        imt_scl_pitch_t *out_pitch) {
    size_t i;
    size_t before_len = len;
    size_t t_start = 0u;
    size_t t_end = 0u;
    size_t tok_end;
    const char *tok;
    size_t tok_len;
    int has_dot = 0;
    size_t slash_count = 0u;
    size_t slash_pos = 0u;

    for (i = 0u; i < len; ++i) {
        if (line[i] == '!') {
            before_len = i;
            break;
        }
    }
    trim_span(line, before_len, &t_start, &t_end);
    if (t_start >= t_end) {
        return IMT_ERR_MALFORMED_SCALE;
    }
    tok_end = t_start;
    while (tok_end < t_end && !is_ascii_ws(line[tok_end])) {
        ++tok_end;
    }
    tok = line + t_start;
    tok_len = tok_end - t_start;

    for (i = 0u; i < tok_len; ++i) {
        if (tok[i] == '.') {
            has_dot = 1;
        } else if (tok[i] == '/') {
            if (slash_count == 0u) {
                slash_pos = i;
            }
            ++slash_count;
        }
    }

    if (has_dot) {
        double cents = 0.0;
        imt_error_t err;
        if (slash_count > 0u) {
            return IMT_ERR_MALFORMED_SCALE;
        }
        err = parse_strict_cents(tok, tok_len, &cents);
        if (err != IMT_OK) {
            return err;
        }
        out_pitch->kind = IMT_SCL_PITCH_CENTS;
        out_pitch->ratio.num = 1u;
        out_pitch->ratio.den = 1u;
        out_pitch->cents = cents;
        return IMT_OK;
    }

    if (slash_count > 1u) {
        return IMT_ERR_MALFORMED_SCALE;
    }
    if (slash_count == 1u) {
        uint64_t num = 0u;
        uint64_t den = 0u;
        imt_rational_ratio_t ratio;
        imt_error_t err = parse_strict_u64(tok, slash_pos, &num);
        if (err != IMT_OK) {
            return err;
        }
        err = parse_strict_u64(tok + slash_pos + 1u, tok_len - slash_pos - 1u, &den);
        if (err != IMT_OK) {
            return err;
        }
        err = imt_rational_new(num, den, &ratio);
        if (err != IMT_OK) {
            return IMT_ERR_MALFORMED_SCALE;
        }
        if (ratio.num <= ratio.den) {
            return IMT_ERR_MALFORMED_SCALE;
        }
        out_pitch->kind = IMT_SCL_PITCH_RATIO;
        out_pitch->ratio = ratio;
        out_pitch->cents = 0.0;
        return IMT_OK;
    }

    {
        uint64_t num = 0u;
        imt_rational_ratio_t ratio;
        imt_error_t err = parse_strict_u64(tok, tok_len, &num);
        if (err != IMT_OK) {
            return err;
        }
        err = imt_rational_new(num, UINT64_C(1), &ratio);
        if (err != IMT_OK) {
            return IMT_ERR_MALFORMED_SCALE;
        }
        if (ratio.num <= ratio.den) {
            return IMT_ERR_MALFORMED_SCALE;
        }
        out_pitch->kind = IMT_SCL_PITCH_RATIO;
        out_pitch->ratio = ratio;
        out_pitch->cents = 0.0;
        return IMT_OK;
    }
}

imt_error_t imt_parse_scl(const char *input, size_t len, imt_scala_scale_t **out) {
    size_t pos = 0u;
    int has_desc = 0;
    char *desc_buf = NULL;
    size_t desc_len = 0u;
    int has_count = 0;
    size_t expected_degrees = 0u;
    imt_scl_pitch_t *degrees = NULL;
    size_t parsed_degrees = 0u;
    imt_scala_scale_t *scale = NULL;
    imt_error_t err = IMT_OK;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (input == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (len > IMT_MAX_SCL_BYTES) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    if (len == 0u) {
        return IMT_ERR_MALFORMED_SCALE;
    }
    if (memchr(input, '\0', len) != NULL) {
        return IMT_ERR_MALFORMED_SCALE;
    }

    while (pos < len) {
        size_t line_start = pos;
        size_t line_end;
        size_t trim_start;
        size_t trim_end;

        while (pos < len && input[pos] != '\n') {
            ++pos;
        }
        line_end = pos;
        if (pos < len && input[pos] == '\n') {
            ++pos;
        }
        if (line_end > line_start && input[line_end - 1u] == '\r') {
            --line_end;
        }

        trim_span(input + line_start, line_end - line_start, &trim_start, &trim_end);
        if (trim_start < trim_end && input[line_start + trim_start] == '!') {
            continue;
        }

        if (!has_desc) {
            size_t raw_desc_len = trim_end - trim_start;
            size_t capped_len = raw_desc_len;
            if (capped_len > IMT_MAX_SCL_DESCRIPTION_BYTES) {
                capped_len = IMT_MAX_SCL_DESCRIPTION_BYTES;
                while (capped_len > 0u &&
                       !imt_is_utf8_char_boundary(input + line_start + trim_start,
                                                  raw_desc_len, capped_len)) {
                    --capped_len;
                }
            }
            desc_buf = (char *)imt_alloc_array(capped_len + 1u, 1u);
            if (desc_buf == NULL) {
                err = IMT_ERR_ALLOC;
                goto fail;
            }
            if (capped_len > 0u) {
                memcpy(desc_buf, input + line_start + trim_start, capped_len);
            }
            desc_buf[capped_len] = '\0';
            desc_len = capped_len;
            has_desc = 1;
            continue;
        }

        if (!has_count) {
            uint64_t cnt_u64 = 0u;
            err = parse_strict_u64(input + line_start + trim_start,
                                   trim_end - trim_start, &cnt_u64);
            if (err != IMT_OK) {
                goto fail;
            }
            if (cnt_u64 > (uint64_t)IMT_MAX_SCL_DEGREES) {
                err = IMT_ERR_CAPACITY_EXCEEDED;
                goto fail;
            }
            expected_degrees = (size_t)cnt_u64;
            if (expected_degrees > 0u) {
                degrees = (imt_scl_pitch_t *)imt_alloc_array(expected_degrees,
                                                             sizeof(imt_scl_pitch_t));
                if (degrees == NULL) {
                    err = IMT_ERR_ALLOC;
                    goto fail;
                }
            }
            has_count = 1;
            continue;
        }

        if (parsed_degrees >= expected_degrees) {
            if (trim_start == trim_end) {
                continue;
            }
            err = IMT_ERR_MALFORMED_SCALE;
            goto fail;
        }

        err = parse_scl_pitch_line(input + line_start, line_end - line_start,
                                   &degrees[parsed_degrees]);
        if (err != IMT_OK) {
            goto fail;
        }
        ++parsed_degrees;
    }

    if (!has_desc || !has_count || parsed_degrees != expected_degrees) {
        err = IMT_ERR_MALFORMED_SCALE;
        goto fail;
    }

    scale = (imt_scala_scale_t *)imt_alloc_array(1u, sizeof(imt_scala_scale_t));
    if (scale == NULL) {
        err = IMT_ERR_ALLOC;
        goto fail;
    }
    scale->description = desc_buf;
    scale->description_len = desc_len;
    scale->degrees = degrees;
    scale->degree_count = expected_degrees;
    *out = scale;
    return IMT_OK;

fail:
    if (desc_buf != NULL) {
        imt_secure_zero(desc_buf, desc_len + 1u);
        free(desc_buf);
    }
    if (degrees != NULL) {
        imt_secure_zero(degrees, expected_degrees * sizeof(imt_scl_pitch_t));
        free(degrees);
    }
    return err;
}

imt_error_t imt_parse_scl_cstr(const char *cstr, imt_scala_scale_t **out) {
    size_t len = 0u;
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cstr == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    while (len <= IMT_MAX_SCL_BYTES && cstr[len] != '\0') {
        ++len;
    }
    if (len > IMT_MAX_SCL_BYTES) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    return imt_parse_scl(cstr, len, out);
}

imt_error_t imt_scala_scale_create(const char *description,
                                   const imt_scl_pitch_t *degrees,
                                   size_t degree_count,
                                   imt_scala_scale_t **out) {
    size_t dlen = 0u;
    size_t i;
    imt_scala_scale_t *scale = NULL;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (description == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (degree_count > IMT_MAX_SCL_DEGREES) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    if (degree_count > 0u && degrees == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    for (i = 0u; i < degree_count; ++i) {
        if (degrees[i].kind == IMT_SCL_PITCH_RATIO) {
            if (degrees[i].ratio.num == 0u || degrees[i].ratio.den == 0u ||
                degrees[i].ratio.num <= degrees[i].ratio.den) {
                return IMT_ERR_MALFORMED_SCALE;
            }
        } else if (degrees[i].kind == IMT_SCL_PITCH_CENTS) {
            double c = degrees[i].cents;
            if (!imt_isfinite_d(c) || c < IMT_SUBNORMAL_THRESHOLD || c > IMT_MAX_SCL_CENTS) {
                return IMT_ERR_MALFORMED_SCALE;
            }
        } else {
            return IMT_ERR_INVALID_INPUT;
        }
    }

    while (dlen < IMT_MAX_SCL_DESCRIPTION_BYTES && description[dlen] != '\0') {
        ++dlen;
    }
    if (dlen == IMT_MAX_SCL_DESCRIPTION_BYTES && description[dlen] != '\0') {
        while (dlen > 0u && !imt_is_utf8_char_boundary(description, dlen + 1u, dlen)) {
            --dlen;
        }
    }

    scale = (imt_scala_scale_t *)imt_alloc_array(1u, sizeof(imt_scala_scale_t));
    if (scale == NULL) {
        return IMT_ERR_ALLOC;
    }
    scale->description = (char *)imt_alloc_array(dlen + 1u, 1u);
    if (scale->description == NULL) {
        free(scale);
        return IMT_ERR_ALLOC;
    }
    if (dlen > 0u) {
        memcpy(scale->description, description, dlen);
    }
    scale->description[dlen] = '\0';
    scale->description_len = dlen;

    if (degree_count > 0u) {
        scale->degrees = (imt_scl_pitch_t *)imt_alloc_array(degree_count, sizeof(imt_scl_pitch_t));
        if (scale->degrees == NULL) {
            imt_secure_zero(scale->description, dlen + 1u);
            free(scale->description);
            imt_secure_zero(scale, sizeof(*scale));
            free(scale);
            return IMT_ERR_ALLOC;
        }
        for (i = 0u; i < degree_count; ++i) {
            scale->degrees[i] = degrees[i];
        }
    }
    scale->degree_count = degree_count;
    *out = scale;
    return IMT_OK;
}

imt_error_t imt_scala_scale_clone(const imt_scala_scale_t *src, imt_scala_scale_t **out) {
    imt_scala_scale_t *copy = NULL;
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    copy = (imt_scala_scale_t *)imt_alloc_array(1u, sizeof(imt_scala_scale_t));
    if (copy == NULL) {
        return IMT_ERR_ALLOC;
    }
    copy->description = (char *)imt_alloc_array(src->description_len + 1u, 1u);
    if (copy->description == NULL) {
        imt_secure_zero(copy, sizeof(*copy));
        free(copy);
        return IMT_ERR_ALLOC;
    }
    if (src->description_len > 0u && src->description != NULL) {
        memcpy(copy->description, src->description, src->description_len);
    }
    copy->description[src->description_len] = '\0';
    copy->description_len = src->description_len;
    if (src->degree_count > 0u && src->degrees != NULL) {
        copy->degrees = (imt_scl_pitch_t *)imt_alloc_array(src->degree_count,
                                                           sizeof(imt_scl_pitch_t));
        if (copy->degrees == NULL) {
            imt_secure_zero(copy->description, copy->description_len + 1u);
            free(copy->description);
            imt_secure_zero(copy, sizeof(*copy));
            free(copy);
            return IMT_ERR_ALLOC;
        }
        memcpy(copy->degrees, src->degrees, src->degree_count * sizeof(imt_scl_pitch_t));
    }
    copy->degree_count = src->degree_count;
    *out = copy;
    return IMT_OK;
}

int imt_scala_scale_equals(const imt_scala_scale_t *a, const imt_scala_scale_t *b) {
    size_t i;
    if (a == b) {
        return 1;
    }
    if (a == NULL || b == NULL) {
        return 0;
    }
    if (a->description_len != b->description_len || a->degree_count != b->degree_count) {
        return 0;
    }
    if (a->description_len > 0u &&
        memcmp(a->description, b->description, a->description_len) != 0) {
        return 0;
    }
    for (i = 0u; i < a->degree_count; ++i) {
        if (a->degrees[i].kind != b->degrees[i].kind) {
            return 0;
        }
        if (a->degrees[i].kind == IMT_SCL_PITCH_RATIO) {
            if (!imt_rational_equals(a->degrees[i].ratio, b->degrees[i].ratio)) {
                return 0;
            }
        } else {
            if (a->degrees[i].cents != b->degrees[i].cents) {
                return 0;
            }
        }
    }
    return 1;
}

void imt_scala_scale_destroy(imt_scala_scale_t **scale) {
    imt_scala_scale_t *s;
    if (scale == NULL || *scale == NULL) {
        return;
    }
    s = *scale;
    if (s->description != NULL) {
        imt_secure_zero(s->description, s->description_len + 1u);
        free(s->description);
        s->description = NULL;
    }
    if (s->degrees != NULL) {
        imt_secure_zero(s->degrees, s->degree_count * sizeof(imt_scl_pitch_t));
        free(s->degrees);
        s->degrees = NULL;
    }
    imt_secure_zero(s, sizeof(*s));
    free(s);
    *scale = NULL;
}

const char *imt_scala_scale_description(const imt_scala_scale_t *scale) {
    if (scale == NULL || scale->description == NULL) {
        return "";
    }
    return scale->description;
}

size_t imt_scala_scale_degree_count(const imt_scala_scale_t *scale) {
    if (scale == NULL) {
        return 0u;
    }
    return scale->degree_count;
}

imt_error_t imt_scala_scale_degree(const imt_scala_scale_t *scale, size_t idx,
                                   imt_scl_pitch_t *out) {
    if (scale == NULL || out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (idx >= scale->degree_count) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = scale->degrees[idx];
    return IMT_OK;
}

imt_error_t imt_scala_scale_period_multiplier(const imt_scala_scale_t *scale,
                                              double *out_mult) {
    if (scale == NULL || out_mult == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (scale->degree_count == 0u) {
        *out_mult = 2.0;
        return IMT_OK;
    }
    *out_mult = imt_scl_pitch_to_multiplier(scale->degrees[scale->degree_count - 1u]);
    return IMT_OK;
}

imt_error_t imt_scala_scale_frequency_for_degree(const imt_scala_scale_t *scale,
                                                 double base_hz,
                                                 int32_t degree,
                                                 double *out_hz) {
    double base = 0.0;
    imt_error_t err;
    int32_t len;
    int32_t octave;
    int32_t rem;
    size_t step;
    double period;
    double step_mult;
    double hz;

    if (scale == NULL || out_hz == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (imt_ranges_overlap(scale, sizeof(*scale), out_hz, sizeof(double)) ||
        (scale->degrees != NULL &&
         imt_ranges_overlap(scale->degrees,
                            scale->degree_count * sizeof(imt_scl_pitch_t),
                            out_hz, sizeof(double)))) {
        return IMT_ERR_INVALID_INPUT;
    }

    err = imt_validate_sa_hz(base_hz, &base);
    if (err != IMT_OK) {
        return err;
    }
    if (scale->degree_count == 0u) {
        if (degree == 0) {
            *out_hz = base;
            return IMT_OK;
        }
        return IMT_ERR_INVALID_INPUT;
    }
    if (degree < -1024 || degree > 1024) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (scale->degree_count > IMT_MAX_SCL_DEGREES) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }

    len = (int32_t)scale->degree_count;
    octave = degree / len;
    rem = degree % len;
    if (rem < 0) {
        rem += len;
        octave -= 1;
    }
    step = (size_t)rem;

    err = imt_scala_scale_period_multiplier(scale, &period);
    if (err != IMT_OK) {
        return err;
    }
    if (!imt_isfinite_d(period) || period <= 0.0) {
        return IMT_ERR_INVALID_INPUT;
    }
    step_mult = (step == 0u) ? 1.0 : imt_scl_pitch_to_multiplier(scale->degrees[step - 1u]);
    if (!imt_isfinite_d(step_mult) || step_mult <= 0.0) {
        return IMT_ERR_INVALID_INPUT;
    }

    hz = base * imt_powi(period, octave) * step_mult;
    if (!imt_isfinite_d(hz) || hz < IMT_SUBNORMAL_THRESHOLD) {
        return IMT_ERR_OVERFLOW;
    }
    *out_hz = imt_canon_zero_d(hz);
    return IMT_OK;
}

static int append_str_checked(char *buf, size_t cap, size_t *pos, const char *s) {
    size_t slen = strlen(s);
    if (*pos + slen >= cap) {
        return 0;
    }
    memcpy(buf + *pos, s, slen);
    *pos += slen;
    return 1;
}

static int append_u64_checked(char *buf, size_t cap, size_t *pos, uint64_t val) {
    char tmp[32];
    size_t n = 0u;
    size_t i;
    if (val == 0u) {
        tmp[n++] = '0';
    } else {
        while (val > 0u) {
            tmp[n++] = (char)('0' + (char)(val % UINT64_C(10)));
            val /= UINT64_C(10);
        }
    }
    if (*pos + n >= cap) {
        return 0;
    }
    for (i = 0u; i < n; ++i) {
        buf[*pos + i] = tmp[n - 1u - i];
    }
    *pos += n;
    return 1;
}

imt_error_t imt_export_22_shruti_scl(char *out_buf, size_t out_cap, size_t *out_len) {
    static const char *header =
        "! Canonical 22-Shruti Just Intonation Scale (IND01)\n22-Shruti\n22\n!\n";
    static const char *footer = "2/1 ! Tara Shadja\n";
    size_t needed = 0u;
    size_t i;
    size_t pos = 0u;

    if (out_buf == NULL || out_len == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (imt_ranges_overlap(out_buf, out_cap, out_len, sizeof(size_t))) {
        return IMT_ERR_INVALID_INPUT;
    }

    needed += strlen(header);
    for (i = 1u; i < IMT_SHRUTI_COUNT; ++i) {
        char num_tmp[32];
        size_t tmp_pos = 0u;
        (void)append_u64_checked(num_tmp, sizeof(num_tmp), &tmp_pos, g_shruti_table[i].ratio.num);
        needed += tmp_pos + 1u;
        tmp_pos = 0u;
        (void)append_u64_checked(num_tmp, sizeof(num_tmp), &tmp_pos, g_shruti_table[i].ratio.den);
        needed += tmp_pos + 3u + strlen(g_shruti_table[i].name) + 1u;
    }
    needed += strlen(footer);

    if (out_cap < needed + 1u) {
        *out_len = 0u;
        return IMT_ERR_CAPACITY_EXCEEDED;
    }

    (void)append_str_checked(out_buf, out_cap, &pos, header);
    for (i = 1u; i < IMT_SHRUTI_COUNT; ++i) {
        (void)append_u64_checked(out_buf, out_cap, &pos, g_shruti_table[i].ratio.num);
        (void)append_str_checked(out_buf, out_cap, &pos, "/");
        (void)append_u64_checked(out_buf, out_cap, &pos, g_shruti_table[i].ratio.den);
        (void)append_str_checked(out_buf, out_cap, &pos, " ! ");
        (void)append_str_checked(out_buf, out_cap, &pos, g_shruti_table[i].name);
        (void)append_str_checked(out_buf, out_cap, &pos, "\n");
    }
    (void)append_str_checked(out_buf, out_cap, &pos, footer);
    out_buf[pos] = '\0';
    *out_len = pos;
    return IMT_OK;
}

/* ================================================================== */
/* 3. Hindustani Thaats, 72 Carnatic Melakartas & Canonical Ragas     */
/* ================================================================== */

const char *imt_swara_symbol(imt_swara_t swara) {
    switch (swara) {
        case IMT_SWARA_SA:          return "S";
        case IMT_SWARA_KOMAL_RE:    return "r";
        case IMT_SWARA_SHUDDHA_RE:  return "R";
        case IMT_SWARA_KOMAL_GA:    return "g";
        case IMT_SWARA_SHUDDHA_GA:  return "G";
        case IMT_SWARA_SHUDDHA_MA:  return "M";
        case IMT_SWARA_TIVRA_MA:    return "M'";
        case IMT_SWARA_PA:          return "P";
        case IMT_SWARA_KOMAL_DHA:   return "d";
        case IMT_SWARA_SHUDDHA_DHA: return "D";
        case IMT_SWARA_KOMAL_NI:    return "n";
        case IMT_SWARA_SHUDDHA_NI:  return "N";
        default:                    return "";
    }
}

imt_error_t imt_swara_default_shruti_index(imt_swara_t swara, uint8_t *out_idx) {
    if (out_idx == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    switch (swara) {
        case IMT_SWARA_SA:          *out_idx = 0u;  return IMT_OK;
        case IMT_SWARA_KOMAL_RE:    *out_idx = 2u;  return IMT_OK;
        case IMT_SWARA_SHUDDHA_RE:  *out_idx = 4u;  return IMT_OK;
        case IMT_SWARA_KOMAL_GA:    *out_idx = 6u;  return IMT_OK;
        case IMT_SWARA_SHUDDHA_GA:  *out_idx = 7u;  return IMT_OK;
        case IMT_SWARA_SHUDDHA_MA:  *out_idx = 9u;  return IMT_OK;
        case IMT_SWARA_TIVRA_MA:    *out_idx = 11u; return IMT_OK;
        case IMT_SWARA_PA:          *out_idx = 13u; return IMT_OK;
        case IMT_SWARA_KOMAL_DHA:   *out_idx = 15u; return IMT_OK;
        case IMT_SWARA_SHUDDHA_DHA: *out_idx = 16u; return IMT_OK;
        case IMT_SWARA_KOMAL_NI:    *out_idx = 18u; return IMT_OK;
        case IMT_SWARA_SHUDDHA_NI:  *out_idx = 20u; return IMT_OK;
        default:                    return IMT_ERR_INVALID_INPUT;
    }
}

static const imt_thaat_info_t g_thaat_table[IMT_THAAT_COUNT] = {
    {
        IMT_THAAT_BILAWAL, "Bilawal",
        { IMT_SWARA_SA, IMT_SWARA_SHUDDHA_RE, IMT_SWARA_SHUDDHA_GA, IMT_SWARA_SHUDDHA_MA,
          IMT_SWARA_PA, IMT_SWARA_SHUDDHA_DHA, IMT_SWARA_SHUDDHA_NI },
        { 0u, 4u, 7u, 9u, 13u, 16u, 20u }
    },
    {
        IMT_THAAT_KALYAN, "Kalyan",
        { IMT_SWARA_SA, IMT_SWARA_SHUDDHA_RE, IMT_SWARA_SHUDDHA_GA, IMT_SWARA_TIVRA_MA,
          IMT_SWARA_PA, IMT_SWARA_SHUDDHA_DHA, IMT_SWARA_SHUDDHA_NI },
        { 0u, 4u, 7u, 11u, 13u, 16u, 20u }
    },
    {
        IMT_THAAT_KHAMAJ, "Khamaj",
        { IMT_SWARA_SA, IMT_SWARA_SHUDDHA_RE, IMT_SWARA_SHUDDHA_GA, IMT_SWARA_SHUDDHA_MA,
          IMT_SWARA_PA, IMT_SWARA_SHUDDHA_DHA, IMT_SWARA_KOMAL_NI },
        { 0u, 4u, 7u, 9u, 13u, 16u, 18u }
    },
    {
        IMT_THAAT_BHAIRAV, "Bhairav",
        { IMT_SWARA_SA, IMT_SWARA_KOMAL_RE, IMT_SWARA_SHUDDHA_GA, IMT_SWARA_SHUDDHA_MA,
          IMT_SWARA_PA, IMT_SWARA_KOMAL_DHA, IMT_SWARA_SHUDDHA_NI },
        { 0u, 1u, 7u, 9u, 13u, 14u, 20u }
    },
    {
        IMT_THAAT_POORVI, "Poorvi",
        { IMT_SWARA_SA, IMT_SWARA_KOMAL_RE, IMT_SWARA_SHUDDHA_GA, IMT_SWARA_TIVRA_MA,
          IMT_SWARA_PA, IMT_SWARA_KOMAL_DHA, IMT_SWARA_SHUDDHA_NI },
        { 0u, 2u, 7u, 11u, 13u, 15u, 20u }
    },
    {
        IMT_THAAT_MARWA, "Marwa",
        { IMT_SWARA_SA, IMT_SWARA_KOMAL_RE, IMT_SWARA_SHUDDHA_GA, IMT_SWARA_TIVRA_MA,
          IMT_SWARA_PA, IMT_SWARA_SHUDDHA_DHA, IMT_SWARA_SHUDDHA_NI },
        { 0u, 2u, 7u, 11u, 13u, 16u, 20u }
    },
    {
        IMT_THAAT_KAFI, "Kafi",
        { IMT_SWARA_SA, IMT_SWARA_SHUDDHA_RE, IMT_SWARA_KOMAL_GA, IMT_SWARA_SHUDDHA_MA,
          IMT_SWARA_PA, IMT_SWARA_SHUDDHA_DHA, IMT_SWARA_KOMAL_NI },
        { 0u, 3u, 6u, 9u, 13u, 16u, 18u }
    },
    {
        IMT_THAAT_ASAVARI, "Asavari",
        { IMT_SWARA_SA, IMT_SWARA_SHUDDHA_RE, IMT_SWARA_KOMAL_GA, IMT_SWARA_SHUDDHA_MA,
          IMT_SWARA_PA, IMT_SWARA_KOMAL_DHA, IMT_SWARA_KOMAL_NI },
        { 0u, 4u, 5u, 9u, 13u, 14u, 18u }
    },
    {
        IMT_THAAT_BHAIRAVI, "Bhairavi",
        { IMT_SWARA_SA, IMT_SWARA_KOMAL_RE, IMT_SWARA_KOMAL_GA, IMT_SWARA_SHUDDHA_MA,
          IMT_SWARA_PA, IMT_SWARA_KOMAL_DHA, IMT_SWARA_KOMAL_NI },
        { 0u, 2u, 5u, 9u, 13u, 15u, 18u }
    },
    {
        IMT_THAAT_TODI, "Todi",
        { IMT_SWARA_SA, IMT_SWARA_KOMAL_RE, IMT_SWARA_KOMAL_GA, IMT_SWARA_TIVRA_MA,
          IMT_SWARA_PA, IMT_SWARA_KOMAL_DHA, IMT_SWARA_SHUDDHA_NI },
        { 0u, 1u, 5u, 12u, 13u, 14u, 20u }
    }
};

imt_error_t imt_thaat_info(imt_thaat_t thaat, imt_thaat_info_t *out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if ((int)thaat < 0 || (size_t)thaat >= IMT_THAAT_COUNT) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = g_thaat_table[(size_t)thaat];
    return IMT_OK;
}

imt_error_t imt_thaat_by_index(size_t idx, imt_thaat_info_t *out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (idx >= IMT_THAAT_COUNT) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = g_thaat_table[idx];
    return IMT_OK;
}

static const char *const g_chakra_names[IMT_CHAKRA_COUNT] = {
    "Indu", "Netra", "Agni", "Veda", "Bana", "Rutu",
    "Rishi", "Vasu", "Brahma", "Disi", "Rudra", "Aditya"
};

static const char *const g_melakarta_names[72] = {
    "Kanakangi", "Ratnangi", "Ganamurti", "Vanaspati", "Manavati", "Tanarupi",
    "Senavati", "Hanumatodi", "Dhenuka", "Natakapriya", "Kokilapriya", "Rupavati",
    "Gayakapriya", "Vakulabharanam", "Mayamalavagowla", "Chakravakam", "Suryakantam", "Hatakambari",
    "Jhankaradhwani", "Natabhairavi", "Keeravani", "Kharaharapriya", "Gourimanohari", "Varunapriya",
    "Mararanjani", "Charukesi", "Sarasangi", "Harikambhoji", "Dheerasankarabharanam", "Naganandini",
    "Yagapriya", "Ragavardhani", "Gangeyabhushani", "Vagadheeswari", "Shulini", "Chalanata",
    "Salagam", "Jalarnavam", "Jhalavarali", "Navaneetam", "Pavani", "Raghupriya",
    "Gavambhodi", "Bhavapriya", "Shubhapantuvarali", "Shadvidamargini", "Suvarnangi", "Divyamani",
    "Dhavalambari", "Namanarayani", "Kamavardhani", "Ramapriya", "Gamanashrama", "Vishwambari",
    "Shamalangi", "Shanmukhapriya", "Simhendramadhyamam", "Hemavati", "Dharmavati", "Neetimati",
    "Kantamani", "Rishabhapriya", "Latangi", "Vachaspati", "Mechakalyani", "Chitrambari",
    "Sucharitra", "Jyotiswarupini", "Dhatuvardhani", "Nasikabhushani", "Kosalam", "Rasikapriya"
};

const char *imt_chakra_name(size_t chakra_zero_idx) {
    if (chakra_zero_idx >= IMT_CHAKRA_COUNT) {
        return "";
    }
    return g_chakra_names[chakra_zero_idx];
}

const char *imt_melakarta_name(uint8_t number) {
    if (number == 0u || number > IMT_MELAKARTA_COUNT) {
        return "";
    }
    return g_melakarta_names[(size_t)(number - 1u)];
}

imt_error_t imt_melakarta_swaras(uint8_t number, imt_melakarta_swaras_t *out) {
    uint8_t z;
    uint8_t m;
    uint8_t p;
    uint8_t u;
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (number == 0u || number > IMT_MELAKARTA_COUNT) {
        return IMT_ERR_INVALID_INPUT;
    }
    z = (uint8_t)(number - 1u);
    m = (number <= 36u) ? 1u : 2u;
    p = (uint8_t)((z % 36u) / 6u);
    u = (uint8_t)(z % 6u);

    out->m = m;
    switch (p) {
        case 0u: out->r = 1u; out->g = 1u; break;
        case 1u: out->r = 1u; out->g = 2u; break;
        case 2u: out->r = 1u; out->g = 3u; break;
        case 3u: out->r = 2u; out->g = 2u; break;
        case 4u: out->r = 2u; out->g = 3u; break;
        default: out->r = 3u; out->g = 3u; break;
    }
    switch (u) {
        case 0u: out->d = 1u; out->n = 1u; break;
        case 1u: out->d = 1u; out->n = 2u; break;
        case 2u: out->d = 1u; out->n = 3u; break;
        case 3u: out->d = 2u; out->n = 2u; break;
        case 4u: out->d = 2u; out->n = 3u; break;
        default: out->d = 3u; out->n = 3u; break;
    }
    return IMT_OK;
}

imt_error_t imt_melakarta_swaras_to_shruti_indices(imt_melakarta_swaras_t swaras,
                                                   uint8_t out_indices[7]) {
    uint8_t r_idx;
    uint8_t g_idx;
    uint8_t m_idx;
    uint8_t d_idx;
    uint8_t n_idx;
    if (out_indices == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (swaras.r < 1u || swaras.r > 3u || swaras.g < 1u || swaras.g > 3u || swaras.r > swaras.g ||
        (swaras.m != 1u && swaras.m != 2u) ||
        swaras.d < 1u || swaras.d > 3u || swaras.n < 1u || swaras.n > 3u || swaras.d > swaras.n) {
        return IMT_ERR_INVALID_INPUT;
    }
    r_idx = (swaras.r == 1u) ? 2u : ((swaras.r == 2u) ? 4u : 6u);
    g_idx = (swaras.g == 1u) ? 4u : ((swaras.g == 2u) ? 6u : 7u);
    m_idx = (swaras.m == 1u) ? 9u : 11u;
    d_idx = (swaras.d == 1u) ? 15u : ((swaras.d == 2u) ? 16u : 18u);
    n_idx = (swaras.n == 1u) ? 16u : ((swaras.n == 2u) ? 18u : 20u);

    out_indices[0] = 0u;
    out_indices[1] = r_idx;
    out_indices[2] = g_idx;
    out_indices[3] = m_idx;
    out_indices[4] = 13u;
    out_indices[5] = d_idx;
    out_indices[6] = n_idx;
    return IMT_OK;
}

imt_error_t imt_melakarta_info(uint8_t number, imt_melakarta_info_t *out) {
    imt_melakarta_swaras_t swaras;
    size_t idx;
    size_t chakra_zero;
    imt_error_t err;
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    err = imt_melakarta_swaras(number, &swaras);
    if (err != IMT_OK) {
        return err;
    }
    idx = (size_t)(number - 1u);
    chakra_zero = idx / 6u;
    out->number = number;
    out->name = g_melakarta_names[idx];
    out->chakra_index = (uint8_t)(chakra_zero + 1u);
    out->chakra_name = g_chakra_names[chakra_zero];
    out->swaras = swaras;
    return imt_melakarta_swaras_to_shruti_indices(swaras, out->shruti_indices);
}

imt_error_t imt_swara_step_ratio(imt_swara_step_t step, imt_rational_ratio_t *out) {
    return imt_shruti_ratio(step.shruti_index, out);
}

imt_error_t imt_swara_step_frequency_hz(imt_swara_step_t step, double sa_hz,
                                        int32_t base_octave, double *out_hz) {
    int32_t off = (int32_t)step.octave_offset;
    if (out_hz == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if ((off > 0 && base_octave > INT32_MAX - off) ||
        (off < 0 && base_octave < INT32_MIN - off)) {
        return IMT_ERR_OVERFLOW;
    }
    return imt_shruti_frequency_hz(step.shruti_index, sa_hz, base_octave + off, out_hz);
}

/* Canonical Raga phrases */
static const imt_swara_step_t YAMAN_AROHA[] = {
    { IMT_SWARA_SHUDDHA_NI, 20u, -1 }, { IMT_SWARA_SHUDDHA_RE, 4u, 0 },
    { IMT_SWARA_SHUDDHA_GA, 7u, 0 },   { IMT_SWARA_TIVRA_MA, 11u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_SHUDDHA_NI, 20u, 0 },
    { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t YAMAN_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },           { IMT_SWARA_SHUDDHA_NI, 20u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_TIVRA_MA, 11u, 0 },    { IMT_SWARA_SHUDDHA_GA, 7u, 0 },
    { IMT_SWARA_SHUDDHA_RE, 4u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};
static const imt_swara_step_t YAMAN_PAKAD[] = {
    { IMT_SWARA_SHUDDHA_NI, 20u, -1 }, { IMT_SWARA_SHUDDHA_RE, 4u, 0 },
    { IMT_SWARA_SHUDDHA_GA, 7u, 0 },   { IMT_SWARA_SHUDDHA_RE, 4u, 0 },
    { IMT_SWARA_SA, 0u, 0 },           { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_TIVRA_MA, 11u, 0 },    { IMT_SWARA_SHUDDHA_GA, 7u, 0 },
    { IMT_SWARA_SHUDDHA_RE, 4u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t BHAIRAV_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },         { IMT_SWARA_KOMAL_RE, 1u, 0 },
    { IMT_SWARA_SHUDDHA_GA, 7u, 0 }, { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_PA, 13u, 0 },        { IMT_SWARA_KOMAL_DHA, 14u, 0 },
    { IMT_SWARA_SHUDDHA_NI, 20u, 0 },{ IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t BHAIRAV_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },         { IMT_SWARA_SHUDDHA_NI, 20u, 0 },
    { IMT_SWARA_KOMAL_DHA, 14u, 0 }, { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 }, { IMT_SWARA_SHUDDHA_GA, 7u, 0 },
    { IMT_SWARA_KOMAL_RE, 1u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};
static const imt_swara_step_t BHAIRAV_PAKAD[] = {
    { IMT_SWARA_SHUDDHA_GA, 7u, 0 }, { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_KOMAL_DHA, 14u, 0 }, { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 }, { IMT_SWARA_SHUDDHA_GA, 7u, 0 },
    { IMT_SWARA_KOMAL_RE, 1u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t BHAIRAVI_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },         { IMT_SWARA_KOMAL_RE, 2u, 0 },
    { IMT_SWARA_KOMAL_GA, 5u, 0 },   { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_PA, 13u, 0 },        { IMT_SWARA_KOMAL_DHA, 15u, 0 },
    { IMT_SWARA_KOMAL_NI, 18u, 0 },  { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t BHAIRAVI_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },         { IMT_SWARA_KOMAL_NI, 18u, 0 },
    { IMT_SWARA_KOMAL_DHA, 15u, 0 }, { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 }, { IMT_SWARA_KOMAL_GA, 5u, 0 },
    { IMT_SWARA_KOMAL_RE, 2u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};
static const imt_swara_step_t BHAIRAVI_PAKAD[] = {
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 }, { IMT_SWARA_KOMAL_GA, 5u, 0 },
    { IMT_SWARA_KOMAL_RE, 2u, 0 },   { IMT_SWARA_SA, 0u, 0 },
    { IMT_SWARA_KOMAL_DHA, 15u, -1 },{ IMT_SWARA_KOMAL_NI, 18u, -1 },
    { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t BHIMPALASI_AROHA[] = {
    { IMT_SWARA_KOMAL_NI, 18u, -1 }, { IMT_SWARA_SA, 0u, 0 },
    { IMT_SWARA_KOMAL_GA, 6u, 0 },   { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_PA, 13u, 0 },        { IMT_SWARA_KOMAL_NI, 18u, 0 },
    { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t BHIMPALASI_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },           { IMT_SWARA_KOMAL_NI, 18u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 },   { IMT_SWARA_KOMAL_GA, 6u, 0 },
    { IMT_SWARA_SHUDDHA_RE, 3u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};
static const imt_swara_step_t BHIMPALASI_PAKAD[] = {
    { IMT_SWARA_KOMAL_NI, 18u, -1 }, { IMT_SWARA_SA, 0u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 }, { IMT_SWARA_KOMAL_GA, 6u, 0 },
    { IMT_SWARA_PA, 13u, 0 },        { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_KOMAL_GA, 6u, 0 },   { IMT_SWARA_SHUDDHA_RE, 3u, 0 },
    { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t DARBARI_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },         { IMT_SWARA_SHUDDHA_RE, 4u, 0 },
    { IMT_SWARA_KOMAL_GA, 5u, 0 },   { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_PA, 13u, 0 },        { IMT_SWARA_KOMAL_DHA, 14u, 0 },
    { IMT_SWARA_KOMAL_NI, 18u, 0 },  { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t DARBARI_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },         { IMT_SWARA_KOMAL_DHA, 14u, 0 },
    { IMT_SWARA_KOMAL_NI, 18u, 0 },  { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 }, { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_KOMAL_GA, 5u, 0 },   { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_SHUDDHA_RE, 4u, 0 }, { IMT_SWARA_SA, 0u, 0 }
};
static const imt_swara_step_t DARBARI_PAKAD[] = {
    { IMT_SWARA_KOMAL_GA, 5u, 0 },   { IMT_SWARA_SHUDDHA_RE, 4u, 0 },
    { IMT_SWARA_SA, 0u, 0 },         { IMT_SWARA_KOMAL_DHA, 14u, -1 },
    { IMT_SWARA_KOMAL_NI, 18u, -1 }, { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t MALKAUNS_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },         { IMT_SWARA_KOMAL_GA, 5u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 }, { IMT_SWARA_KOMAL_DHA, 15u, 0 },
    { IMT_SWARA_KOMAL_NI, 18u, 0 },  { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t MALKAUNS_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },         { IMT_SWARA_KOMAL_NI, 18u, 0 },
    { IMT_SWARA_KOMAL_DHA, 15u, 0 }, { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_KOMAL_GA, 5u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};
static const imt_swara_step_t MALKAUNS_PAKAD[] = {
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 }, { IMT_SWARA_KOMAL_GA, 5u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 }, { IMT_SWARA_KOMAL_DHA, 15u, 0 },
    { IMT_SWARA_KOMAL_NI, 18u, 0 },  { IMT_SWARA_KOMAL_DHA, 15u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 }, { IMT_SWARA_KOMAL_GA, 5u, 0 },
    { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t BAGESHRI_AROHA[] = {
    { IMT_SWARA_KOMAL_NI, 18u, -1 }, { IMT_SWARA_SA, 0u, 0 },
    { IMT_SWARA_KOMAL_GA, 6u, 0 },   { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 },{ IMT_SWARA_KOMAL_NI, 18u, 0 },
    { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t BAGESHRI_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },           { IMT_SWARA_KOMAL_NI, 18u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_PA, 13u, 0 },          { IMT_SWARA_SHUDDHA_DHA, 16u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 },   { IMT_SWARA_KOMAL_GA, 6u, 0 },
    { IMT_SWARA_SHUDDHA_RE, 3u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};
static const imt_swara_step_t BAGESHRI_PAKAD[] = {
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_KOMAL_NI, 18u, 0 },
    { IMT_SWARA_SA, 0u, 1 },           { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_KOMAL_GA, 6u, 0 },     { IMT_SWARA_SHUDDHA_RE, 3u, 0 },
    { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t KHAMAJ_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },           { IMT_SWARA_SHUDDHA_GA, 7u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 },   { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_SHUDDHA_NI, 20u, 0 },
    { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t KHAMAJ_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },           { IMT_SWARA_KOMAL_NI, 18u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 },   { IMT_SWARA_SHUDDHA_GA, 7u, 0 },
    { IMT_SWARA_SHUDDHA_RE, 4u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};
static const imt_swara_step_t KHAMAJ_PAKAD[] = {
    { IMT_SWARA_SHUDDHA_GA, 7u, 0 },   { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_PA, 13u, 0 },          { IMT_SWARA_SHUDDHA_DHA, 16u, 0 },
    { IMT_SWARA_KOMAL_NI, 18u, 0 },    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 },
    { IMT_SWARA_PA, 13u, 0 },          { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_SHUDDHA_GA, 7u, 0 }
};

static const imt_swara_step_t TODI_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },         { IMT_SWARA_KOMAL_RE, 1u, 0 },
    { IMT_SWARA_KOMAL_GA, 5u, 0 },   { IMT_SWARA_TIVRA_MA, 12u, 0 },
    { IMT_SWARA_KOMAL_DHA, 14u, 0 }, { IMT_SWARA_SHUDDHA_NI, 20u, 0 },
    { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t TODI_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },         { IMT_SWARA_SHUDDHA_NI, 20u, 0 },
    { IMT_SWARA_KOMAL_DHA, 14u, 0 }, { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_TIVRA_MA, 12u, 0 },  { IMT_SWARA_KOMAL_GA, 5u, 0 },
    { IMT_SWARA_KOMAL_RE, 1u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};
static const imt_swara_step_t TODI_PAKAD[] = {
    { IMT_SWARA_KOMAL_DHA, 14u, -1 },{ IMT_SWARA_SHUDDHA_NI, 20u, -1 },
    { IMT_SWARA_SA, 0u, 0 },         { IMT_SWARA_KOMAL_RE, 1u, 0 },
    { IMT_SWARA_KOMAL_GA, 5u, 0 },   { IMT_SWARA_KOMAL_RE, 1u, 0 },
    { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t KALYANI_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },           { IMT_SWARA_SHUDDHA_RE, 4u, 0 },
    { IMT_SWARA_SHUDDHA_GA, 7u, 0 },   { IMT_SWARA_TIVRA_MA, 11u, 0 },
    { IMT_SWARA_PA, 13u, 0 },          { IMT_SWARA_SHUDDHA_DHA, 16u, 0 },
    { IMT_SWARA_SHUDDHA_NI, 20u, 0 },  { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t KALYANI_PAKAD[] = {
    { IMT_SWARA_SHUDDHA_GA, 7u, 0 },   { IMT_SWARA_TIVRA_MA, 11u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_SHUDDHA_NI, 20u, 0 },
    { IMT_SWARA_SA, 0u, 1 }
};

static const imt_swara_step_t SHANKARABHARANAM_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },           { IMT_SWARA_SHUDDHA_RE, 4u, 0 },
    { IMT_SWARA_SHUDDHA_GA, 7u, 0 },   { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_PA, 13u, 0 },          { IMT_SWARA_SHUDDHA_DHA, 16u, 0 },
    { IMT_SWARA_SHUDDHA_NI, 20u, 0 },  { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t SHANKARABHARANAM_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },           { IMT_SWARA_SHUDDHA_NI, 20u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 },   { IMT_SWARA_SHUDDHA_GA, 7u, 0 },
    { IMT_SWARA_SHUDDHA_RE, 4u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t KHARAHARAPRIYA_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },           { IMT_SWARA_SHUDDHA_RE, 4u, 0 },
    { IMT_SWARA_KOMAL_GA, 6u, 0 },     { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_PA, 13u, 0 },          { IMT_SWARA_SHUDDHA_DHA, 16u, 0 },
    { IMT_SWARA_KOMAL_NI, 18u, 0 },    { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t KHARAHARAPRIYA_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },           { IMT_SWARA_KOMAL_NI, 18u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 },   { IMT_SWARA_KOMAL_GA, 6u, 0 },
    { IMT_SWARA_SHUDDHA_RE, 4u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t MAYAMALAVAGOWLA_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },         { IMT_SWARA_KOMAL_RE, 2u, 0 },
    { IMT_SWARA_SHUDDHA_GA, 7u, 0 }, { IMT_SWARA_SHUDDHA_MA, 9u, 0 },
    { IMT_SWARA_PA, 13u, 0 },        { IMT_SWARA_KOMAL_DHA, 15u, 0 },
    { IMT_SWARA_SHUDDHA_NI, 20u, 0 },{ IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t MAYAMALAVAGOWLA_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },         { IMT_SWARA_SHUDDHA_NI, 20u, 0 },
    { IMT_SWARA_KOMAL_DHA, 15u, 0 }, { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 }, { IMT_SWARA_SHUDDHA_GA, 7u, 0 },
    { IMT_SWARA_KOMAL_RE, 2u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t MOHANAM_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },           { IMT_SWARA_SHUDDHA_RE, 4u, 0 },
    { IMT_SWARA_SHUDDHA_GA, 7u, 0 },   { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t MOHANAM_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },           { IMT_SWARA_SHUDDHA_DHA, 16u, 0 },
    { IMT_SWARA_PA, 13u, 0 },          { IMT_SWARA_SHUDDHA_GA, 7u, 0 },
    { IMT_SWARA_SHUDDHA_RE, 4u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t HAMSADHWANI_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },          { IMT_SWARA_SHUDDHA_RE, 4u, 0 },
    { IMT_SWARA_SHUDDHA_GA, 7u, 0 },  { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_NI, 20u, 0 }, { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t HAMSADHWANI_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },          { IMT_SWARA_SHUDDHA_NI, 20u, 0 },
    { IMT_SWARA_PA, 13u, 0 },         { IMT_SWARA_SHUDDHA_GA, 7u, 0 },
    { IMT_SWARA_SHUDDHA_RE, 4u, 0 },  { IMT_SWARA_SA, 0u, 0 }
};

static const imt_swara_step_t DESH_AROHA[] = {
    { IMT_SWARA_SA, 0u, 0 },          { IMT_SWARA_SHUDDHA_RE, 4u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 },  { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_NI, 20u, 0 }, { IMT_SWARA_SA, 0u, 1 }
};
static const imt_swara_step_t DESH_AVAROHA[] = {
    { IMT_SWARA_SA, 0u, 1 },           { IMT_SWARA_KOMAL_NI, 18u, 0 },
    { IMT_SWARA_SHUDDHA_DHA, 16u, 0 }, { IMT_SWARA_PA, 13u, 0 },
    { IMT_SWARA_SHUDDHA_MA, 9u, 0 },   { IMT_SWARA_SHUDDHA_GA, 7u, 0 },
    { IMT_SWARA_SHUDDHA_RE, 4u, 0 },   { IMT_SWARA_SA, 0u, 0 }
};

#define ARR_LEN(a) (sizeof(a) / sizeof((a)[0]))

static const imt_raga_t g_canonical_ragas[IMT_CANONICAL_RAGA_COUNT] = {
    { IMT_RAGA_YAMAN, "Yaman", IMT_TRADITION_HINDUSTANI, 1, IMT_THAAT_KALYAN, 1, 65u,
      YAMAN_AROHA, ARR_LEN(YAMAN_AROHA), YAMAN_AVAROHA, ARR_LEN(YAMAN_AVAROHA),
      IMT_SWARA_SHUDDHA_GA, IMT_SWARA_SHUDDHA_NI, YAMAN_PAKAD, ARR_LEN(YAMAN_PAKAD),
      "First Prahar of Night (6 PM - 9 PM)" },
    { IMT_RAGA_BHAIRAV, "Bhairav", IMT_TRADITION_HINDUSTANI, 1, IMT_THAAT_BHAIRAV, 1, 15u,
      BHAIRAV_AROHA, ARR_LEN(BHAIRAV_AROHA), BHAIRAV_AVAROHA, ARR_LEN(BHAIRAV_AVAROHA),
      IMT_SWARA_KOMAL_DHA, IMT_SWARA_KOMAL_RE, BHAIRAV_PAKAD, ARR_LEN(BHAIRAV_PAKAD),
      "Early Morning (6 AM - 9 AM)" },
    { IMT_RAGA_BHAIRAVI, "Bhairavi", IMT_TRADITION_HINDUSTANI, 1, IMT_THAAT_BHAIRAVI, 1, 8u,
      BHAIRAVI_AROHA, ARR_LEN(BHAIRAVI_AROHA), BHAIRAVI_AVAROHA, ARR_LEN(BHAIRAVI_AVAROHA),
      IMT_SWARA_SHUDDHA_MA, IMT_SWARA_SA, BHAIRAVI_PAKAD, ARR_LEN(BHAIRAVI_PAKAD),
      "Morning / Concluding Raga" },
    { IMT_RAGA_BHIMPALASI, "Bhimpalasi", IMT_TRADITION_HINDUSTANI, 1, IMT_THAAT_KAFI, 1, 22u,
      BHIMPALASI_AROHA, ARR_LEN(BHIMPALASI_AROHA), BHIMPALASI_AVAROHA, ARR_LEN(BHIMPALASI_AVAROHA),
      IMT_SWARA_SHUDDHA_MA, IMT_SWARA_SA, BHIMPALASI_PAKAD, ARR_LEN(BHIMPALASI_PAKAD),
      "Afternoon (12 PM - 3 PM)" },
    { IMT_RAGA_DARBARI_KANADA, "Darbari Kanada", IMT_TRADITION_HINDUSTANI, 1, IMT_THAAT_ASAVARI, 1, 20u,
      DARBARI_AROHA, ARR_LEN(DARBARI_AROHA), DARBARI_AVAROHA, ARR_LEN(DARBARI_AVAROHA),
      IMT_SWARA_SHUDDHA_RE, IMT_SWARA_PA, DARBARI_PAKAD, ARR_LEN(DARBARI_PAKAD),
      "Midnight (12 AM - 3 AM)" },
    { IMT_RAGA_MALKAUNS, "Malkauns", IMT_TRADITION_HINDUSTANI, 1, IMT_THAAT_BHAIRAVI, 0, 0u,
      MALKAUNS_AROHA, ARR_LEN(MALKAUNS_AROHA), MALKAUNS_AVAROHA, ARR_LEN(MALKAUNS_AVAROHA),
      IMT_SWARA_SHUDDHA_MA, IMT_SWARA_SA, MALKAUNS_PAKAD, ARR_LEN(MALKAUNS_PAKAD),
      "Late Night (12 AM - 3 AM)" },
    { IMT_RAGA_BAGESHRI, "Bageshri", IMT_TRADITION_HINDUSTANI, 1, IMT_THAAT_KAFI, 1, 22u,
      BAGESHRI_AROHA, ARR_LEN(BAGESHRI_AROHA), BAGESHRI_AVAROHA, ARR_LEN(BAGESHRI_AVAROHA),
      IMT_SWARA_SHUDDHA_MA, IMT_SWARA_SA, BAGESHRI_PAKAD, ARR_LEN(BAGESHRI_PAKAD),
      "Second Prahar of Night (9 PM - 12 AM)" },
    { IMT_RAGA_KHAMAJ, "Khamaj", IMT_TRADITION_HINDUSTANI, 1, IMT_THAAT_KHAMAJ, 1, 28u,
      KHAMAJ_AROHA, ARR_LEN(KHAMAJ_AROHA), KHAMAJ_AVAROHA, ARR_LEN(KHAMAJ_AVAROHA),
      IMT_SWARA_SHUDDHA_GA, IMT_SWARA_SHUDDHA_NI, KHAMAJ_PAKAD, ARR_LEN(KHAMAJ_PAKAD),
      "Second Prahar of Night (9 PM - 12 AM)" },
    { IMT_RAGA_TODI, "Todi", IMT_TRADITION_HINDUSTANI, 1, IMT_THAAT_TODI, 1, 45u,
      TODI_AROHA, ARR_LEN(TODI_AROHA), TODI_AVAROHA, ARR_LEN(TODI_AVAROHA),
      IMT_SWARA_KOMAL_DHA, IMT_SWARA_KOMAL_GA, TODI_PAKAD, ARR_LEN(TODI_PAKAD),
      "Late Morning (9 AM - 12 PM)" },
    { IMT_RAGA_KALYANI, "Kalyani", IMT_TRADITION_CARNATIC, 1, IMT_THAAT_KALYAN, 1, 65u,
      KALYANI_AROHA, ARR_LEN(KALYANI_AROHA), YAMAN_AVAROHA, ARR_LEN(YAMAN_AVAROHA),
      IMT_SWARA_SHUDDHA_GA, IMT_SWARA_SHUDDHA_NI, KALYANI_PAKAD, ARR_LEN(KALYANI_PAKAD),
      "Evening" },
    { IMT_RAGA_SHANKARABHARANAM, "Shankarabharanam", IMT_TRADITION_CARNATIC, 1, IMT_THAAT_BILAWAL, 1, 29u,
      SHANKARABHARANAM_AROHA, ARR_LEN(SHANKARABHARANAM_AROHA),
      SHANKARABHARANAM_AVAROHA, ARR_LEN(SHANKARABHARANAM_AVAROHA),
      IMT_SWARA_SHUDDHA_GA, IMT_SWARA_SHUDDHA_NI,
      SHANKARABHARANAM_AROHA, ARR_LEN(SHANKARABHARANAM_AROHA),
      "Anytime" },
    { IMT_RAGA_KHARAHARAPRIYA, "Kharaharapriya", IMT_TRADITION_CARNATIC, 1, IMT_THAAT_KAFI, 1, 22u,
      KHARAHARAPRIYA_AROHA, ARR_LEN(KHARAHARAPRIYA_AROHA),
      KHARAHARAPRIYA_AVAROHA, ARR_LEN(KHARAHARAPRIYA_AVAROHA),
      IMT_SWARA_SHUDDHA_RE, IMT_SWARA_PA,
      KHARAHARAPRIYA_AROHA, ARR_LEN(KHARAHARAPRIYA_AROHA),
      "Anytime" },
    { IMT_RAGA_MAYAMALAVAGOWLA, "Mayamalavagowla", IMT_TRADITION_CARNATIC, 1, IMT_THAAT_BHAIRAV, 1, 15u,
      MAYAMALAVAGOWLA_AROHA, ARR_LEN(MAYAMALAVAGOWLA_AROHA),
      MAYAMALAVAGOWLA_AVAROHA, ARR_LEN(MAYAMALAVAGOWLA_AVAROHA),
      IMT_SWARA_KOMAL_RE, IMT_SWARA_KOMAL_DHA,
      MAYAMALAVAGOWLA_AROHA, ARR_LEN(MAYAMALAVAGOWLA_AROHA),
      "Dawn / Pedagogical" },
    { IMT_RAGA_MOHANAM, "Mohanam", IMT_TRADITION_CARNATIC, 1, IMT_THAAT_BILAWAL, 1, 28u,
      MOHANAM_AROHA, ARR_LEN(MOHANAM_AROHA), MOHANAM_AVAROHA, ARR_LEN(MOHANAM_AVAROHA),
      IMT_SWARA_SHUDDHA_GA, IMT_SWARA_SHUDDHA_DHA,
      MOHANAM_AROHA, ARR_LEN(MOHANAM_AROHA),
      "Evening" },
    { IMT_RAGA_HAMSADHWANI, "Hamsadhwani", IMT_TRADITION_CARNATIC, 1, IMT_THAAT_BILAWAL, 1, 29u,
      HAMSADHWANI_AROHA, ARR_LEN(HAMSADHWANI_AROHA), HAMSADHWANI_AVAROHA, ARR_LEN(HAMSADHWANI_AVAROHA),
      IMT_SWARA_SHUDDHA_GA, IMT_SWARA_SHUDDHA_NI,
      HAMSADHWANI_AROHA, ARR_LEN(HAMSADHWANI_AROHA),
      "Evening / Invocation" },
    { IMT_RAGA_DESH, "Desh", IMT_TRADITION_HINDUSTANI, 1, IMT_THAAT_KHAMAJ, 1, 28u,
      DESH_AROHA, ARR_LEN(DESH_AROHA), DESH_AVAROHA, ARR_LEN(DESH_AVAROHA),
      IMT_SWARA_SHUDDHA_RE, IMT_SWARA_PA, DESH_AVAROHA, ARR_LEN(DESH_AVAROHA),
      "Second Prahar of Night (9 PM - 12 AM)" },
    { IMT_RAGA_BHOOPALI, "Bhoopali", IMT_TRADITION_HINDUSTANI, 1, IMT_THAAT_KALYAN, 1, 65u,
      MOHANAM_AROHA, ARR_LEN(MOHANAM_AROHA), MOHANAM_AVAROHA, ARR_LEN(MOHANAM_AVAROHA),
      IMT_SWARA_SHUDDHA_GA, IMT_SWARA_SHUDDHA_DHA,
      MOHANAM_AVAROHA, ARR_LEN(MOHANAM_AVAROHA),
      "First Prahar of Night (6 PM - 9 PM)" }
};

imt_error_t imt_get_raga(imt_raga_id_t id, imt_raga_t *out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if ((int)id < 0 || (size_t)id >= IMT_CANONICAL_RAGA_COUNT) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = g_canonical_ragas[(size_t)id];
    return IMT_OK;
}

imt_error_t imt_raga_by_index(size_t idx, imt_raga_t *out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (idx >= IMT_CANONICAL_RAGA_COUNT) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = g_canonical_ragas[idx];
    return IMT_OK;
}

static char ascii_tolower(char c) {
    if (c >= 'A' && c <= 'Z') {
        return (char)(c - 'A' + 'a');
    }
    return c;
}

static int ascii_eq_ignore_case(const char *a, size_t a_len, const char *b) {
    size_t b_len = strlen(b);
    size_t i;
    if (a_len != b_len) {
        return 0;
    }
    for (i = 0u; i < a_len; ++i) {
        if (ascii_tolower(a[i]) != ascii_tolower(b[i])) {
            return 0;
        }
    }
    return 1;
}

imt_error_t imt_find_raga_by_name(const char *name, size_t len, imt_raga_t *out) {
    size_t t_start = 0u;
    size_t t_end = 0u;
    size_t t_len;
    size_t i;

    if (out == NULL || name == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (len > 4096u) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (memchr(name, '\0', len) != NULL) {
        return IMT_ERR_INVALID_INPUT;
    }
    trim_span(name, len, &t_start, &t_end);
    t_len = t_end - t_start;
    if (t_len == 0u || t_len > 128u) {
        return IMT_ERR_INVALID_INPUT;
    }
    for (i = 0u; i < IMT_CANONICAL_RAGA_COUNT; ++i) {
        if (ascii_eq_ignore_case(name + t_start, t_len, g_canonical_ragas[i].name)) {
            *out = g_canonical_ragas[i];
            return IMT_OK;
        }
    }
    return IMT_ERR_INVALID_INPUT;
}

imt_error_t imt_find_raga_by_name_cstr(const char *name, imt_raga_t *out) {
    size_t len = 0u;
    if (out == NULL || name == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    while (len <= 4096u && name[len] != '\0') {
        ++len;
    }
    if (len > 4096u) {
        return IMT_ERR_INVALID_INPUT;
    }
    return imt_find_raga_by_name(name, len, out);
}

static imt_error_t raga_step_slice_frequencies(const imt_raga_t *raga,
                                               const imt_swara_step_t *steps,
                                               size_t step_count,
                                               double sa_hz,
                                               double *out_freqs,
                                               size_t out_cap,
                                               size_t *out_len) {
    size_t i;
    size_t out_bytes = 0u;
    size_t steps_bytes = 0u;
    double sa = 0.0;
    imt_error_t err;

    if (raga == NULL || out_freqs == NULL || out_len == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (step_count > 0u && steps == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (step_count > IMT_MAX_RAGA_STEPS) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    if (out_cap < step_count) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    if (!imt_checked_mul_sz(out_cap, sizeof(double), &out_bytes) ||
        !imt_checked_mul_sz(step_count, sizeof(imt_swara_step_t), &steps_bytes)) {
        return IMT_ERR_OVERFLOW;
    }
    if (imt_ranges_overlap(raga, sizeof(*raga), out_freqs, out_bytes) ||
        imt_ranges_overlap(steps, steps_bytes, out_freqs, out_bytes) ||
        imt_ranges_overlap(out_freqs, out_bytes, out_len, sizeof(size_t))) {
        return IMT_ERR_INVALID_INPUT;
    }
    err = imt_validate_sa_hz(sa_hz, &sa);
    if (err != IMT_OK) {
        return err;
    }
    /* Transactional validation before writing caller output buffer */
    for (i = 0u; i < step_count; ++i) {
        double tmp = 0.0;
        err = imt_swara_step_frequency_hz(steps[i], sa, 0, &tmp);
        if (err != IMT_OK) {
            return err;
        }
    }
    for (i = 0u; i < step_count; ++i) {
        double hz = 0.0;
        (void)imt_swara_step_frequency_hz(steps[i], sa, 0, &hz);
        out_freqs[i] = hz;
    }
    *out_len = step_count;
    return IMT_OK;
}

imt_error_t imt_raga_aroha_frequencies(const imt_raga_t *raga, double sa_hz,
                                       double *out_freqs, size_t out_cap,
                                       size_t *out_len) {
    if (raga == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    return raga_step_slice_frequencies(raga, raga->aroha, raga->aroha_len,
                                       sa_hz, out_freqs, out_cap, out_len);
}

imt_error_t imt_raga_avaroha_frequencies(const imt_raga_t *raga, double sa_hz,
                                         double *out_freqs, size_t out_cap,
                                         size_t *out_len) {
    if (raga == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    return raga_step_slice_frequencies(raga, raga->avaroha, raga->avaroha_len,
                                       sa_hz, out_freqs, out_cap, out_len);
}

/* ================================================================== */
/* 4. Tala Engine & Deterministic Tihai Solver                        */
/* ================================================================== */

imt_error_t imt_laya_default_bpm(imt_laya_t laya, double *out_bpm) {
    if (out_bpm == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    switch (laya) {
        case IMT_LAYA_VILAMBIT: *out_bpm = 45.0;  return IMT_OK;
        case IMT_LAYA_MADHYA:   *out_bpm = 100.0; return IMT_OK;
        case IMT_LAYA_DRUT:     *out_bpm = 200.0; return IMT_OK;
        default:                return IMT_ERR_INVALID_INPUT;
    }
}

imt_error_t imt_layakari_ratio(imt_layakari_t layakari, imt_rational_ratio_t *out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    switch (layakari) {
        case IMT_LAYAKARI_BARABAR: out->num = 1u; out->den = 1u; return IMT_OK;
        case IMT_LAYAKARI_DUGUN:   out->num = 2u; out->den = 1u; return IMT_OK;
        case IMT_LAYAKARI_TIGUN:   out->num = 3u; out->den = 1u; return IMT_OK;
        case IMT_LAYAKARI_CHAUGUN: out->num = 4u; out->den = 1u; return IMT_OK;
        case IMT_LAYAKARI_AADI:    out->num = 3u; out->den = 2u; return IMT_OK;
        case IMT_LAYAKARI_KUADI:   out->num = 5u; out->den = 4u; return IMT_OK;
        case IMT_LAYAKARI_BIADI:   out->num = 7u; out->den = 4u; return IMT_OK;
        default:                   return IMT_ERR_INVALID_INPUT;
    }
}

static const imt_tala_division_t TEENTAL_DIVS[] = {
    { 4u, { IMT_MARKER_SAM,   0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 4u, { IMT_MARKER_TALI,  2u }, { IMT_ANGA_VIBHAG, 0u } },
    { 4u, { IMT_MARKER_KHALI, 0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 4u, { IMT_MARKER_TALI,  3u }, { IMT_ANGA_VIBHAG, 0u } }
};
static const imt_tala_division_t EKTAAL_DIVS[] = {
    { 2u, { IMT_MARKER_SAM,   0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_KHALI, 0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_TALI,  2u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_KHALI, 0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_TALI,  3u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_TALI,  4u }, { IMT_ANGA_VIBHAG, 0u } }
};
static const imt_tala_division_t JHAPTAAL_DIVS[] = {
    { 2u, { IMT_MARKER_SAM,   0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 3u, { IMT_MARKER_TALI,  2u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_KHALI, 0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 3u, { IMT_MARKER_TALI,  3u }, { IMT_ANGA_VIBHAG, 0u } }
};
static const imt_tala_division_t RUPAK_DIVS[] = {
    { 3u, { IMT_MARKER_KHALI, 0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_TALI,  2u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_TALI,  3u }, { IMT_ANGA_VIBHAG, 0u } }
};
static const imt_tala_division_t DADRA_DIVS[] = {
    { 3u, { IMT_MARKER_SAM,   0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 3u, { IMT_MARKER_KHALI, 0u }, { IMT_ANGA_VIBHAG, 0u } }
};
static const imt_tala_division_t KEHERWA_DIVS[] = {
    { 4u, { IMT_MARKER_SAM,   0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 4u, { IMT_MARKER_KHALI, 0u }, { IMT_ANGA_VIBHAG, 0u } }
};
static const imt_tala_division_t ADA_CHAUTAAL_DIVS[] = {
    { 2u, { IMT_MARKER_SAM,   0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_TALI,  2u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_KHALI, 0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_TALI,  3u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_KHALI, 0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_TALI,  4u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_KHALI, 0u }, { IMT_ANGA_VIBHAG, 0u } }
};
static const imt_tala_division_t DHAMAR_DIVS[] = {
    { 5u, { IMT_MARKER_SAM,   0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 2u, { IMT_MARKER_TALI,  2u }, { IMT_ANGA_VIBHAG, 0u } },
    { 3u, { IMT_MARKER_KHALI, 0u }, { IMT_ANGA_VIBHAG, 0u } },
    { 4u, { IMT_MARKER_TALI,  3u }, { IMT_ANGA_VIBHAG, 0u } }
};
static const imt_tala_division_t ADI_TALA_DIVS[] = {
    { 4u, { IMT_MARKER_SAM,  0u }, { IMT_ANGA_LAGHU,  4u } },
    { 2u, { IMT_MARKER_TALI, 2u }, { IMT_ANGA_DRUTAM, 0u } },
    { 2u, { IMT_MARKER_TALI, 3u }, { IMT_ANGA_DRUTAM, 0u } }
};
static const imt_tala_division_t RUPAKA_CARNATIC_DIVS[] = {
    { 1u, { IMT_MARKER_SAM,  0u }, { IMT_ANGA_DRUTAM, 0u } },
    { 2u, { IMT_MARKER_TALI, 2u }, { IMT_ANGA_LAGHU,  4u } }
};
static const imt_tala_division_t MISRA_CHAPU_DIVS[] = {
    { 3u, { IMT_MARKER_SAM,  0u }, { IMT_ANGA_CHAPU, 0u } },
    { 2u, { IMT_MARKER_TALI, 2u }, { IMT_ANGA_CHAPU, 0u } },
    { 2u, { IMT_MARKER_TALI, 3u }, { IMT_ANGA_CHAPU, 0u } }
};
static const imt_tala_division_t KHANDA_CHAPU_DIVS[] = {
    { 2u, { IMT_MARKER_SAM,  0u }, { IMT_ANGA_CHAPU, 0u } },
    { 1u, { IMT_MARKER_TALI, 2u }, { IMT_ANGA_CHAPU, 0u } },
    { 2u, { IMT_MARKER_TALI, 3u }, { IMT_ANGA_CHAPU, 0u } }
};

static const imt_tala_t g_canonical_talas[IMT_CANONICAL_TALA_COUNT] = {
    { IMT_TALA_TEENTAL,        "Teental",       16u, TEENTAL_DIVS,        ARR_LEN(TEENTAL_DIVS) },
    { IMT_TALA_EKTAAL,         "Ektaal",        12u, EKTAAL_DIVS,         ARR_LEN(EKTAAL_DIVS) },
    { IMT_TALA_JHAPTAAL,       "Jhaptaal",      10u, JHAPTAAL_DIVS,       ARR_LEN(JHAPTAAL_DIVS) },
    { IMT_TALA_RUPAK,          "Rupak",         7u,  RUPAK_DIVS,          ARR_LEN(RUPAK_DIVS) },
    { IMT_TALA_DADRA,          "Dadra",         6u,  DADRA_DIVS,          ARR_LEN(DADRA_DIVS) },
    { IMT_TALA_KEHERWA,        "Keherwa",       8u,  KEHERWA_DIVS,        ARR_LEN(KEHERWA_DIVS) },
    { IMT_TALA_ADA_CHAUTAAL,   "Ada Chautaal",  14u, ADA_CHAUTAAL_DIVS,   ARR_LEN(ADA_CHAUTAAL_DIVS) },
    { IMT_TALA_DHAMAR,         "Dhamar",        14u, DHAMAR_DIVS,         ARR_LEN(DHAMAR_DIVS) },
    { IMT_TALA_ADI_TALA,       "Adi Tala",      8u,  ADI_TALA_DIVS,       ARR_LEN(ADI_TALA_DIVS) },
    { IMT_TALA_RUPAKA_CARNATIC,"Rupaka",        3u,  RUPAKA_CARNATIC_DIVS,ARR_LEN(RUPAKA_CARNATIC_DIVS) },
    { IMT_TALA_MISRA_CHAPU,    "Misra Chapu",   7u,  MISRA_CHAPU_DIVS,    ARR_LEN(MISRA_CHAPU_DIVS) },
    { IMT_TALA_KHANDA_CHAPU,   "Khanda Chapu",  5u,  KHANDA_CHAPU_DIVS,   ARR_LEN(KHANDA_CHAPU_DIVS) }
};

imt_error_t imt_get_tala(imt_tala_id_t id, imt_tala_t *out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if ((int)id < 0 || (size_t)id >= IMT_CANONICAL_TALA_COUNT) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = g_canonical_talas[(size_t)id];
    return IMT_OK;
}

imt_error_t imt_tala_by_index(size_t idx, imt_tala_t *out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (idx >= IMT_CANONICAL_TALA_COUNT) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = g_canonical_talas[idx];
    return IMT_OK;
}

imt_error_t imt_tala_beat_markers(const imt_tala_t *tala,
                                  imt_beat_marker_t *out_markers,
                                  size_t out_cap,
                                  size_t *out_len) {
    size_t i;
    size_t sum_beats = 0u;
    size_t pos = 0u;
    size_t out_bytes = 0u;
    size_t div_bytes = 0u;

    if (tala == NULL || out_markers == NULL || out_len == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (tala->divisions_len > 0u && tala->divisions == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if ((uint64_t)tala->divisions_len > IMT_MAX_TALA_BEATS) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    for (i = 0u; i < tala->divisions_len; ++i) {
        if (!imt_checked_add_sz(sum_beats, (size_t)tala->divisions[i].beats, &sum_beats)) {
            return IMT_ERR_OVERFLOW;
        }
        if ((uint64_t)sum_beats > IMT_MAX_TALA_BEATS) {
            return IMT_ERR_CAPACITY_EXCEEDED;
        }
    }
    if (out_cap < sum_beats) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    if (!imt_checked_mul_sz(out_cap, sizeof(imt_beat_marker_t), &out_bytes) ||
        !imt_checked_mul_sz(tala->divisions_len, sizeof(imt_tala_division_t), &div_bytes)) {
        return IMT_ERR_OVERFLOW;
    }
    if (imt_ranges_overlap(tala, sizeof(*tala), out_markers, out_bytes) ||
        imt_ranges_overlap(tala->divisions, div_bytes, out_markers, out_bytes) ||
        imt_ranges_overlap(out_markers, out_bytes, out_len, sizeof(size_t))) {
        return IMT_ERR_INVALID_INPUT;
    }

    for (i = 0u; i < tala->divisions_len; ++i) {
        uint8_t b;
        for (b = 0u; b < tala->divisions[i].beats; ++b) {
            if (b == 0u) {
                out_markers[pos++] = tala->divisions[i].start_marker;
            } else {
                imt_beat_marker_t bm;
                bm.kind = IMT_MARKER_BEAT;
                bm.clap_number = 0u;
                out_markers[pos++] = bm;
            }
        }
    }
    *out_len = pos;
    return IMT_OK;
}

imt_error_t imt_tala_cycle_duration_seconds(const imt_tala_t *tala,
                                            double bpm,
                                            imt_layakari_t layakari,
                                            double *out_secs) {
    imt_rational_ratio_t lr;
    double mult;
    double secs;
    imt_error_t err;

    if (tala == NULL || out_secs == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (!imt_isfinite_d(bpm) || bpm < 10.0 || bpm > 1000.0) {
        return IMT_ERR_INVALID_INPUT;
    }
    err = imt_layakari_ratio(layakari, &lr);
    if (err != IMT_OK) {
        return err;
    }
    mult = imt_rational_to_f64(lr);
    if (!imt_isfinite_d(mult) || mult <= 0.0) {
        return IMT_ERR_INVALID_INPUT;
    }
    secs = ((double)tala->total_beats * 60.0) / (bpm * mult);
    if (!imt_isfinite_d(secs) || secs <= 0.0) {
        return IMT_ERR_OVERFLOW;
    }
    *out_secs = imt_ftz_d(secs);
    return IMT_OK;
}

imt_error_t imt_tihai_solve(uint64_t total_beats, uint64_t phrase_beats,
                            uint64_t gap_beats, imt_tihai_plan_t *out) {
    uint64_t p3 = 0u;
    uint64_t g2 = 0u;
    uint64_t total_span = 0u;
    uint64_t num_cycles = 0u;
    uint64_t cycles_spanned;
    uint64_t cycle_total = 0u;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (total_beats == 0u || total_beats > IMT_MAX_TALA_BEATS) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (phrase_beats == 0u || phrase_beats > IMT_MAX_TIHAI_BEATS) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (gap_beats > IMT_MAX_TIHAI_BEATS) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (!imt_checked_mul_u64(phrase_beats, UINT64_C(3), &p3) ||
        !imt_checked_mul_u64(gap_beats, UINT64_C(2), &g2) ||
        !imt_checked_add_u64(p3, g2, &total_span) ||
        !imt_checked_add_u64(total_span, total_beats - UINT64_C(1), &num_cycles)) {
        return IMT_ERR_OVERFLOW;
    }
    cycles_spanned = num_cycles / total_beats;
    if (!imt_checked_mul_u64(cycles_spanned, total_beats, &cycle_total)) {
        return IMT_ERR_OVERFLOW;
    }
    out->total_span = total_span;
    out->cycles_spanned = cycles_spanned;
    out->start_beat = (cycle_total - total_span) % total_beats;
    return IMT_OK;
}

struct imt_tihai_list {
    imt_tihai_candidate_t *items;
    size_t len;
    size_t cap;
};

imt_error_t imt_find_tihai_candidates(uint64_t total_beats,
                                      uint64_t max_cycles,
                                      uint64_t max_gap,
                                      int exact_sam_start_only,
                                      imt_tihai_list_t **out) {
    uint64_t prod = 0u;
    uint64_t max_span;
    uint64_t max_phrase;
    uint64_t phrase;
    imt_tihai_list_t *list = NULL;
    imt_tihai_candidate_t *items = NULL;
    size_t cap = 0u;
    size_t len = 0u;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (total_beats == 0u || total_beats > IMT_MAX_TALA_BEATS ||
        max_cycles == 0u || max_cycles > UINT64_C(64) ||
        max_gap > UINT64_C(128)) {
        return IMT_ERR_INVALID_INPUT;
    }

    if (!imt_checked_mul_u64(total_beats, max_cycles, &prod) || prod > IMT_MAX_TIHAI_BEATS) {
        max_span = IMT_MAX_TIHAI_BEATS;
    } else {
        max_span = prod;
    }
    max_phrase = max_span / UINT64_C(3);

    list = (imt_tihai_list_t *)imt_alloc_array(1u, sizeof(imt_tihai_list_t));
    if (list == NULL) {
        return IMT_ERR_ALLOC;
    }

    for (phrase = UINT64_C(1); phrase <= max_phrase; ++phrase) {
        uint64_t gap;
        for (gap = UINT64_C(0); gap <= max_gap; ++gap) {
            uint64_t span = UINT64_C(3) * phrase + UINT64_C(2) * gap;
            imt_tihai_plan_t plan;
            imt_error_t err;
            if (span > max_span) {
                break;
            }
            err = imt_tihai_solve(total_beats, phrase, gap, &plan);
            if (err != IMT_OK) {
                if (items != NULL) {
                    imt_secure_zero(items, cap * sizeof(imt_tihai_candidate_t));
                    free(items);
                }
                imt_secure_zero(list, sizeof(*list));
                free(list);
                return err;
            }
            if (exact_sam_start_only && plan.start_beat != 0u) {
                continue;
            }
            if (len >= IMT_MAX_TIHAI_RESULTS) {
                goto done;
            }
            if (len == cap) {
                size_t new_cap = (cap == 0u) ? 64u : (cap * 2u);
                imt_tihai_candidate_t *new_items;
                if (new_cap > IMT_MAX_TIHAI_RESULTS) {
                    new_cap = IMT_MAX_TIHAI_RESULTS;
                }
                new_items = (imt_tihai_candidate_t *)imt_alloc_array(
                    new_cap, sizeof(imt_tihai_candidate_t));
                if (new_items == NULL) {
                    if (items != NULL) {
                        imt_secure_zero(items, cap * sizeof(imt_tihai_candidate_t));
                        free(items);
                    }
                    imt_secure_zero(list, sizeof(*list));
                    free(list);
                    return IMT_ERR_ALLOC;
                }
                if (items != NULL && len > 0u) {
                    memcpy(new_items, items, len * sizeof(imt_tihai_candidate_t));
                    imt_secure_zero(items, cap * sizeof(imt_tihai_candidate_t));
                    free(items);
                }
                items = new_items;
                cap = new_cap;
            }
            items[len].phrase_beats = phrase;
            items[len].gap_beats = gap;
            items[len].plan = plan;
            ++len;
        }
    }

done:
    list->items = items;
    list->len = len;
    list->cap = cap;
    *out = list;
    return IMT_OK;
}

size_t imt_tihai_list_len(const imt_tihai_list_t *list) {
    if (list == NULL) {
        return 0u;
    }
    return list->len;
}

imt_error_t imt_tihai_list_get(const imt_tihai_list_t *list, size_t idx,
                               imt_tihai_candidate_t *out) {
    if (list == NULL || out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (idx >= list->len) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = list->items[idx];
    return IMT_OK;
}

void imt_tihai_list_destroy(imt_tihai_list_t **list) {
    imt_tihai_list_t *p;
    if (list == NULL || *list == NULL) {
        return;
    }
    p = *list;
    if (p->items != NULL) {
        imt_secure_zero(p->items, p->cap * sizeof(imt_tihai_candidate_t));
        free(p->items);
        p->items = NULL;
    }
    imt_secure_zero(p, sizeof(*p));
    free(p);
    *list = NULL;
}

/* ================================================================== */
/* 5. Microtonal Ornament Curves                                      */
/* ================================================================== */

struct imt_curve {
    imt_curve_point_t *points;
    size_t len;
};

imt_meend_config_t imt_meend_default_config(void) {
    imt_meend_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.start_cents = 0.0;
    cfg.end_cents = 200.0;
    cfg.duration_seconds = 0.5;
    cfg.sample_count = 32u;
    cfg.kind = IMT_MEEND_SMOOTH_COSINE;
    return cfg;
}

imt_gamaka_config_t imt_gamaka_default_config(void) {
    imt_gamaka_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.center_cents = 0.0;
    cfg.depth_cents = 100.0;
    cfg.rate_hz = 6.0;
    cfg.duration_seconds = 0.5;
    cfg.sample_count = 32u;
    return cfg;
}

imt_andolan_config_t imt_andolan_default_config(void) {
    imt_andolan_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.center_cents = 0.0;
    cfg.depth_cents = 40.0;
    cfg.rate_hz = 2.0;
    cfg.duration_seconds = 0.5;
    cfg.sample_count = 32u;
    return cfg;
}

imt_kan_swar_config_t imt_kan_swar_default_config(void) {
    imt_kan_swar_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.grace_cents = 200.0;
    cfg.main_cents = 0.0;
    cfg.grace_fraction = 0.2;
    cfg.duration_seconds = 0.4;
    cfg.sample_count = 32u;
    return cfg;
}

static imt_error_t validate_curve_common(double duration_seconds, size_t sample_count) {
    if (!imt_isfinite_d(duration_seconds) ||
        duration_seconds < IMT_SUBNORMAL_THRESHOLD ||
        duration_seconds > IMT_MAX_ORNAMENT_DURATION_SECONDS) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (sample_count == 0u) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (sample_count > IMT_MAX_CURVE_POINTS) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    return IMT_OK;
}

static imt_error_t validate_ornament_cents(double cents, double *out) {
    if (!imt_isfinite_d(cents) || imt_abs_d(cents) > IMT_MAX_ORNAMENT_CENTS) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = imt_ftz_d(cents);
    return IMT_OK;
}

static double normalized_phase(size_t idx, size_t sample_count) {
    if (sample_count <= 1u) {
        return 0.0;
    }
    return (double)idx / (double)(sample_count - 1u);
}

static uint8_t unit_to_midi7(double v) {
    double clamped = imt_clamp_d(v, 0.0, 1.0);
    double r = imt_round_d(clamped * 127.0);
    if (r < 0.0) {
        return 0u;
    }
    if (r > 127.0) {
        return 127u;
    }
    return (uint8_t)r;
}

static imt_error_t alloc_curve(size_t sample_count, imt_curve_t **out) {
    imt_curve_t *c = (imt_curve_t *)imt_alloc_array(1u, sizeof(imt_curve_t));
    if (c == NULL) {
        return IMT_ERR_ALLOC;
    }
    c->points = (imt_curve_point_t *)imt_alloc_array(sample_count, sizeof(imt_curve_point_t));
    if (c->points == NULL) {
        imt_secure_zero(c, sizeof(*c));
        free(c);
        return IMT_ERR_ALLOC;
    }
    c->len = sample_count;
    *out = c;
    return IMT_OK;
}

imt_error_t imt_generate_meend_curve(double start_cents, double end_cents,
                                     double duration_seconds, size_t sample_count,
                                     imt_meend_kind_t kind, imt_curve_t **out) {
    double sc = 0.0;
    double ec = 0.0;
    imt_curve_t *c = NULL;
    size_t i;
    imt_error_t err;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if ((int)kind < 0 || (int)kind > (int)IMT_MEEND_EASED_QUADRATIC) {
        return IMT_ERR_INVALID_INPUT;
    }
    err = validate_ornament_cents(start_cents, &sc);
    if (err != IMT_OK) {
        return err;
    }
    err = validate_ornament_cents(end_cents, &ec);
    if (err != IMT_OK) {
        return err;
    }
    err = validate_curve_common(duration_seconds, sample_count);
    if (err != IMT_OK) {
        return err;
    }

    err = alloc_curve(sample_count, &c);
    if (err != IMT_OK) {
        return err;
    }

    for (i = 0u; i < sample_count; ++i) {
        double u = normalized_phase(i, sample_count);
        double alpha;
        double pitch;
        if (kind == IMT_MEEND_LINEAR) {
            alpha = u;
        } else if (kind == IMT_MEEND_SMOOTH_COSINE) {
            alpha = 0.5 * (1.0 - imt_cos(IMT_PI * u));
        } else {
            alpha = u * u;
        }
        pitch = imt_clamp_d(sc + (ec - sc) * alpha,
                            -IMT_MAX_ORNAMENT_CENTS, IMT_MAX_ORNAMENT_CENTS);
        c->points[i].time_seconds = imt_ftz_d(u * duration_seconds);
        c->points[i].pitch_cents = imt_ftz_d(pitch);
        c->points[i].timbre_cc74 = unit_to_midi7(0.25 + 0.5 * alpha);
        c->points[i].pressure = unit_to_midi7(0.5 + 0.35 * imt_sin(IMT_PI * u));
    }
    *out = c;
    return IMT_OK;
}

imt_error_t imt_generate_meend_curve_from_config(const imt_meend_config_t *cfg,
                                                 imt_curve_t **out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cfg == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    return imt_generate_meend_curve(cfg->start_cents, cfg->end_cents,
                                    cfg->duration_seconds, cfg->sample_count,
                                    cfg->kind, out);
}

imt_error_t imt_generate_gamaka_curve(double center_cents, double depth_cents,
                                      double rate_hz, double duration_seconds,
                                      size_t sample_count, imt_curve_t **out) {
    double cc = 0.0;
    double dc;
    double rhz;
    imt_curve_t *c = NULL;
    size_t i;
    imt_error_t err;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = validate_ornament_cents(center_cents, &cc);
    if (err != IMT_OK) {
        return err;
    }
    if (!imt_isfinite_d(depth_cents) || depth_cents < 0.0 || depth_cents > 1200.0) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (!imt_isfinite_d(rate_hz) || rate_hz < 0.0 || rate_hz > IMT_MAX_MODULATION_RATE_HZ) {
        return IMT_ERR_INVALID_INPUT;
    }
    err = validate_curve_common(duration_seconds, sample_count);
    if (err != IMT_OK) {
        return err;
    }

    dc = imt_ftz_d(depth_cents);
    rhz = imt_ftz_d(rate_hz);

    err = alloc_curve(sample_count, &c);
    if (err != IMT_OK) {
        return err;
    }

    for (i = 0u; i < sample_count; ++i) {
        double u = normalized_phase(i, sample_count);
        double t = u * duration_seconds;
        double env = imt_sin(IMT_PI * u);
        double lfo = imt_sin(IMT_TWO_PI * rhz * t);
        double pitch = imt_clamp_d(cc + dc * env * lfo,
                                   -IMT_MAX_ORNAMENT_CENTS, IMT_MAX_ORNAMENT_CENTS);
        c->points[i].time_seconds = imt_ftz_d(t);
        c->points[i].pitch_cents = imt_ftz_d(pitch);
        c->points[i].timbre_cc74 = unit_to_midi7(0.5 + 0.35 * lfo);
        c->points[i].pressure = unit_to_midi7(0.45 + 0.45 * env);
    }
    *out = c;
    return IMT_OK;
}

imt_error_t imt_generate_gamaka_curve_from_config(const imt_gamaka_config_t *cfg,
                                                  imt_curve_t **out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cfg == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    return imt_generate_gamaka_curve(cfg->center_cents, cfg->depth_cents,
                                     cfg->rate_hz, cfg->duration_seconds,
                                     cfg->sample_count, out);
}

imt_error_t imt_generate_andolan_curve(double center_cents, double depth_cents,
                                       double rate_hz, double duration_seconds,
                                       size_t sample_count, imt_curve_t **out) {
    double cc = 0.0;
    double dc;
    double rhz;
    imt_curve_t *c = NULL;
    size_t i;
    imt_error_t err;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = validate_ornament_cents(center_cents, &cc);
    if (err != IMT_OK) {
        return err;
    }
    if (!imt_isfinite_d(depth_cents) || depth_cents < 0.0 || depth_cents > 200.0) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (!imt_isfinite_d(rate_hz) || rate_hz < 0.0 || rate_hz > 10.0) {
        return IMT_ERR_INVALID_INPUT;
    }
    err = validate_curve_common(duration_seconds, sample_count);
    if (err != IMT_OK) {
        return err;
    }

    dc = imt_ftz_d(depth_cents);
    rhz = imt_ftz_d(rate_hz);

    err = alloc_curve(sample_count, &c);
    if (err != IMT_OK) {
        return err;
    }

    for (i = 0u; i < sample_count; ++i) {
        double u = normalized_phase(i, sample_count);
        double t = u * duration_seconds;
        double wave = 0.5 * (1.0 - imt_cos(IMT_TWO_PI * rhz * t));
        double pitch = imt_clamp_d(cc + dc * wave,
                                   -IMT_MAX_ORNAMENT_CENTS, IMT_MAX_ORNAMENT_CENTS);
        c->points[i].time_seconds = imt_ftz_d(t);
        c->points[i].pitch_cents = imt_ftz_d(pitch);
        c->points[i].timbre_cc74 = unit_to_midi7(0.4 + 0.3 * wave);
        c->points[i].pressure = unit_to_midi7(0.55 + 0.25 * wave);
    }
    *out = c;
    return IMT_OK;
}

imt_error_t imt_generate_andolan_curve_from_config(const imt_andolan_config_t *cfg,
                                                   imt_curve_t **out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cfg == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    return imt_generate_andolan_curve(cfg->center_cents, cfg->depth_cents,
                                      cfg->rate_hz, cfg->duration_seconds,
                                      cfg->sample_count, out);
}

imt_error_t imt_generate_kan_swar_curve(double grace_cents, double main_cents,
                                        double grace_fraction, double duration_seconds,
                                        size_t sample_count, imt_curve_t **out) {
    double gc = 0.0;
    double mc = 0.0;
    imt_curve_t *c = NULL;
    size_t i;
    imt_error_t err;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = validate_ornament_cents(grace_cents, &gc);
    if (err != IMT_OK) {
        return err;
    }
    err = validate_ornament_cents(main_cents, &mc);
    if (err != IMT_OK) {
        return err;
    }
    if (!imt_isfinite_d(grace_fraction) || grace_fraction < 0.01 || grace_fraction > 0.5) {
        return IMT_ERR_INVALID_INPUT;
    }
    err = validate_curve_common(duration_seconds, sample_count);
    if (err != IMT_OK) {
        return err;
    }

    err = alloc_curve(sample_count, &c);
    if (err != IMT_OK) {
        return err;
    }

    for (i = 0u; i < sample_count; ++i) {
        double u = normalized_phase(i, sample_count);
        double pitch;
        if (u < grace_fraction) {
            double local = u / grace_fraction;
            double blend = 0.5 * (1.0 - imt_cos(IMT_PI * local));
            pitch = imt_clamp_d(gc + (mc - gc) * blend,
                                -IMT_MAX_ORNAMENT_CENTS, IMT_MAX_ORNAMENT_CENTS);
        } else {
            pitch = imt_clamp_d(mc, -IMT_MAX_ORNAMENT_CENTS, IMT_MAX_ORNAMENT_CENTS);
        }
        c->points[i].time_seconds = imt_ftz_d(u * duration_seconds);
        c->points[i].pitch_cents = imt_ftz_d(pitch);
        c->points[i].pressure = (u < grace_fraction) ? 96u : 72u;
        c->points[i].timbre_cc74 = (u < grace_fraction) ? 90u : 64u;
    }
    *out = c;
    return IMT_OK;
}

imt_error_t imt_generate_kan_swar_curve_from_config(const imt_kan_swar_config_t *cfg,
                                                    imt_curve_t **out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cfg == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    return imt_generate_kan_swar_curve(cfg->grace_cents, cfg->main_cents,
                                       cfg->grace_fraction, cfg->duration_seconds,
                                       cfg->sample_count, out);
}

imt_error_t imt_curve_clone(const imt_curve_t *src, imt_curve_t **out) {
    imt_curve_t *copy = NULL;
    imt_error_t err;
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (src->len == 0u || src->points == NULL) {
        return IMT_ERR_INVALID_INPUT;
    }
    err = alloc_curve(src->len, &copy);
    if (err != IMT_OK) {
        return err;
    }
    memcpy(copy->points, src->points, src->len * sizeof(imt_curve_point_t));
    *out = copy;
    return IMT_OK;
}

int imt_curve_equals(const imt_curve_t *a, const imt_curve_t *b) {
    size_t i;
    if (a == b) {
        return 1;
    }
    if (a == NULL || b == NULL || a->len != b->len) {
        return 0;
    }
    for (i = 0u; i < a->len; ++i) {
        if (a->points[i].time_seconds != b->points[i].time_seconds ||
            a->points[i].pitch_cents != b->points[i].pitch_cents ||
            a->points[i].timbre_cc74 != b->points[i].timbre_cc74 ||
            a->points[i].pressure != b->points[i].pressure) {
            return 0;
        }
    }
    return 1;
}

void imt_curve_destroy(imt_curve_t **curve) {
    imt_curve_t *c;
    if (curve == NULL || *curve == NULL) {
        return;
    }
    c = *curve;
    if (c->points != NULL) {
        imt_secure_zero(c->points, c->len * sizeof(imt_curve_point_t));
        free(c->points);
        c->points = NULL;
    }
    imt_secure_zero(c, sizeof(*c));
    free(c);
    *curve = NULL;
}

size_t imt_curve_len(const imt_curve_t *curve) {
    if (curve == NULL) {
        return 0u;
    }
    return curve->len;
}

imt_error_t imt_curve_get(const imt_curve_t *curve, size_t idx, imt_curve_point_t *out) {
    if (curve == NULL || out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (idx >= curve->len) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = curve->points[idx];
    return IMT_OK;
}

const imt_curve_point_t *imt_curve_data(const imt_curve_t *curve) {
    if (curve == NULL) {
        return NULL;
    }
    return curve->points;
}

/* ================================================================== */
/* 6. Self-Contained MIDI 1.0 / MPE Exporter                          */
/* ================================================================== */

struct imt_mpe_stream {
    imt_mpe_event_t *events;
    size_t len;
};

struct imt_midi_bytes {
    uint8_t *bytes;
    size_t len;
};

imt_mpe_export_config_t imt_mpe_export_default_config(void) {
    imt_mpe_export_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.member_channel = 1u;
    cfg.base_midi_note = 60u;
    cfg.velocity = 100u;
    cfg.bend_range_semitones = IMT_DEFAULT_MPE_BEND_RANGE_ST;
    return cfg;
}

imt_error_t imt_mpe_pitch_bend_14bit(int64_t cents, uint8_t bend_range_semitones,
                                     uint16_t *out) {
    int64_t max_cents;
    int64_t delta;
    int64_t raw;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (bend_range_semitones == 0u || bend_range_semitones > IMT_MAX_MPE_BEND_RANGE_ST) {
        return IMT_ERR_INVALID_INPUT;
    }
    max_cents = (int64_t)bend_range_semitones * INT64_C(100);
    if (cents < -max_cents || cents > max_cents) {
        return IMT_ERR_INVALID_INPUT;
    }
    delta = (cents * INT64_C(8192)) / max_cents;
    raw = INT64_C(8192) + delta;
    if (raw < 0) {
        raw = 0;
    } else if (raw > (int64_t)IMT_MIDI_PITCH_BEND_MAX) {
        raw = (int64_t)IMT_MIDI_PITCH_BEND_MAX;
    }
    *out = (uint16_t)raw;
    return IMT_OK;
}

imt_error_t imt_mpe_pitch_bend_14bit_record(int64_t cents, uint8_t bend_range_semitones,
                                            imt_pitch_bend14_t *out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    return imt_mpe_pitch_bend_14bit(cents, bend_range_semitones, &out->value);
}

imt_error_t imt_mpe_pitch_bend_14bit_f64(double cents, uint8_t bend_range_semitones,
                                         uint16_t *out) {
    double max_cents;
    double clean_cents;
    double scaled;
    double clamped;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (!imt_isfinite_d(cents)) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (bend_range_semitones == 0u || bend_range_semitones > IMT_MAX_MPE_BEND_RANGE_ST) {
        return IMT_ERR_INVALID_INPUT;
    }
    max_cents = (double)bend_range_semitones * 100.0;
    if (imt_abs_d(cents) > max_cents) {
        return IMT_ERR_INVALID_INPUT;
    }
    clean_cents = imt_ftz_d(cents);
    scaled = 8192.0 + (clean_cents / max_cents) * 8192.0;
    clamped = imt_clamp_d(imt_round_d(scaled), 0.0, (double)IMT_MIDI_PITCH_BEND_MAX);
    *out = (uint16_t)clamped;
    return IMT_OK;
}

static imt_error_t alloc_mpe_stream(size_t count, imt_mpe_stream_t **out) {
    imt_mpe_stream_t *s = (imt_mpe_stream_t *)imt_alloc_array(1u, sizeof(imt_mpe_stream_t));
    if (s == NULL) {
        return IMT_ERR_ALLOC;
    }
    s->events = (imt_mpe_event_t *)imt_alloc_array(count, sizeof(imt_mpe_event_t));
    if (s->events == NULL) {
        imt_secure_zero(s, sizeof(*s));
        free(s);
        return IMT_ERR_ALLOC;
    }
    s->len = count;
    *out = s;
    return IMT_OK;
}

imt_error_t imt_configure_lower_zone(uint8_t member_channels,
                                     uint8_t bend_range_semitones,
                                     imt_mpe_stream_t **out) {
    size_t count;
    imt_mpe_stream_t *s = NULL;
    uint8_t ch;
    size_t pos = 0u;
    imt_error_t err;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (member_channels == 0u || member_channels > 15u) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (bend_range_semitones == 0u || bend_range_semitones > IMT_MAX_MPE_BEND_RANGE_ST) {
        return IMT_ERR_INVALID_INPUT;
    }

    count = 2u + (size_t)member_channels;
    err = alloc_mpe_stream(count, &s);
    if (err != IMT_OK) {
        return err;
    }

    s->events[pos].kind = IMT_MPE_CONFIGURATION;
    s->events[pos].channel = 0u;
    s->events[pos].data1 = member_channels;
    ++pos;

    s->events[pos].kind = IMT_MPE_RPN_PITCH_BEND_RNG;
    s->events[pos].channel = 0u;
    s->events[pos].data1 = 2u;
    s->events[pos].data2 = 0u;
    ++pos;

    for (ch = 1u; ch <= member_channels; ++ch) {
        s->events[pos].kind = IMT_MPE_RPN_PITCH_BEND_RNG;
        s->events[pos].channel = ch;
        s->events[pos].data1 = bend_range_semitones;
        s->events[pos].data2 = 0u;
        ++pos;
    }
    *out = s;
    return IMT_OK;
}

imt_error_t imt_export_ornament_note(uint8_t member_channel,
                                     uint8_t base_midi_note,
                                     uint8_t velocity,
                                     const imt_curve_point_t *curve,
                                     size_t curve_len,
                                     uint8_t bend_range_semitones,
                                     imt_mpe_stream_t **out) {
    size_t mul_events = 0u;
    size_t total_events = 0u;
    uint16_t first_bend = 0u;
    size_t i;
    size_t pos = 0u;
    imt_mpe_stream_t *s = NULL;
    imt_error_t err;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (curve == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (member_channel == 0u || member_channel > 15u ||
        base_midi_note > 127u || velocity > 127u || curve_len == 0u) {
        return IMT_ERR_INVALID_INPUT;
    }
    if (!imt_checked_mul_sz(curve_len, 3u, &mul_events) ||
        !imt_checked_add_sz(mul_events, 3u, &total_events)) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    /* Note: Rust estimates curve_len * 3 + 2 for capacity check (plus initial bend + NoteOn + NoteOff = 3 + 3*N). */
    if ((mul_events + 2u) > IMT_MAX_MPE_EVENTS || total_events > IMT_MAX_MPE_EVENTS + 1u) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    /* Pre-flight validate every curve point before allocating */
    err = imt_mpe_pitch_bend_14bit_f64(curve[0].pitch_cents, bend_range_semitones, &first_bend);
    if (err != IMT_OK) {
        return err;
    }
    for (i = 0u; i < curve_len; ++i) {
        uint16_t tmp_bend = 0u;
        err = imt_mpe_pitch_bend_14bit_f64(curve[i].pitch_cents, bend_range_semitones, &tmp_bend);
        if (err != IMT_OK) {
            return err;
        }
        if (curve[i].timbre_cc74 > 127u || curve[i].pressure > 127u) {
            return IMT_ERR_INVALID_INPUT;
        }
    }

    err = alloc_mpe_stream(total_events, &s);
    if (err != IMT_OK) {
        return err;
    }

    s->events[pos].kind = IMT_MPE_PITCH_BEND;
    s->events[pos].channel = member_channel;
    s->events[pos].value_14bit = first_bend;
    ++pos;

    s->events[pos].kind = IMT_MPE_NOTE_ON;
    s->events[pos].channel = member_channel;
    s->events[pos].data1 = base_midi_note;
    s->events[pos].data2 = velocity;
    ++pos;

    for (i = 0u; i < curve_len; ++i) {
        uint16_t bend = 0u;
        (void)imt_mpe_pitch_bend_14bit_f64(curve[i].pitch_cents, bend_range_semitones, &bend);

        s->events[pos].kind = IMT_MPE_PITCH_BEND;
        s->events[pos].channel = member_channel;
        s->events[pos].value_14bit = bend;
        ++pos;

        s->events[pos].kind = IMT_MPE_SLIDE_CC74;
        s->events[pos].channel = member_channel;
        s->events[pos].data1 = curve[i].timbre_cc74;
        ++pos;

        s->events[pos].kind = IMT_MPE_CHANNEL_PRESSURE;
        s->events[pos].channel = member_channel;
        s->events[pos].data1 = curve[i].pressure;
        ++pos;
    }

    s->events[pos].kind = IMT_MPE_NOTE_OFF;
    s->events[pos].channel = member_channel;
    s->events[pos].data1 = base_midi_note;
    s->events[pos].data2 = 0u;
    ++pos;

    *out = s;
    return IMT_OK;
}

imt_error_t imt_export_ornament_note_from_config(const imt_mpe_export_config_t *cfg,
                                                 const imt_curve_t *curve,
                                                 imt_mpe_stream_t **out) {
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cfg == NULL || curve == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    return imt_export_ornament_note(cfg->member_channel, cfg->base_midi_note,
                                    cfg->velocity, curve->points, curve->len,
                                    cfg->bend_range_semitones, out);
}

imt_error_t imt_mpe_stream_clone(const imt_mpe_stream_t *src, imt_mpe_stream_t **out) {
    imt_mpe_stream_t *copy = NULL;
    imt_error_t err;
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL || src->len == 0u || src->events == NULL) {
        return src == NULL ? IMT_ERR_NULL_POINTER : IMT_ERR_INVALID_INPUT;
    }
    err = alloc_mpe_stream(src->len, &copy);
    if (err != IMT_OK) {
        return err;
    }
    memcpy(copy->events, src->events, src->len * sizeof(imt_mpe_event_t));
    *out = copy;
    return IMT_OK;
}

int imt_mpe_stream_equals(const imt_mpe_stream_t *a, const imt_mpe_stream_t *b) {
    size_t i;
    if (a == b) {
        return 1;
    }
    if (a == NULL || b == NULL || a->len != b->len) {
        return 0;
    }
    for (i = 0u; i < a->len; ++i) {
        if (a->events[i].kind != b->events[i].kind ||
            a->events[i].channel != b->events[i].channel ||
            a->events[i].data1 != b->events[i].data1 ||
            a->events[i].data2 != b->events[i].data2 ||
            a->events[i].value_14bit != b->events[i].value_14bit) {
            return 0;
        }
    }
    return 1;
}

void imt_mpe_stream_destroy(imt_mpe_stream_t **stream) {
    imt_mpe_stream_t *s;
    if (stream == NULL || *stream == NULL) {
        return;
    }
    s = *stream;
    if (s->events != NULL) {
        imt_secure_zero(s->events, s->len * sizeof(imt_mpe_event_t));
        free(s->events);
        s->events = NULL;
    }
    imt_secure_zero(s, sizeof(*s));
    free(s);
    *stream = NULL;
}

size_t imt_mpe_stream_len(const imt_mpe_stream_t *stream) {
    if (stream == NULL) {
        return 0u;
    }
    return stream->len;
}

imt_error_t imt_mpe_stream_get(const imt_mpe_stream_t *stream, size_t idx,
                               imt_mpe_event_t *out) {
    if (stream == NULL || out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (idx >= stream->len) {
        return IMT_ERR_INVALID_INPUT;
    }
    *out = stream->events[idx];
    return IMT_OK;
}

const imt_mpe_event_t *imt_mpe_stream_data(const imt_mpe_stream_t *stream) {
    if (stream == NULL) {
        return NULL;
    }
    return stream->events;
}

static imt_error_t validate_and_measure_mpe_events(const imt_mpe_event_t *events,
                                                   size_t event_count,
                                                   size_t *out_byte_len) {
    size_t total = 0u;
    size_t i;

    if (event_count > IMT_MAX_MPE_EVENTS) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    if (event_count > 0u && events == NULL) {
        return IMT_ERR_NULL_POINTER;
    }

    for (i = 0u; i < event_count; ++i) {
        const imt_mpe_event_t ev = events[i];
        size_t ev_bytes = 0u;
        switch (ev.kind) {
            case IMT_MPE_CONFIGURATION:
                if (ev.channel != 0u && ev.channel != 15u) {
                    return IMT_ERR_INVALID_INPUT;
                }
                if (ev.data1 > 15u) {
                    return IMT_ERR_INVALID_INPUT;
                }
                ev_bytes = 9u;
                break;
            case IMT_MPE_RPN_PITCH_BEND_RNG:
                if (ev.channel > 15u || ev.data1 > 127u || ev.data2 > 127u) {
                    return IMT_ERR_INVALID_INPUT;
                }
                ev_bytes = 12u;
                break;
            case IMT_MPE_NOTE_ON:
            case IMT_MPE_NOTE_OFF:
                if (ev.channel > 15u || ev.data1 > 127u || ev.data2 > 127u) {
                    return IMT_ERR_INVALID_INPUT;
                }
                ev_bytes = 3u;
                break;
            case IMT_MPE_PITCH_BEND:
                if (ev.channel > 15u || ev.value_14bit > IMT_MIDI_PITCH_BEND_MAX) {
                    return IMT_ERR_INVALID_INPUT;
                }
                ev_bytes = 3u;
                break;
            case IMT_MPE_SLIDE_CC74:
                if (ev.channel > 15u || ev.data1 > 127u) {
                    return IMT_ERR_INVALID_INPUT;
                }
                ev_bytes = 3u;
                break;
            case IMT_MPE_CHANNEL_PRESSURE:
                if (ev.channel > 15u || ev.data1 > 127u) {
                    return IMT_ERR_INVALID_INPUT;
                }
                ev_bytes = 2u;
                break;
            default:
                return IMT_ERR_INVALID_INPUT;
        }
        if (!imt_checked_add_sz(total, ev_bytes, &total) || total > IMT_MAX_MPE_BYTES) {
            return IMT_ERR_CAPACITY_EXCEEDED;
        }
    }
    *out_byte_len = total;
    return IMT_OK;
}

static void write_validated_mpe_events(const imt_mpe_event_t *events,
                                       size_t event_count,
                                       uint8_t *dst) {
    size_t pos = 0u;
    size_t i;
    for (i = 0u; i < event_count; ++i) {
        const imt_mpe_event_t ev = events[i];
        uint8_t ch = ev.channel;
        switch (ev.kind) {
            case IMT_MPE_CONFIGURATION:
                dst[pos++] = (uint8_t)(0xB0u | (unsigned int)ch);
                dst[pos++] = 101u;
                dst[pos++] = 0u;
                dst[pos++] = (uint8_t)(0xB0u | (unsigned int)ch);
                dst[pos++] = 100u;
                dst[pos++] = 6u;
                dst[pos++] = (uint8_t)(0xB0u | (unsigned int)ch);
                dst[pos++] = 6u;
                dst[pos++] = ev.data1;
                break;
            case IMT_MPE_RPN_PITCH_BEND_RNG:
                dst[pos++] = (uint8_t)(0xB0u | (unsigned int)ch);
                dst[pos++] = 101u;
                dst[pos++] = 0u;
                dst[pos++] = (uint8_t)(0xB0u | (unsigned int)ch);
                dst[pos++] = 100u;
                dst[pos++] = 0u;
                dst[pos++] = (uint8_t)(0xB0u | (unsigned int)ch);
                dst[pos++] = 6u;
                dst[pos++] = ev.data1;
                dst[pos++] = (uint8_t)(0xB0u | (unsigned int)ch);
                dst[pos++] = 38u;
                dst[pos++] = ev.data2;
                break;
            case IMT_MPE_NOTE_ON:
                dst[pos++] = (uint8_t)(0x90u | (unsigned int)ch);
                dst[pos++] = ev.data1;
                dst[pos++] = ev.data2;
                break;
            case IMT_MPE_NOTE_OFF:
                dst[pos++] = (uint8_t)(0x80u | (unsigned int)ch);
                dst[pos++] = ev.data1;
                dst[pos++] = ev.data2;
                break;
            case IMT_MPE_PITCH_BEND:
                dst[pos++] = (uint8_t)(0xE0u | (unsigned int)ch);
                dst[pos++] = (uint8_t)(ev.value_14bit & (uint16_t)0x7Fu);
                dst[pos++] = (uint8_t)((ev.value_14bit >> 7u) & (uint16_t)0x7Fu);
                break;
            case IMT_MPE_SLIDE_CC74:
                dst[pos++] = (uint8_t)(0xB0u | (unsigned int)ch);
                dst[pos++] = 74u;
                dst[pos++] = ev.data1;
                break;
            case IMT_MPE_CHANNEL_PRESSURE:
                dst[pos++] = (uint8_t)(0xD0u | (unsigned int)ch);
                dst[pos++] = ev.data1;
                break;
            default:
                break;
        }
    }
}

imt_error_t imt_encode_midi_messages(const imt_mpe_event_t *events,
                                     size_t event_count,
                                     imt_midi_bytes_t **out) {
    size_t byte_len = 0u;
    imt_midi_bytes_t *buf = NULL;
    imt_error_t err;

    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = validate_and_measure_mpe_events(events, event_count, &byte_len);
    if (err != IMT_OK) {
        return err;
    }

    buf = (imt_midi_bytes_t *)imt_alloc_array(1u, sizeof(imt_midi_bytes_t));
    if (buf == NULL) {
        return IMT_ERR_ALLOC;
    }
    if (byte_len > 0u) {
        buf->bytes = (uint8_t *)imt_alloc_array(byte_len, 1u);
        if (buf->bytes == NULL) {
            imt_secure_zero(buf, sizeof(*buf));
            free(buf);
            return IMT_ERR_ALLOC;
        }
        write_validated_mpe_events(events, event_count, buf->bytes);
    }
    buf->len = byte_len;
    *out = buf;
    return IMT_OK;
}

imt_error_t imt_encode_midi_messages_into(const imt_mpe_event_t *events,
                                          size_t event_count,
                                          uint8_t *out_bytes,
                                          size_t out_cap,
                                          size_t *out_len) {
    size_t byte_len = 0u;
    size_t events_bytes = 0u;
    imt_error_t err;

    if (out_len == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (event_count > 0u && events == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (out_cap > 0u && out_bytes == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    if (event_count > IMT_MAX_MPE_EVENTS) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    if (!imt_checked_mul_sz(event_count, sizeof(imt_mpe_event_t), &events_bytes)) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    if (imt_ranges_overlap(events, events_bytes, out_bytes, out_cap) ||
        imt_ranges_overlap(out_bytes, out_cap, out_len, sizeof(size_t))) {
        return IMT_ERR_INVALID_INPUT;
    }

    err = validate_and_measure_mpe_events(events, event_count, &byte_len);
    if (err != IMT_OK) {
        return err;
    }
    if (out_cap < byte_len) {
        return IMT_ERR_CAPACITY_EXCEEDED;
    }
    if (byte_len > 0u) {
        write_validated_mpe_events(events, event_count, out_bytes);
    }
    *out_len = byte_len;
    return IMT_OK;
}

imt_error_t imt_midi_bytes_clone(const imt_midi_bytes_t *src, imt_midi_bytes_t **out) {
    imt_midi_bytes_t *copy = NULL;
    if (out == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IMT_ERR_NULL_POINTER;
    }
    copy = (imt_midi_bytes_t *)imt_alloc_array(1u, sizeof(imt_midi_bytes_t));
    if (copy == NULL) {
        return IMT_ERR_ALLOC;
    }
    if (src->len > 0u && src->bytes != NULL) {
        copy->bytes = (uint8_t *)imt_alloc_array(src->len, 1u);
        if (copy->bytes == NULL) {
            imt_secure_zero(copy, sizeof(*copy));
            free(copy);
            return IMT_ERR_ALLOC;
        }
        memcpy(copy->bytes, src->bytes, src->len);
    }
    copy->len = src->len;
    *out = copy;
    return IMT_OK;
}

int imt_midi_bytes_equals(const imt_midi_bytes_t *a, const imt_midi_bytes_t *b) {
    if (a == b) {
        return 1;
    }
    if (a == NULL || b == NULL || a->len != b->len) {
        return 0;
    }
    if (a->len > 0u && memcmp(a->bytes, b->bytes, a->len) != 0) {
        return 0;
    }
    return 1;
}

void imt_midi_bytes_destroy(imt_midi_bytes_t **buf) {
    imt_midi_bytes_t *b;
    if (buf == NULL || *buf == NULL) {
        return;
    }
    b = *buf;
    if (b->bytes != NULL) {
        imt_secure_zero(b->bytes, b->len);
        free(b->bytes);
        b->bytes = NULL;
    }
    imt_secure_zero(b, sizeof(*b));
    free(b);
    *buf = NULL;
}

size_t imt_midi_bytes_len(const imt_midi_bytes_t *buf) {
    if (buf == NULL) {
        return 0u;
    }
    return buf->len;
}

const uint8_t *imt_midi_bytes_data(const imt_midi_bytes_t *buf) {
    if (buf == NULL) {
        return NULL;
    }
    return buf->bytes;
}
