/*
 * indian_music_theory_test.c - unit, invariant, Warrant, hostile-input
 * (CWE-20/119/125/190/369/400/401/415/416/476/674/681/787/908/1333),
 * exact-length heap boundary, and SplitMix64 PBT tests for c/indian-music-theory.
 */
#include "indian_music_theory.h"
#include "iso_test.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Pure ISO C17 Test Helpers (No <math.h>, Small Stack Frames)        */
/* ================================================================== */

static double td_abs(double x) {
    return x < 0.0 ? -x : x;
}

static uint64_t dbl_to_bits(double x) {
    uint64_t u = 0u;
    memcpy(&u, &x, sizeof(u));
    return u;
}

static uint32_t f32_to_bits(float x) {
    uint32_t u = 0u;
    memcpy(&u, &x, sizeof(u));
    return u;
}

static int td_isfinite(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static double make_nan(void) {
    uint64_t u = UINT64_C(0x7FF8000000000000);
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static double make_inf(void) {
    uint64_t u = UINT64_C(0x7FF0000000000000);
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static double make_neg_inf(void) {
    uint64_t u = UINT64_C(0xFFF0000000000000);
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static double make_neg_zero(void) {
    uint64_t u = UINT64_C(0x8000000000000000);
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static double make_subnormal(void) {
    uint64_t u = UINT64_C(0x0000000000000001);
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static void check_hygienic(double v) {
    ISO_CHECK(td_isfinite(v));
    ISO_CHECK(v == 0.0 || td_abs(v) >= IMT_SUBNORMAL_THRESHOLD);
    ISO_CHECK(dbl_to_bits(v) != dbl_to_bits(-0.0));
}

typedef struct {
    uint64_t state;
} splitmix64_t;

static uint64_t splitmix_next(splitmix64_t *rng) {
    uint64_t z;
    rng->state += UINT64_C(0x9E3779B97F4A7C15);
    z = rng->state;
    z = (z ^ (z >> 30u)) * UINT64_C(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27u)) * UINT64_C(0x94D049BB133111EB);
    return z ^ (z >> 31u);
}

/* ================================================================== */
/* 1. Shruti & Rational Arithmetic Tests                              */
/* ================================================================== */

static void test_shruti_and_rational(void) {
    imt_shruti_info_t prev = { 0u, "", "", { 1u, 1u } };
    imt_shruti_info_t cur;
    imt_rational_ratio_t g;
    imt_rational_ratio_t p;
    imt_rational_ratio_t n;
    imt_rational_ratio_t unreduced;
    imt_rational_ratio_t folded;
    imt_rational_ratio_t div_res;
    double hz = 0.0;
    size_t i;

    for (i = 0u; i < IMT_SHRUTI_COUNT; ++i) {
        ISO_CHECK_EQ_INT(imt_shruti_info((uint8_t)i, &cur), IMT_OK);
        ISO_CHECK_EQ_UINT(cur.index, i);
        ISO_CHECK_EQ_UINT(imt_gcd_u64(cur.ratio.num, cur.ratio.den), 1u);
        ISO_CHECK(cur.ratio.num >= cur.ratio.den);
        ISO_CHECK(cur.ratio.num < 2u * cur.ratio.den);
        if (i > 0u) {
            ISO_CHECK(imt_rational_cmp(prev.ratio, cur.ratio) < 0);
        }
        prev = cur;
    }

    /* Warrant known examples */
    ISO_CHECK_EQ_INT(imt_shruti_ratio(0u, &n), IMT_OK);
    ISO_CHECK(n.num == 1u && n.den == 1u);
    ISO_CHECK_EQ_INT(imt_shruti_ratio(7u, &n), IMT_OK);
    ISO_CHECK(n.num == 5u && n.den == 4u);
    ISO_CHECK_EQ_INT(imt_shruti_ratio(13u, &n), IMT_OK);
    ISO_CHECK(n.num == 3u && n.den == 2u);
    ISO_CHECK_EQ_INT(imt_shruti_ratio(21u, &n), IMT_OK);
    ISO_CHECK(n.num == 243u && n.den == 128u);
    ISO_CHECK_EQ_INT(imt_shruti_ratio(22u, &n), IMT_ERR_INVALID_INPUT);

    /* Rational arithmetic & folding */
    ISO_CHECK_EQ_INT(imt_rational_new(5u, 4u, &g), IMT_OK);
    ISO_CHECK_EQ_INT(imt_rational_new(3u, 2u, &p), IMT_OK);
    ISO_CHECK_EQ_INT(imt_rational_checked_mul(g, p, &n), IMT_OK);
    ISO_CHECK(n.num == 15u && n.den == 8u);

    ISO_CHECK_EQ_INT(imt_rational_new(9u, 4u, &unreduced), IMT_OK);
    ISO_CHECK_EQ_INT(imt_rational_normalize_to_octave(unreduced, &folded), IMT_OK);
    ISO_CHECK(folded.num == 9u && folded.den == 8u);

    ISO_CHECK_EQ_INT(imt_rational_checked_div(p, g, &div_res), IMT_OK);
    ISO_CHECK(div_res.num == 6u && div_res.den == 5u);

    ISO_CHECK_EQ_DBL(imt_rational_to_cents(n), 1088.2687147302685, 1e-9);
    ISO_CHECK_EQ_DBL(imt_rational_to_cents(g), 386.3137138648348, 1e-9);
    ISO_CHECK_EQ_DBL(imt_rational_to_cents(p), 701.9550008653874, 1e-9);

    ISO_CHECK_EQ_INT(imt_shruti_frequency_hz(13u, 240.0, 0, &hz), IMT_OK);
    ISO_CHECK_EQ_DBL(hz, 360.0, 1e-12);
    ISO_CHECK_EQ_INT(imt_shruti_frequency_hz(0u, 240.0, 1, &hz), IMT_OK);
    ISO_CHECK_EQ_DBL(hz, 480.0, 1e-12);
    ISO_CHECK_EQ_INT(imt_shruti_frequency_hz(0u, 240.0, -1, &hz), IMT_OK);
    ISO_CHECK_EQ_DBL(hz, 120.0, 1e-12);

    /* Portable u128 GCD check */
    {
        imt_u128_t a = { UINT64_C(0), UINT64_C(54) };
        imt_u128_t b = { UINT64_C(0), UINT64_C(24) };
        imt_u128_t c = imt_gcd_u128(a, b);
        ISO_CHECK(c.hi == 0u && c.lo == 6u);
    }
}

/* ================================================================== */
/* 2. Scala (.scl) Parser & Exporter Tests                            */
/* ================================================================== */

static void test_scl_parser_and_export(void) {
    char *export_buf = (char *)malloc(4096u);
    size_t export_len = 0u;
    imt_scala_scale_t *scale = NULL;
    imt_scala_scale_t *cloned = NULL;
    imt_scl_pitch_t deg;
    double hz = 0.0;
    double mult = 0.0;

    ISO_CHECK(export_buf != NULL);
    ISO_CHECK_EQ_INT(imt_export_22_shruti_scl(export_buf, 4096u, &export_len), IMT_OK);
    ISO_CHECK(export_len > 100u);

    /* Capacity-too-small export fails closed */
    {
        char tiny[16];
        size_t tiny_len = 999u;
        ISO_CHECK_EQ_INT(imt_export_22_shruti_scl(tiny, sizeof(tiny), &tiny_len),
                         IMT_ERR_CAPACITY_EXCEEDED);
        ISO_CHECK_EQ_UINT(tiny_len, 0u);
    }

    ISO_CHECK_EQ_INT(imt_parse_scl(export_buf, export_len, &scale), IMT_OK);
    ISO_CHECK(scale != NULL);
    ISO_CHECK_STR_EQ(imt_scala_scale_description(scale), "22-Shruti");
    ISO_CHECK_EQ_UINT(imt_scala_scale_degree_count(scale), 22u);

    ISO_CHECK_EQ_INT(imt_scala_scale_degree(scale, 0u, &deg), IMT_OK);
    ISO_CHECK_EQ_INT(deg.kind, IMT_SCL_PITCH_RATIO);
    ISO_CHECK(deg.ratio.num == 256u && deg.ratio.den == 243u);

    ISO_CHECK_EQ_INT(imt_scala_scale_degree(scale, 21u, &deg), IMT_OK);
    ISO_CHECK_EQ_INT(deg.kind, IMT_SCL_PITCH_RATIO);
    ISO_CHECK(deg.ratio.num == 2u && deg.ratio.den == 1u);

    ISO_CHECK_EQ_INT(imt_scala_scale_frequency_for_degree(scale, 240.0, 13, &hz), IMT_OK);
    ISO_CHECK_EQ_DBL(hz, 360.0, 1e-10);
    ISO_CHECK_EQ_INT(imt_scala_scale_frequency_for_degree(scale, 240.0, -22, &hz), IMT_OK);
    ISO_CHECK_EQ_DBL(hz, 120.0, 1e-10);

    ISO_CHECK_EQ_INT(imt_scala_scale_clone(scale, &cloned), IMT_OK);
    ISO_CHECK(imt_scala_scale_equals(scale, cloned) == 1);
    imt_scala_scale_destroy(&cloned);
    ISO_CHECK(cloned == NULL);
    imt_scala_scale_destroy(&cloned); /* idempotent */
    imt_scala_scale_destroy(&scale);
    ISO_CHECK(scale == NULL);
    free(export_buf);

    /* Cents and integer ratios with comments & CRLF */
    {
        const char *doc = "! 12-TET\r\n12-tone equal\r\n3\r\n100.0 ! m2\r\n200.0\r\n2\r\n";
        ISO_CHECK_EQ_INT(imt_parse_scl_cstr(doc, &scale), IMT_OK);
        ISO_CHECK_EQ_UINT(imt_scala_scale_degree_count(scale), 3u);
        ISO_CHECK_EQ_INT(imt_scala_scale_degree(scale, 0u, &deg), IMT_OK);
        ISO_CHECK_EQ_INT(deg.kind, IMT_SCL_PITCH_CENTS);
        ISO_CHECK_EQ_DBL(deg.cents, 100.0, 1e-12);
        ISO_CHECK_EQ_DBL(imt_scl_pitch_to_multiplier(deg), 1.0594630943592953, 1e-12);
        ISO_CHECK_EQ_INT(imt_scala_scale_degree(scale, 2u, &deg), IMT_OK);
        ISO_CHECK(deg.kind == IMT_SCL_PITCH_RATIO && deg.ratio.num == 2u && deg.ratio.den == 1u);
        ISO_CHECK_EQ_INT(imt_scala_scale_period_multiplier(scale, &mult), IMT_OK);
        ISO_CHECK_EQ_DBL(mult, 2.0, 1e-12);
        imt_scala_scale_destroy(&scale);
    }
}

/* ================================================================== */
/* 3. Thaat, Melakarta, & Raga Tests                                  */
/* ================================================================== */

static void test_melakarta_thaat_and_raga(void) {
    imt_melakarta_swaras_t sw;
    imt_melakarta_info_t minfo;
    imt_thaat_info_t tinfo;
    imt_raga_t raga;
    uint16_t num;
    size_t i;

    /* Warrant known Melakarta examples */
    ISO_CHECK_EQ_INT(imt_melakarta_swaras(1u, &sw), IMT_OK);
    ISO_CHECK(sw.r == 1u && sw.g == 1u && sw.m == 1u && sw.d == 1u && sw.n == 1u);
    ISO_CHECK_EQ_INT(imt_melakarta_swaras(15u, &sw), IMT_OK);
    ISO_CHECK(sw.r == 1u && sw.g == 3u && sw.m == 1u && sw.d == 1u && sw.n == 3u);
    ISO_CHECK_EQ_INT(imt_melakarta_swaras(29u, &sw), IMT_OK);
    ISO_CHECK(sw.r == 2u && sw.g == 3u && sw.m == 1u && sw.d == 2u && sw.n == 3u);
    ISO_CHECK_EQ_INT(imt_melakarta_swaras(65u, &sw), IMT_OK);
    ISO_CHECK(sw.r == 2u && sw.g == 3u && sw.m == 2u && sw.d == 2u && sw.n == 3u);
    ISO_CHECK_EQ_INT(imt_melakarta_swaras(72u, &sw), IMT_OK);
    ISO_CHECK(sw.r == 3u && sw.g == 3u && sw.m == 2u && sw.d == 3u && sw.n == 3u);
    ISO_CHECK_EQ_INT(imt_melakarta_swaras(0u, &sw), IMT_ERR_INVALID_INPUT);
    ISO_CHECK_EQ_INT(imt_melakarta_swaras(73u, &sw), IMT_ERR_INVALID_INPUT);

    for (num = 1u; num <= IMT_MELAKARTA_COUNT; ++num) {
        size_t s;
        ISO_CHECK_EQ_INT(imt_melakarta_info((uint8_t)num, &minfo), IMT_OK);
        ISO_CHECK(minfo.swaras.r >= 1u && minfo.swaras.r <= minfo.swaras.g && minfo.swaras.g <= 3u);
        ISO_CHECK(minfo.swaras.m == 1u || minfo.swaras.m == 2u);
        ISO_CHECK(minfo.swaras.d >= 1u && minfo.swaras.d <= minfo.swaras.n && minfo.swaras.n <= 3u);
        for (s = 0u; s < 7u; ++s) {
            ISO_CHECK(minfo.shruti_indices[s] < IMT_SHRUTI_COUNT);
        }
    }

    for (i = 0u; i < IMT_THAAT_COUNT; ++i) {
        size_t s;
        ISO_CHECK_EQ_INT(imt_thaat_by_index(i, &tinfo), IMT_OK);
        for (s = 0u; s < 7u; ++s) {
            ISO_CHECK(tinfo.shruti_indices[s] < IMT_SHRUTI_COUNT);
        }
    }

    for (i = 0u; i < IMT_CANONICAL_RAGA_COUNT; ++i) {
        double freqs[16];
        size_t flen = 0u;
        size_t k;
        ISO_CHECK_EQ_INT(imt_raga_by_index(i, &raga), IMT_OK);
        ISO_CHECK(raga.aroha_len > 0u && raga.avaroha_len > 0u && raga.pakad_len > 0u);
        ISO_CHECK_EQ_INT(imt_raga_aroha_frequencies(&raga, IMT_DEFAULT_SA_HZ,
                                                    freqs, 16u, &flen), IMT_OK);
        ISO_CHECK_EQ_UINT(flen, raga.aroha_len);
        for (k = 0u; k < flen; ++k) {
            check_hygienic(freqs[k]);
            ISO_CHECK(freqs[k] > 0.0);
        }
        ISO_CHECK_EQ_INT(imt_raga_avaroha_frequencies(&raga, IMT_DEFAULT_SA_HZ,
                                                      freqs, 16u, &flen), IMT_OK);
        ISO_CHECK_EQ_UINT(flen, raga.avaroha_len);
    }

    ISO_CHECK_EQ_INT(imt_find_raga_by_name_cstr("  darbari kanada  ", &raga), IMT_OK);
    ISO_CHECK_EQ_INT(raga.id, IMT_RAGA_DARBARI_KANADA);
    ISO_CHECK_STR_EQ(imt_swara_symbol(IMT_SWARA_TIVRA_MA), "M'");
}

/* ================================================================== */
/* 4. Tala & Tihai Solver Tests                                       */
/* ================================================================== */

static void test_tala_and_tihai(void) {
    size_t i;
    imt_tihai_plan_t plan;
    imt_tihai_list_t *list = NULL;

    for (i = 0u; i < IMT_CANONICAL_TALA_COUNT; ++i) {
        imt_tala_t tala;
        imt_beat_marker_t markers[32];
        size_t mlen = 0u;
        size_t d;
        uint8_t sum = 0u;
        double secs = 0.0;

        ISO_CHECK_EQ_INT(imt_tala_by_index(i, &tala), IMT_OK);
        for (d = 0u; d < tala.divisions_len; ++d) {
            sum = (uint8_t)(sum + tala.divisions[d].beats);
        }
        ISO_CHECK_EQ_UINT(sum, tala.total_beats);
        ISO_CHECK_EQ_INT(imt_tala_beat_markers(&tala, markers, 32u, &mlen), IMT_OK);
        ISO_CHECK_EQ_UINT(mlen, tala.total_beats);
        ISO_CHECK_EQ_INT(imt_tala_cycle_duration_seconds(&tala, 120.0,
                                                         IMT_LAYAKARI_DUGUN, &secs), IMT_OK);
        check_hygienic(secs);
    }

    /* Rupak starts on Khali */
    {
        imt_tala_t rupak;
        imt_beat_marker_t markers[8];
        size_t mlen = 0u;
        ISO_CHECK_EQ_INT(imt_get_tala(IMT_TALA_RUPAK, &rupak), IMT_OK);
        ISO_CHECK_EQ_INT(imt_tala_beat_markers(&rupak, markers, 8u, &mlen), IMT_OK);
        ISO_CHECK_EQ_INT(markers[0].kind, IMT_MARKER_KHALI);
    }

    /* Warrant known Tihai examples */
    ISO_CHECK_EQ_INT(imt_tihai_solve(16u, 5u, 1u, &plan), IMT_OK);
    ISO_CHECK(plan.total_span == 17u && plan.cycles_spanned == 2u && plan.start_beat == 15u);
    ISO_CHECK_EQ_INT(imt_tihai_solve(16u, 4u, 2u, &plan), IMT_OK);
    ISO_CHECK(plan.total_span == 16u && plan.cycles_spanned == 1u && plan.start_beat == 0u);
    ISO_CHECK_EQ_INT(imt_tihai_solve(0u, 4u, 0u, &plan), IMT_ERR_INVALID_INPUT);
    ISO_CHECK_EQ_INT(imt_tihai_solve(16u, 0u, 1u, &plan), IMT_ERR_INVALID_INPUT);

    /* Candidate enumeration */
    ISO_CHECK_EQ_INT(imt_find_tihai_candidates(16u, 2u, 4u, 1, &list), IMT_OK);
    ISO_CHECK(imt_tihai_list_len(list) > 0u);
    for (i = 0u; i < imt_tihai_list_len(list); ++i) {
        imt_tihai_candidate_t cand;
        ISO_CHECK_EQ_INT(imt_tihai_list_get(list, i, &cand), IMT_OK);
        ISO_CHECK_EQ_UINT(cand.plan.start_beat, 0u);
        ISO_CHECK_EQ_UINT((cand.plan.start_beat + cand.plan.total_span) % 16u, 0u);
    }
    imt_tihai_list_destroy(&list);
    ISO_CHECK(list == NULL);
}

/* ================================================================== */
/* 5. Ornament & MPE Tests                                            */
/* ================================================================== */

static void test_ornaments_and_mpe(void) {
    imt_curve_t *curve = NULL;
    imt_curve_t *cloned = NULL;
    imt_curve_point_t pt;
    imt_mpe_stream_t *zone = NULL;
    imt_mpe_stream_t *note_stream = NULL;
    imt_midi_bytes_t *midi = NULL;
    uint16_t pb = 0u;
    imt_pitch_bend14_t pbrec;
    size_t len;

    /* Warrant MPE examples */
    ISO_CHECK_EQ_INT(imt_mpe_pitch_bend_14bit(0, 48u, &pb), IMT_OK);
    ISO_CHECK_EQ_UINT(pb, 8192u);
    ISO_CHECK_EQ_INT(imt_mpe_pitch_bend_14bit_record(4800, 48u, &pbrec), IMT_OK);
    ISO_CHECK_EQ_UINT(pbrec.value, 16383u);
    ISO_CHECK_EQ_INT(imt_mpe_pitch_bend_14bit(-4800, 48u, &pb), IMT_OK);
    ISO_CHECK_EQ_UINT(pb, 0u);
    ISO_CHECK_EQ_INT(imt_mpe_pitch_bend_14bit(0, 0u, &pb), IMT_ERR_INVALID_INPUT);
    ISO_CHECK_EQ_INT(imt_mpe_pitch_bend_14bit(4801, 48u, &pb), IMT_ERR_INVALID_INPUT);

    /* Meend */
    ISO_CHECK_EQ_INT(imt_generate_meend_curve(0.0, 203.91, 0.5, 64u,
                                              IMT_MEEND_SMOOTH_COSINE, &curve), IMT_OK);
    ISO_CHECK_EQ_UINT(imt_curve_len(curve), 64u);
    ISO_CHECK_EQ_INT(imt_curve_get(curve, 0u, &pt), IMT_OK);
    ISO_CHECK_EQ_DBL(pt.pitch_cents, 0.0, 1e-12);
    check_hygienic(pt.time_seconds);
    check_hygienic(pt.pitch_cents);
    ISO_CHECK_EQ_INT(imt_curve_get(curve, 63u, &pt), IMT_OK);
    ISO_CHECK_EQ_DBL(pt.pitch_cents, 203.91, 1e-9);
    ISO_CHECK_EQ_INT(imt_curve_clone(curve, &cloned), IMT_OK);
    ISO_CHECK(imt_curve_equals(curve, cloned) == 1);
    imt_curve_destroy(&cloned);
    ISO_CHECK(cloned == NULL);

    /* Export ornament to MPE events and MIDI bytes */
    ISO_CHECK_EQ_INT(imt_configure_lower_zone(4u, IMT_DEFAULT_MPE_BEND_RANGE_ST, &zone), IMT_OK);
    ISO_CHECK_EQ_UINT(imt_mpe_stream_len(zone), 6u);
    ISO_CHECK_EQ_INT(imt_export_ornament_note(1u, 60u, 100u, imt_curve_data(curve),
                                              imt_curve_len(curve),
                                              IMT_DEFAULT_MPE_BEND_RANGE_ST,
                                              &note_stream), IMT_OK);
    ISO_CHECK_EQ_INT(imt_encode_midi_messages(imt_mpe_stream_data(note_stream),
                                              imt_mpe_stream_len(note_stream),
                                              &midi), IMT_OK);
    len = imt_midi_bytes_len(midi);
    ISO_CHECK(len > 10u);
    {
        const uint8_t *bytes = imt_midi_bytes_data(midi);
        /* Starts with pitch bend on ch 1 (0xE1), ends with NoteOff (0x81, 60, 0) */
        ISO_CHECK_EQ_UINT(bytes[0], 0xE1u);
        ISO_CHECK_EQ_UINT(bytes[len - 3u], 0x81u);
        ISO_CHECK_EQ_UINT(bytes[len - 2u], 60u);
        ISO_CHECK_EQ_UINT(bytes[len - 1u], 0u);
    }

    imt_midi_bytes_destroy(&midi);
    imt_mpe_stream_destroy(&note_stream);
    imt_mpe_stream_destroy(&zone);
    imt_curve_destroy(&curve);

    /* Kan-Swar, Gamaka, Andolan default configs */
    {
        imt_meend_config_t mc = imt_meend_default_config();
        imt_gamaka_config_t gc = imt_gamaka_default_config();
        imt_andolan_config_t ac = imt_andolan_default_config();
        imt_kan_swar_config_t kc = imt_kan_swar_default_config();
        imt_mpe_export_config_t ec = imt_mpe_export_default_config();

        ISO_CHECK_EQ_INT(imt_generate_meend_curve_from_config(&mc, &curve), IMT_OK);
        imt_curve_destroy(&curve);
        ISO_CHECK_EQ_INT(imt_generate_gamaka_curve_from_config(&gc, &curve), IMT_OK);
        imt_curve_destroy(&curve);
        ISO_CHECK_EQ_INT(imt_generate_andolan_curve_from_config(&ac, &curve), IMT_OK);
        imt_curve_destroy(&curve);
        ISO_CHECK_EQ_INT(imt_generate_kan_swar_curve_from_config(&kc, &curve), IMT_OK);
        ISO_CHECK_EQ_INT(imt_export_ornament_note_from_config(&ec, curve, &note_stream), IMT_OK);
        imt_mpe_stream_destroy(&note_stream);
        imt_curve_destroy(&curve);
    }
}

/* ================================================================== */
/* 6. Hostile Input & Zero-CVE Boundary Tests                         */
/* ================================================================== */

static void test_hostile_and_zero_cve_boundaries(void) {
    const double nan_val = make_nan();
    const double inf_val = make_inf();
    const double ninf_val = make_neg_inf();
    const double nzero = make_neg_zero();
    const double sub = make_subnormal();
    imt_rational_ratio_t r;
    imt_scala_scale_t *scale = NULL;
    imt_curve_t *curve = NULL;
    double hz = 0.0;
    size_t idx;

    /* CWE-20: Shruti & tonic bounds */
    for (idx = 22u; idx <= 255u; ++idx) {
        ISO_CHECK_EQ_INT(imt_shruti_ratio((uint8_t)idx, &r), IMT_ERR_INVALID_INPUT);
    }
    {
        const double bad_sa[] = {
            nan_val, inf_val, ninf_val, 0.0, nzero, sub, -240.0,
            IMT_MIN_SA_HZ - 0.001, IMT_MAX_SA_HZ + 0.001, 1e12
        };
        for (idx = 0u; idx < sizeof(bad_sa) / sizeof(bad_sa[0]); ++idx) {
            ISO_CHECK_EQ_INT(imt_validate_sa_hz(bad_sa[idx], &hz), IMT_ERR_INVALID_INPUT);
            ISO_CHECK_EQ_INT(imt_shruti_frequency_hz(0u, bad_sa[idx], 0, &hz),
                             IMT_ERR_INVALID_INPUT);
        }
    }
    ISO_CHECK_EQ_INT(imt_shruti_frequency_hz(0u, 240.0, -9, &hz), IMT_ERR_INVALID_INPUT);
    ISO_CHECK_EQ_INT(imt_shruti_frequency_hz(0u, 240.0, 9, &hz), IMT_ERR_INVALID_INPUT);
    ISO_CHECK_EQ_INT(imt_rational_new(0u, 1u, &r), IMT_ERR_INVALID_INPUT);
    ISO_CHECK_EQ_INT(imt_rational_new(1u, 0u, &r), IMT_ERR_INVALID_INPUT);
    ISO_CHECK_EQ_INT(imt_rational_new(0u, 0u, &r), IMT_ERR_INVALID_INPUT);

    /* Direct invalid ratio struct defense (CWE-369) */
    {
        imt_rational_ratio_t bads[3] = { {0u, 0u}, {1u, 0u}, {0u, 1u} };
        imt_rational_ratio_t valid = { 3u, 2u };
        imt_rational_ratio_t out_r;
        for (idx = 0u; idx < 3u; ++idx) {
            ISO_CHECK_EQ_INT(imt_rational_checked_mul(bads[idx], valid, &out_r), IMT_ERR_INVALID_INPUT);
            ISO_CHECK_EQ_INT(imt_rational_checked_div(valid, bads[idx], &out_r), IMT_ERR_INVALID_INPUT);
            ISO_CHECK_EQ_INT(imt_rational_normalize_to_octave(bads[idx], &out_r), IMT_ERR_INVALID_INPUT);
            ISO_CHECK_EQ_INT(imt_rational_to_frequency_hz(bads[idx], 240.0, 0, &hz), IMT_ERR_INVALID_INPUT);
            ISO_CHECK(imt_rational_to_f64(bads[idx]) != imt_rational_to_f64(bads[idx]));
            ISO_CHECK(imt_rational_to_cents(bads[idx]) != imt_rational_to_cents(bads[idx]));
        }
    }

    /* CWE-400 / CWE-1333: .scl parser bounds & comment flood */
    {
        char *too_big = (char *)malloc(IMT_MAX_SCL_BYTES + 2u);
        ISO_CHECK(too_big != NULL);
        memset(too_big, '!', IMT_MAX_SCL_BYTES + 1u);
        too_big[IMT_MAX_SCL_BYTES + 1u] = '\0';
        ISO_CHECK_EQ_INT(imt_parse_scl(too_big, IMT_MAX_SCL_BYTES + 1u, &scale),
                         IMT_ERR_CAPACITY_EXCEEDED);
        ISO_CHECK(scale == NULL);
        free(too_big);
    }
    ISO_CHECK_EQ_INT(imt_parse_scl_cstr("Too many\n129\n", &scale), IMT_ERR_CAPACITY_EXCEEDED);
    {
        /* 4000 comment lines = 40000 bytes + Safe\n1\n2/1\n */
        size_t c_len = 10u;
        size_t total = 4000u * c_len + 12u;
        char *flood = (char *)malloc(total + 1u);
        ISO_CHECK(flood != NULL);
        for (idx = 0u; idx < 4000u; ++idx) {
            memcpy(flood + idx * c_len, "! comment\n", c_len);
        }
        memcpy(flood + 4000u * c_len, "Safe\n1\n2/1\n", 11u);
        flood[total - 1u] = '\0';
        ISO_CHECK_EQ_INT(imt_parse_scl(flood, total - 1u, &scale), IMT_OK);
        ISO_CHECK_EQ_UINT(imt_scala_scale_degree_count(scale), 1u);
        imt_scala_scale_destroy(&scale);
        free(flood);
    }

    /* Malformed .scl inputs including subnormal & non-finite */
    {
        const char *bad_docs[] = {
            "",
            "! only comments\n! still comment\n",
            "Only description\n",
            "Bad count\n-1\n",
            "Bad count\n+3\n100.0\n200.0\n300.0\n",
            "Zero denom\n1\n3/0\n",
            "Zero num\n1\n0/3\n",
            "Zero int\n1\n0\n",
            "Unison ratio\n1\n1/1\n",
            "Unison int\n1\n1\n",
            "Sub-unison ratio\n1\n1/2\n",
            "Sub-unison extreme\n1\n1/18446744073709551615\n",
            "Double slash\n1\n3/2/1\n",
            "Mixed dot slash\n1\n1.5/2\n",
            "NaN cents\n1\nNaN.\n",
            "Inf cents\n1\ninf.\n",
            "Negative cents\n1\n-100.0\n",
            "Plus cents\n1\n+100.0\n",
            "Zero cents\n1\n0.0\n",
            "Subnormal cents\n1\n0.00000000000000000000000000000001\n",
            "Sci subnormal\n1\n1.0e-35\n",
            "Over max cents\n1\n12001.0\n",
            "U64 overflow\n1\n18446744073709551616/1\n",
            "Too few lines\n2\n100.0\n",
            "Extra pitch lines\n1\n100.0\n200.0\n",
            "Empty pitch line\n1\n! inline only\n"
        };
        for (idx = 0u; idx < sizeof(bad_docs) / sizeof(bad_docs[0]); ++idx) {
            ISO_CHECK(imt_parse_scl_cstr(bad_docs[idx], &scale) != IMT_OK);
            ISO_CHECK(scale == NULL);
        }
        /* Embedded NUL */
        ISO_CHECK_EQ_INT(imt_parse_scl("A\n1\n2/\0\n", 8u, &scale), IMT_ERR_MALFORMED_SCALE);
    }

    /* 0-degree scale edge case */
    ISO_CHECK_EQ_INT(imt_parse_scl_cstr("Empty scale\n0\n", &scale), IMT_OK);
    ISO_CHECK_EQ_INT(imt_scala_scale_frequency_for_degree(scale, 240.0, 0, &hz), IMT_OK);
    ISO_CHECK_EQ_INT(imt_scala_scale_frequency_for_degree(scale, 240.0, 1, &hz), IMT_ERR_INVALID_INPUT);
    imt_scala_scale_destroy(&scale);

    /* CWE-190: Rational & Tihai overflow */
    {
        imt_rational_ratio_t huge;
        imt_rational_ratio_t tiny;
        imt_rational_ratio_t res;
        imt_tihai_plan_t plan;
        imt_tihai_list_t *list = NULL;
        ISO_CHECK_EQ_INT(imt_rational_new(UINT64_MAX, 2u, &huge), IMT_OK);
        ISO_CHECK_EQ_INT(imt_rational_new(1u, UINT64_MAX, &tiny), IMT_OK);
        ISO_CHECK_EQ_INT(imt_rational_checked_mul(huge, huge, &res), IMT_ERR_OVERFLOW);
        ISO_CHECK_EQ_INT(imt_rational_checked_div(huge, tiny, &res), IMT_ERR_OVERFLOW);

        ISO_CHECK_EQ_INT(imt_tihai_solve(IMT_MAX_TALA_BEATS + 1u, 4u, 0u, &plan), IMT_ERR_INVALID_INPUT);
        ISO_CHECK_EQ_INT(imt_tihai_solve(16u, IMT_MAX_TIHAI_BEATS + 1u, 0u, &plan), IMT_ERR_INVALID_INPUT);
        ISO_CHECK_EQ_INT(imt_tihai_solve(16u, 4u, IMT_MAX_TIHAI_BEATS + 1u, &plan), IMT_ERR_INVALID_INPUT);
        ISO_CHECK_EQ_INT(imt_tihai_solve(UINT64_MAX, UINT64_MAX, UINT64_MAX, &plan), IMT_ERR_INVALID_INPUT);
        ISO_CHECK_EQ_INT(imt_find_tihai_candidates(16u, 65u, 2u, 1, &list), IMT_ERR_INVALID_INPUT);
        ISO_CHECK_EQ_INT(imt_find_tihai_candidates(16u, 2u, 200u, 1, &list), IMT_ERR_INVALID_INPUT);
    }

    /* Ornament & MPE hostile inputs (including -0.0 & subnormals) */
    ISO_CHECK_EQ_INT(imt_generate_meend_curve(nan_val, 0.0, 1.0, 8u, IMT_MEEND_LINEAR, &curve),
                     IMT_ERR_INVALID_INPUT);
    ISO_CHECK_EQ_INT(imt_generate_meend_curve(0.0, 100.0, sub, 8u, IMT_MEEND_LINEAR, &curve),
                     IMT_ERR_INVALID_INPUT);
    ISO_CHECK_EQ_INT(imt_generate_meend_curve(0.0, 100.0, 1.0, 0u, IMT_MEEND_LINEAR, &curve),
                     IMT_ERR_INVALID_INPUT);
    ISO_CHECK_EQ_INT(imt_generate_meend_curve(0.0, 100.0, 1.0, IMT_MAX_CURVE_POINTS + 1u,
                                              IMT_MEEND_LINEAR, &curve),
                     IMT_ERR_CAPACITY_EXCEEDED);
    ISO_CHECK_EQ_INT(imt_generate_meend_curve(nzero, nzero, 0.5, 4u, IMT_MEEND_LINEAR, &curve),
                     IMT_OK);
    {
        imt_curve_point_t pt;
        ISO_CHECK_EQ_INT(imt_curve_get(curve, 0u, &pt), IMT_OK);
        check_hygienic(pt.time_seconds);
        check_hygienic(pt.pitch_cents);
        imt_curve_destroy(&curve);
    }

    /* FTZ & FLT_MAX narrowing hygiene (CWE-681) */
    {
        double out_d = 0.0;
        float out_f = 0.0f;
        ISO_CHECK_EQ_INT(imt_flush_denormal(nzero, &out_d), IMT_OK);
        ISO_CHECK(dbl_to_bits(out_d) == dbl_to_bits(0.0));
        ISO_CHECK_EQ_INT(imt_flush_denormal(sub, &out_d), IMT_OK);
        ISO_CHECK(out_d == 0.0);
        ISO_CHECK_EQ_INT(imt_flush_denormal(nan_val, &out_d), IMT_ERR_INVALID_INPUT);

        ISO_CHECK_EQ_INT(imt_narrow_f32((double)FLT_MAX * 2.0, &out_f), IMT_ERR_OVERFLOW);
        ISO_CHECK_EQ_INT(imt_narrow_f32(nzero, &out_f), IMT_OK);
        ISO_CHECK(f32_to_bits(out_f) == f32_to_bits(0.0f));
        ISO_CHECK_EQ_INT(imt_narrow_f32(1.0e-40, &out_f), IMT_OK);
        ISO_CHECK(f32_to_bits(out_f) == f32_to_bits(0.0f));
    }

    /* Bounded UTF-8 error message truncation */
    {
        char *utf8_in = (char *)malloc(901u);
        char err_out[IMT_MAX_ERROR_MESSAGE_BYTES + 1u];
        size_t err_len = 0u;
        ISO_CHECK(utf8_in != NULL);
        for (idx = 0u; idx < 300u; ++idx) {
            utf8_in[idx * 3u + 0u] = (char)0xE0u;
            utf8_in[idx * 3u + 1u] = (char)0xA4u;
            utf8_in[idx * 3u + 2u] = (char)0xB8u;
        }
        utf8_in[900u] = '\0';
        ISO_CHECK_EQ_INT(imt_bound_error_message(utf8_in, 900u, err_out,
                                                 sizeof(err_out), &err_len), IMT_OK);
        ISO_CHECK(err_len <= IMT_MAX_ERROR_MESSAGE_BYTES);
        ISO_CHECK(err_len >= 3u && memcmp(err_out + err_len - 3u, "...", 3u) == 0);
        free(utf8_in);
    }

    /* Exact-size malloc(1 * ...) boundary tests & overlap checks (ASan verified) */
    {
        imt_scl_pitch_t *one_pitch = (imt_scl_pitch_t *)malloc(1u * sizeof(imt_scl_pitch_t));
        imt_curve_point_t *one_pt = (imt_curve_point_t *)malloc(1u * sizeof(imt_curve_point_t));
        imt_mpe_event_t *one_ev = (imt_mpe_event_t *)malloc(1u * sizeof(imt_mpe_event_t));
        uint8_t *exact_bytes = (uint8_t *)malloc(3u);
        imt_raga_t malkauns;
        double *exact_freqs = NULL;
        imt_tala_t rupaka;
        imt_beat_marker_t *exact_markers = NULL;
        size_t out_n = 0u;
        imt_mpe_stream_t *s = NULL;

        ISO_CHECK(one_pitch && one_pt && one_ev && exact_bytes);
        one_pitch[0].kind = IMT_SCL_PITCH_RATIO;
        one_pitch[0].ratio.num = 2u;
        one_pitch[0].ratio.den = 1u;
        one_pitch[0].cents = 0.0;
        ISO_CHECK_EQ_INT(imt_scala_scale_create("Octave", one_pitch, 1u, &scale), IMT_OK);
        ISO_CHECK_EQ_INT(imt_scala_scale_frequency_for_degree(scale, 240.0, 1, &hz), IMT_OK);
        ISO_CHECK_EQ_DBL(hz, 480.0, 1e-12);
        imt_scala_scale_destroy(&scale);

        one_pt[0].time_seconds = 0.0;
        one_pt[0].pitch_cents = 0.0;
        one_pt[0].timbre_cc74 = 64u;
        one_pt[0].pressure = 64u;
        ISO_CHECK_EQ_INT(imt_export_ornament_note(1u, 60u, 100u, one_pt, 1u, 48u, &s), IMT_OK);
        ISO_CHECK_EQ_UINT(imt_mpe_stream_len(s), 6u);
        imt_mpe_stream_destroy(&s);

        one_ev[0].kind = IMT_MPE_PITCH_BEND;
        one_ev[0].channel = 1u;
        one_ev[0].data1 = 0u;
        one_ev[0].data2 = 0u;
        one_ev[0].value_14bit = 8192u;
        ISO_CHECK_EQ_INT(imt_encode_midi_messages_into(one_ev, 1u, exact_bytes, 3u, &out_n), IMT_OK);
        ISO_CHECK_EQ_UINT(out_n, 3u);
        /* Overlap rejection */
        ISO_CHECK_EQ_INT(imt_encode_midi_messages_into(one_ev, 1u, (uint8_t *)one_ev, 3u, &out_n),
                         IMT_ERR_INVALID_INPUT);

        ISO_CHECK_EQ_INT(imt_get_raga(IMT_RAGA_MALKAUNS, &malkauns), IMT_OK);
        exact_freqs = (double *)malloc(malkauns.aroha_len * sizeof(double));
        ISO_CHECK(exact_freqs != NULL);
        ISO_CHECK_EQ_INT(imt_raga_aroha_frequencies(&malkauns, 240.0, exact_freqs,
                                                    malkauns.aroha_len, &out_n), IMT_OK);
        ISO_CHECK_EQ_UINT(out_n, malkauns.aroha_len);

        ISO_CHECK_EQ_INT(imt_get_tala(IMT_TALA_RUPAKA_CARNATIC, &rupaka), IMT_OK);
        exact_markers = (imt_beat_marker_t *)malloc(rupaka.total_beats * sizeof(imt_beat_marker_t));
        ISO_CHECK(exact_markers != NULL);
        ISO_CHECK_EQ_INT(imt_tala_beat_markers(&rupaka, exact_markers,
                                               rupaka.total_beats, &out_n), IMT_OK);
        ISO_CHECK_EQ_UINT(out_n, rupaka.total_beats);

        free(exact_markers);
        free(exact_freqs);
        free(exact_bytes);
        free(one_ev);
        free(one_pt);
        free(one_pitch);
    }

    /* NULL pointer checks (CWE-476) */
    ISO_CHECK_EQ_INT(imt_shruti_ratio(0u, NULL), IMT_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(imt_parse_scl(NULL, 10u, &scale), IMT_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(imt_parse_scl("A\n0\n", 4u, NULL), IMT_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(imt_tihai_solve(16u, 4u, 2u, NULL), IMT_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(imt_mpe_pitch_bend_14bit(0, 48u, NULL), IMT_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(imt_generate_meend_curve(0.0, 100.0, 1.0, 8u, IMT_MEEND_LINEAR, NULL),
                     IMT_ERR_NULL_POINTER);

    /* Raga & Tala public struct null-slice & CWE-400 bounds (CWE-476 / CWE-400) */
    {
        imt_raga_t bad_raga;
        imt_tala_t bad_tala;
        double freqs_buf[4];
        imt_beat_marker_t marker_buf[4];
        size_t out_n = 0u;
        size_t over_steps = IMT_MAX_RAGA_STEPS + 1u;
        size_t over_divs = (size_t)IMT_MAX_TALA_BEATS + 1u;
        size_t many_beats_divs = 4000u;
        size_t over_sum_beats = 4000u * 255u;
        imt_swara_step_t *big_steps = (imt_swara_step_t *)calloc(over_steps, sizeof(imt_swara_step_t));
        double *big_freqs = (double *)calloc(over_steps, sizeof(double));
        imt_tala_division_t *zero_divs = (imt_tala_division_t *)calloc(over_divs, sizeof(imt_tala_division_t));
        imt_tala_division_t *heavy_divs = (imt_tala_division_t *)calloc(many_beats_divs, sizeof(imt_tala_division_t));
        imt_beat_marker_t *heavy_markers = (imt_beat_marker_t *)calloc(over_sum_beats, sizeof(imt_beat_marker_t));

        ISO_CHECK(big_steps && big_freqs && zero_divs && heavy_divs && heavy_markers);

        memset(&bad_raga, 0, sizeof(bad_raga));
        bad_raga.aroha_len = 2u;
        bad_raga.avaroha_len = 2u;
        ISO_CHECK_EQ_INT(imt_raga_aroha_frequencies(&bad_raga, 240.0, freqs_buf, 4u, &out_n),
                         IMT_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(imt_raga_avaroha_frequencies(&bad_raga, 240.0, freqs_buf, 4u, &out_n),
                         IMT_ERR_NULL_POINTER);

        bad_raga.aroha = big_steps;
        bad_raga.aroha_len = over_steps;
        bad_raga.avaroha = big_steps;
        bad_raga.avaroha_len = over_steps;
        ISO_CHECK_EQ_INT(imt_raga_aroha_frequencies(&bad_raga, 240.0, big_freqs, over_steps, &out_n),
                         IMT_ERR_CAPACITY_EXCEEDED);
        ISO_CHECK_EQ_INT(imt_raga_avaroha_frequencies(&bad_raga, 240.0, big_freqs, over_steps, &out_n),
                         IMT_ERR_CAPACITY_EXCEEDED);

        memset(&bad_tala, 0, sizeof(bad_tala));
        bad_tala.divisions_len = 2u;
        ISO_CHECK_EQ_INT(imt_tala_beat_markers(&bad_tala, marker_buf, 4u, &out_n),
                         IMT_ERR_NULL_POINTER);

        bad_tala.divisions = zero_divs;
        bad_tala.divisions_len = over_divs;
        ISO_CHECK_EQ_INT(imt_tala_beat_markers(&bad_tala, marker_buf, 4u, &out_n),
                         IMT_ERR_CAPACITY_EXCEEDED);

        for (idx = 0u; idx < many_beats_divs; ++idx) {
            heavy_divs[idx].beats = 255u;
            heavy_divs[idx].start_marker.kind = IMT_MARKER_BEAT;
            heavy_divs[idx].anga.kind = IMT_ANGA_VIBHAG;
        }
        bad_tala.divisions = heavy_divs;
        bad_tala.divisions_len = many_beats_divs;
        ISO_CHECK_EQ_INT(imt_tala_beat_markers(&bad_tala, heavy_markers, over_sum_beats, &out_n),
                         IMT_ERR_CAPACITY_EXCEEDED);

        free(heavy_markers);
        free(heavy_divs);
        free(zero_divs);
        free(big_freqs);
        free(big_steps);
    }
}

/* ================================================================== */
/* 7. Deterministic SplitMix64 Property-Based Tests                   */
/* ================================================================== */

static void test_pbt_suite(void) {
    splitmix64_t rng;
    int iter;

    /* PBT 1: Rational arithmetic & octave folding */
    rng.state = UINT64_C(0x1D01225452415449);
    for (iter = 0; iter < 500; ++iter) {
        uint64_t a = 1u + (splitmix_next(&rng) % 10000u);
        uint64_t b = 1u + (splitmix_next(&rng) % 10000u);
        uint64_t c = 1u + (splitmix_next(&rng) % 10000u);
        uint64_t d = 1u + (splitmix_next(&rng) % 10000u);
        imt_rational_ratio_t r1, r2, prod, back, folded;

        ISO_CHECK_EQ_INT(imt_rational_new(a, b, &r1), IMT_OK);
        ISO_CHECK_EQ_INT(imt_rational_new(c, d, &r2), IMT_OK);
        ISO_CHECK_EQ_INT(imt_rational_checked_mul(r1, r2, &prod), IMT_OK);
        ISO_CHECK_EQ_INT(imt_rational_checked_div(prod, r2, &back), IMT_OK);
        ISO_CHECK(imt_rational_equals(back, r1));
        ISO_CHECK_EQ_INT(imt_rational_normalize_to_octave(prod, &folded), IMT_OK);
        ISO_CHECK(folded.num >= folded.den && folded.num < 2u * folded.den);
    }

    /* PBT 2: Shruti & Melakarta invariants */
    rng.state = UINT64_C(0x1D014D454C414B41);
    for (iter = 0; iter < 500; ++iter) {
        uint8_t idx = (uint8_t)(splitmix_next(&rng) % 256u);
        uint8_t m = (uint8_t)(splitmix_next(&rng) % 256u);
        imt_rational_ratio_t r;
        imt_melakarta_swaras_t sw;

        if (imt_shruti_ratio(idx, &r) == IMT_OK) {
            ISO_CHECK(idx < 22u);
            ISO_CHECK_EQ_UINT(imt_gcd_u64(r.num, r.den), 1u);
            ISO_CHECK(r.num >= r.den && r.num < 2u * r.den);
        } else {
            ISO_CHECK(idx >= 22u);
        }

        if (imt_melakarta_swaras(m, &sw) == IMT_OK) {
            ISO_CHECK(m >= 1u && m <= 72u);
            ISO_CHECK(sw.r >= 1u && sw.r <= sw.g && sw.g <= 3u);
            ISO_CHECK(sw.m == 1u || sw.m == 2u);
            ISO_CHECK(sw.d >= 1u && sw.d <= sw.n && sw.n <= 3u);
        } else {
            ISO_CHECK(m == 0u || m > 72u);
        }
    }

    /* PBT 3: Tihai solver always lands on Sam */
    rng.state = UINT64_C(0x1D01544948414953);
    for (iter = 0; iter < 500; ++iter) {
        uint64_t total = 1u + (splitmix_next(&rng) % 100u);
        uint64_t phrase = 1u + (splitmix_next(&rng) % 200u);
        uint64_t gap = splitmix_next(&rng) % 50u;
        imt_tihai_plan_t plan;

        ISO_CHECK_EQ_INT(imt_tihai_solve(total, phrase, gap, &plan), IMT_OK);
        ISO_CHECK_EQ_UINT(plan.total_span, 3u * phrase + 2u * gap);
        ISO_CHECK(plan.cycles_spanned >= 1u);
        ISO_CHECK(plan.start_beat < total);
        ISO_CHECK_EQ_UINT((plan.start_beat + plan.total_span) % total, 0u);
    }

    /* PBT 4: MPE pitch bend monotonic & MIDI framing */
    rng.state = UINT64_C(0x1D014D504542454E);
    for (iter = 0; iter < 300; ++iter) {
        uint8_t range = (uint8_t)(1u + (splitmix_next(&rng) % 96u));
        int64_t max_c = (int64_t)range * 100;
        int64_t span = 2 * max_c + 1;
        int64_t c1 = -max_c + (int64_t)(splitmix_next(&rng) % (uint64_t)span);
        int64_t c2 = -max_c + (int64_t)(splitmix_next(&rng) % (uint64_t)span);
        uint16_t b1 = 0u, b2 = 0u;

        ISO_CHECK_EQ_INT(imt_mpe_pitch_bend_14bit(c1, range, &b1), IMT_OK);
        ISO_CHECK_EQ_INT(imt_mpe_pitch_bend_14bit(c2, range, &b2), IMT_OK);
        ISO_CHECK(b1 <= IMT_MIDI_PITCH_BEND_MAX && b2 <= IMT_MIDI_PITCH_BEND_MAX);
        if (c1 <= c2) {
            ISO_CHECK(b1 <= b2);
        } else {
            ISO_CHECK(b1 >= b2);
        }
    }

    for (iter = 0; iter < 50; ++iter) {
        double start = (double)(splitmix_next(&rng) % 2400u) - 1200.0;
        double end = (double)(splitmix_next(&rng) % 2400u) - 1200.0;
        size_t pts = (size_t)(4u + (splitmix_next(&rng) % 64u));
        uint8_t ch = (uint8_t)(1u + (splitmix_next(&rng) % 15u));
        imt_curve_t *c = NULL;
        imt_mpe_stream_t *s = NULL;
        imt_midi_bytes_t *m = NULL;
        size_t p = 0u;

        ISO_CHECK_EQ_INT(imt_generate_meend_curve(start, end, 0.5, pts,
                                                  IMT_MEEND_SMOOTH_COSINE, &c), IMT_OK);
        ISO_CHECK_EQ_INT(imt_export_ornament_note(ch, 60u, 100u, imt_curve_data(c),
                                                  imt_curve_len(c),
                                                  IMT_DEFAULT_MPE_BEND_RANGE_ST, &s), IMT_OK);
        ISO_CHECK_EQ_INT(imt_encode_midi_messages(imt_mpe_stream_data(s),
                                                  imt_mpe_stream_len(s), &m), IMT_OK);
        while (p < imt_midi_bytes_len(m)) {
            const uint8_t *bytes = imt_midi_bytes_data(m);
            uint8_t status = bytes[p];
            size_t data_len = ((status & 0xF0u) == 0xD0u) ? 1u : 2u;
            size_t d;
            ISO_CHECK(status >= 0x80u);
            ISO_CHECK(p + data_len < imt_midi_bytes_len(m));
            for (d = 1u; d <= data_len; ++d) {
                ISO_CHECK(bytes[p + d] < 0x80u);
            }
            p += 1u + data_len;
        }
        imt_midi_bytes_destroy(&m);
        imt_mpe_stream_destroy(&s);
        imt_curve_destroy(&c);
    }

    /* PBT 5: .scl fuzzing never crashes or leaks */
    rng.state = UINT64_C(0x1D0153434C46555A);
    {
        static const char alphabet[] =
            "0123456789/.\n! +-abcdefghijklmnopqrstuvwxyzINFTYnan\r\t";
        size_t alpha_len = sizeof(alphabet) - 1u;
        char fuzz_buf[257];
        for (iter = 0; iter < 300; ++iter) {
            size_t flen = (size_t)(splitmix_next(&rng) % 256u);
            size_t k;
            imt_scala_scale_t *sc = NULL;
            for (k = 0u; k < flen; ++k) {
                fuzz_buf[k] = alphabet[(size_t)(splitmix_next(&rng) % alpha_len)];
            }
            fuzz_buf[flen] = '\0';
            if (imt_parse_scl(fuzz_buf, flen, &sc) == IMT_OK) {
                imt_scala_scale_destroy(&sc);
            }
        }
    }
}

int main(void) {
    test_shruti_and_rational();
    test_scl_parser_and_export();
    test_melakarta_thaat_and_raga();
    test_tala_and_tihai();
    test_ornaments_and_mpe();
    test_hostile_and_zero_cve_boundaries();
    test_pbt_suite();
    return ISO_TEST_RESULT();
}
