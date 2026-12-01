/*
 * midi_core_test.c — unit, Warrant oracle, exact-length heap boundary,
 *                    hostile-input, and SplitMix64 PBT suite for c/midi-core.
 */
#include "midi_core.h"
#include "iso_test.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static double make_nan(void) {
    union { uint64_t u; double d; } v;
    v.u = UINT64_C(0x7FF8000000000000);
    return v.d;
}

static double make_pos_inf(void) {
    union { uint64_t u; double d; } v;
    v.u = UINT64_C(0x7FF0000000000000);
    return v.d;
}

static double make_neg_inf(void) {
    union { uint64_t u; double d; } v;
    v.u = UINT64_C(0xFFF0000000000000);
    return v.d;
}

static double make_neg_zero(void) {
    union { uint64_t u; double d; } v;
    v.u = UINT64_C(0x8000000000000000);
    return v.d;
}

static double make_subnormal(void) {
    union { uint64_t u; double d; } v;
    v.u = UINT64_C(0x0000000000000001); /* ~4.94e-324 */
    return v.d;
}

static uint64_t double_bits(double x) {
    uint64_t u = 0u;
    memcpy(&u, &x, sizeof(u));
    return u;
}

static uint8_t *alloc_exact_copy(const uint8_t *src, size_t len) {
    uint8_t *p = (uint8_t *)malloc(len == 0u ? 1u : len);
    if (p != NULL && len > 0u && src != NULL) {
        memcpy(p, src, len);
    }
    return p;
}

static uint8_t *build_single_track_smf(uint16_t format,
                                       uint16_t track_count,
                                       uint16_t division,
                                       const uint8_t *trk_payload,
                                       size_t trk_len,
                                       size_t *out_len) {
    size_t total = 14u + 8u + trk_len;
    uint8_t *buf = (uint8_t *)malloc(total);
    if (buf == NULL) {
        *out_len = 0u;
        return NULL;
    }
    buf[0] = 'M'; buf[1] = 'T'; buf[2] = 'h'; buf[3] = 'd';
    buf[4] = 0u; buf[5] = 0u; buf[6] = 0u; buf[7] = 6u;
    buf[8] = (uint8_t)(format >> 8); buf[9] = (uint8_t)(format & 0xFFu);
    buf[10] = (uint8_t)(track_count >> 8); buf[11] = (uint8_t)(track_count & 0xFFu);
    buf[12] = (uint8_t)(division >> 8); buf[13] = (uint8_t)(division & 0xFFu);
    buf[14] = 'M'; buf[15] = 'T'; buf[16] = 'r'; buf[17] = 'k';
    buf[18] = (uint8_t)((trk_len >> 24) & 0xFFu);
    buf[19] = (uint8_t)((trk_len >> 16) & 0xFFu);
    buf[20] = (uint8_t)((trk_len >> 8) & 0xFFu);
    buf[21] = (uint8_t)(trk_len & 0xFFu);
    if (trk_len > 0u && trk_payload != NULL) {
        memcpy(buf + 22u, trk_payload, trk_len);
    }
    *out_len = total;
    return buf;
}

typedef struct {
    uint64_t state;
} splitmix64_t;

static uint64_t sm64_next(splitmix64_t *rng) {
    uint64_t z;
    rng->state += UINT64_C(0x9E3779B97F4A7C15);
    z = rng->state;
    z = (z ^ (z >> 30)) * UINT64_C(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94D049BB133111EB);
    return z ^ (z >> 31);
}

static uint64_t sm64_bounded(splitmix64_t *rng, uint64_t n) {
    uint64_t threshold = (0u - n) % n;
    for (;;) {
        uint64_t x = sm64_next(rng);
        if (x >= threshold) {
            return x % n;
        }
    }
}

static void test_warrant_examples(void) {
    midi_vlq_decoded_t dec;
    uint8_t vlq_buf[MIDI_MAX_VLQ_BYTES];
    size_t vlq_len = 0u;
    uint8_t dummy = 0u;
    int64_t cents = 0;
    uint64_t samples = 0u;
    uint64_t micros = 0u;

    /* VLQ decode examples */
    ISO_CHECK_EQ_INT(midi_decode_vlq(&dummy, 0u, &dec), MIDI_ERR_UNEXPECTED_EOF);

    {
        const uint8_t b0 = 0x00u;
        ISO_CHECK_EQ_INT(midi_decode_vlq(&b0, 1u, &dec), MIDI_OK);
        ISO_CHECK_EQ_UINT(dec.value, 0u);
        ISO_CHECK_EQ_UINT(dec.consumed, 1u);
    }
    {
        const uint8_t b7f = 0x7Fu;
        ISO_CHECK_EQ_INT(midi_decode_vlq(&b7f, 1u, &dec), MIDI_OK);
        ISO_CHECK_EQ_UINT(dec.value, 127u);
        ISO_CHECK_EQ_UINT(dec.consumed, 1u);
    }
    {
        const uint8_t b128[2] = {0x81u, 0x00u};
        ISO_CHECK_EQ_INT(midi_decode_vlq(b128, 2u, &dec), MIDI_OK);
        ISO_CHECK_EQ_UINT(dec.value, 128u);
        ISO_CHECK_EQ_UINT(dec.consumed, 2u);
    }
    {
        const uint8_t bmax[4] = {0xFFu, 0xFFu, 0xFFu, 0x7Fu};
        ISO_CHECK_EQ_INT(midi_decode_vlq(bmax, 4u, &dec), MIDI_OK);
        ISO_CHECK_EQ_UINT(dec.value, 268435455u);
        ISO_CHECK_EQ_UINT(dec.consumed, 4u);
    }
    {
        const uint8_t b5[5] = {0x81u, 0x80u, 0x80u, 0x80u, 0x00u};
        ISO_CHECK_EQ_INT(midi_decode_vlq(b5, 5u, &dec), MIDI_ERR_VLQ_TOO_LONG);
    }
    {
        const uint8_t btrunc = 0x81u;
        ISO_CHECK_EQ_INT(midi_decode_vlq(&btrunc, 1u, &dec), MIDI_ERR_UNEXPECTED_EOF);
    }

    /* VLQ encode examples */
    ISO_CHECK_EQ_INT(midi_encode_vlq(0u, vlq_buf, &vlq_len), MIDI_OK);
    ISO_CHECK_EQ_UINT(vlq_len, 1u);
    ISO_CHECK_EQ_UINT(vlq_buf[0], 0x00u);

    ISO_CHECK_EQ_INT(midi_encode_vlq(127u, vlq_buf, &vlq_len), MIDI_OK);
    ISO_CHECK_EQ_UINT(vlq_len, 1u);
    ISO_CHECK_EQ_UINT(vlq_buf[0], 0x7Fu);

    ISO_CHECK_EQ_INT(midi_encode_vlq(128u, vlq_buf, &vlq_len), MIDI_OK);
    ISO_CHECK_EQ_UINT(vlq_len, 2u);
    ISO_CHECK_EQ_UINT(vlq_buf[0], 0x81u);
    ISO_CHECK_EQ_UINT(vlq_buf[1], 0x00u);

    ISO_CHECK_EQ_INT(midi_encode_vlq(268435455u, vlq_buf, &vlq_len), MIDI_OK);
    ISO_CHECK_EQ_UINT(vlq_len, 4u);
    ISO_CHECK_EQ_UINT(vlq_buf[0], 0xFFu);
    ISO_CHECK_EQ_UINT(vlq_buf[3], 0x7Fu);

    ISO_CHECK_EQ_INT(midi_encode_vlq(268435456u, vlq_buf, &vlq_len), MIDI_ERR_VLQ_OVERFLOW);

    /* MPE pitch-bend cents_x1000 examples */
    ISO_CHECK_EQ_INT(midi_mpe_pitch_bend_cents_x1000(8192u, 48u, &cents), MIDI_OK);
    ISO_CHECK(cents == 0);
    ISO_CHECK_EQ_INT(midi_mpe_pitch_bend_cents_x1000(0u, 48u, &cents), MIDI_OK);
    ISO_CHECK(cents == INT64_C(-4800000));
    ISO_CHECK_EQ_INT(midi_mpe_pitch_bend_cents_x1000(16383u, 48u, &cents), MIDI_OK);
    ISO_CHECK(cents == INT64_C(4799414));
    ISO_CHECK_EQ_INT(midi_mpe_pitch_bend_cents_x1000(16384u, 48u, &cents), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_mpe_pitch_bend_cents_x1000(8192u, 97u, &cents), MIDI_ERR_INVALID_PARAMETER);

    /* Tempo conversion examples */
    ISO_CHECK_EQ_INT(midi_ticks_to_samples_checked(480u, 480u, 500000u, 48000u, &samples), MIDI_OK);
    ISO_CHECK(samples == UINT64_C(24000));
    ISO_CHECK_EQ_INT(midi_ticks_to_samples_checked(480u, 0u, 500000u, 48000u, &samples), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_ticks_to_samples_checked(480u, 480u, 0u, 48000u, &samples), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_ticks_to_samples_checked(480u, 480u, 500000u, 0u, &samples), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_ticks_to_samples_checked(UINT64_MAX, 1u, 16777215u, 384000u, &samples), MIDI_ERR_ARITHMETIC_OVERFLOW);

    ISO_CHECK_EQ_INT(midi_ticks_to_micros_checked(480u, 480u, 500000u, &micros), MIDI_OK);
    ISO_CHECK(micros == UINT64_C(500000));
    ISO_CHECK_EQ_INT(midi_ticks_to_micros_checked(480u, 0u, 500000u, &micros), MIDI_ERR_INVALID_PARAMETER);
}

static void test_exact_heap_boundaries_and_null_guards(void) {
    midi_vlq_decoded_t dec;
    midi_file_t *file = NULL;
    midi_tempo_map_t *tmap = NULL;
    midi_mpe_processor_t *proc = NULL;
    uint8_t *bytes = NULL;
    size_t bytes_len = 0u;
    uint8_t dummy = 0u;
    size_t i;

    /* NULL pointer guards (CWE-476) */
    ISO_CHECK_EQ_INT(midi_encode_vlq(0u, NULL, &bytes_len), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_decode_vlq(NULL, 1u, &dec), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_decode_vlq(&dummy, 0u, NULL), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_parse_smf(NULL, 14u, &file), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_parse_smf(&dummy, 0u, NULL), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_encode_smf(NULL, &bytes, &bytes_len), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_tempo_map_create(480u, NULL, 1u, &tmap), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_mpe_processor_create(NULL, NULL), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_mpe_processor_process(NULL, NULL), MIDI_ERR_INVALID_PARAMETER);

    /* 0-byte and 1-byte exact heap buffer structural-before-scan boundaries */
    {
        uint8_t *empty = (uint8_t *)malloc(1u);
        uint8_t *one = (uint8_t *)malloc(1u);
        ISO_CHECK(empty != NULL);
        ISO_CHECK(one != NULL);
        *one = 0x81u;
        ISO_CHECK_EQ_INT(midi_decode_vlq(empty, 0u, &dec), MIDI_ERR_UNEXPECTED_EOF);
        ISO_CHECK_EQ_INT(midi_parse_smf(empty, 0u, &file), MIDI_ERR_UNEXPECTED_EOF);
        ISO_CHECK_EQ_INT(midi_decode_vlq(one, 1u, &dec), MIDI_ERR_UNEXPECTED_EOF);
        ISO_CHECK_EQ_INT(midi_parse_smf(one, 1u, &file), MIDI_ERR_UNEXPECTED_EOF);
        ISO_CHECK(file == NULL);
        free(one);
        free(empty);
    }

    /* Exact 14-byte MThd with oversized track count (> MIDI_MAX_TRACKS) */
    {
        const uint8_t hdr_raw[14] = {
            'M','T','h','d', 0,0,0,6, 0,1, 0,(uint8_t)(MIDI_MAX_TRACKS + 1u), 0x01,0xE0
        };
        uint8_t *exact = alloc_exact_copy(hdr_raw, 14u);
        ISO_CHECK(exact != NULL);
        ISO_CHECK_EQ_INT(midi_parse_smf(exact, 14u, &file), MIDI_ERR_LIMIT_EXCEEDED);
        ISO_CHECK(file == NULL);
        free(exact);
    }

    /* Exact 22-byte MThd+MTrk with oversized track length */
    {
        const uint8_t mtrk_raw[22] = {
            'M','T','h','d', 0,0,0,6, 0,0, 0,1, 0x01,0xE0,
            'M','T','r','k', 0xFFu,0xFFu,0xFFu,0xFFu
        };
        uint8_t *exact = alloc_exact_copy(mtrk_raw, 22u);
        ISO_CHECK(exact != NULL);
        ISO_CHECK_EQ_INT(midi_parse_smf(exact, 22u, &file), MIDI_ERR_TRACK_LENGTH_MISMATCH);
        ISO_CHECK(file == NULL);
        free(exact);
    }

    /* Exact 1-element heap TempoMap with forged change_count > MIDI_MAX_TEMPO_CHANGES */
    {
        midi_tempo_change_t *one_tc = (midi_tempo_change_t *)malloc(sizeof(midi_tempo_change_t));
        midi_tempo_map_t forged;
        uint64_t out_val = 0u;
        ISO_CHECK(one_tc != NULL);
        one_tc[0].tick = 0u;
        one_tc[0].microseconds_per_quarter = 500000u;
        forged.ticks_per_quarter = 480u;
        forged.changes = one_tc;
        forged.change_count = (size_t)MIDI_MAX_TEMPO_CHANGES + 1u;
        ISO_CHECK_EQ_INT(midi_tempo_map_tick_to_micros(&forged, 480u, &out_val), MIDI_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(midi_tempo_map_tick_to_samples(&forged, 480u, 48000u, &out_val), MIDI_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(midi_tempo_map_micros_to_tick(&forged, 500000u, &out_val), MIDI_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(midi_tempo_map_samples_to_tick(&forged, 24000u, 48000u, &out_val), MIDI_ERR_LIMIT_EXCEEDED);
        free(one_tc);
    }

    /* Exact 1-element heap midi_file_t with track_count > MIDI_MAX_TRACKS in from_midi_file */
    {
        midi_track_t *one_trk = (midi_track_t *)calloc(1u, sizeof(midi_track_t));
        midi_file_t forged_file;
        midi_tempo_map_t *out_map = NULL;
        ISO_CHECK(one_trk != NULL);
        memset(&forged_file, 0, sizeof(forged_file));
        forged_file.format = MIDI_SMF_MULTI_TRACK_SYNC;
        forged_file.division.kind = MIDI_DIV_PPQN;
        forged_file.division.ppqn = 480u;
        forged_file.tracks = one_trk;
        forged_file.track_count = (size_t)MIDI_MAX_TRACKS + 1u;
        ISO_CHECK_EQ_INT(midi_tempo_map_from_midi_file(&forged_file, &out_map), MIDI_ERR_LIMIT_EXCEEDED);
        ISO_CHECK(out_map == NULL);
        free(one_trk);
    }

    /* Exact-length truncated MThd (1..13 bytes) */
    {
        const uint8_t full_hdr[14] = {
            'M','T','h','d', 0,0,0,6, 0,0, 0,1, 0x01,0xE0
        };
        for (i = 1u; i < 14u; ++i) {
            uint8_t *exact = alloc_exact_copy(full_hdr, i);
            ISO_CHECK(exact != NULL);
            ISO_CHECK_EQ_INT(midi_parse_smf(exact, i, &file), MIDI_ERR_UNEXPECTED_EOF);
            ISO_CHECK(file == NULL);
            free(exact);
        }
    }

    /* Exact-length truncated MTrk header (14 + 0..7 bytes) */
    {
        const uint8_t full_mtrk[22] = {
            'M','T','h','d', 0,0,0,6, 0,0, 0,1, 0x01,0xE0,
            'M','T','r','k', 0,0,0,4
        };
        for (i = 14u; i < 22u; ++i) {
            uint8_t *exact = alloc_exact_copy(full_mtrk, i);
            ISO_CHECK(exact != NULL);
            ISO_CHECK_EQ_INT(midi_parse_smf(exact, i, &file), MIDI_ERR_UNEXPECTED_EOF);
            ISO_CHECK(file == NULL);
            free(exact);
        }
    }

    /* Exact-length truncated VLQ (1..3 continuation bytes) */
    {
        const uint8_t vlq_trunc[3] = {0x81u, 0x80u, 0x80u};
        for (i = 1u; i <= 3u; ++i) {
            uint8_t *exact = alloc_exact_copy(vlq_trunc, i);
            ISO_CHECK(exact != NULL);
            ISO_CHECK_EQ_INT(midi_decode_vlq(exact, i, &dec), MIDI_ERR_UNEXPECTED_EOF);
            free(exact);
        }
    }

    /* Exact-length truncated SysEx inside MTrk */
    {
        const uint8_t trk[5] = {0x00u, 0xF0u, 0x05u, 0x7Eu, 0x7Fu};
        uint8_t *smf = build_single_track_smf(0u, 1u, 480u, trk, sizeof(trk), &bytes_len);
        ISO_CHECK(smf != NULL);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, bytes_len, &file), MIDI_ERR_UNEXPECTED_EOF);
        ISO_CHECK(file == NULL);
        free(smf);
    }

    /* Exact-length truncated Meta inside MTrk (0xFF only, 0xFF 0x03, 0xFF 0x03 0x04 0x41) */
    {
        const uint8_t trk1[2] = {0x00u, 0xFFu};
        const uint8_t trk2[3] = {0x00u, 0xFFu, 0x03u};
        const uint8_t trk3[5] = {0x00u, 0xFFu, 0x03u, 0x04u, 0x41u};
        uint8_t *s1 = build_single_track_smf(0u, 1u, 480u, trk1, sizeof(trk1), &bytes_len);
        ISO_CHECK_EQ_INT(midi_parse_smf(s1, bytes_len, &file), MIDI_ERR_UNEXPECTED_EOF);
        free(s1);
        s1 = build_single_track_smf(0u, 1u, 480u, trk2, sizeof(trk2), &bytes_len);
        ISO_CHECK_EQ_INT(midi_parse_smf(s1, bytes_len, &file), MIDI_ERR_UNEXPECTED_EOF);
        free(s1);
        s1 = build_single_track_smf(0u, 1u, 480u, trk3, sizeof(trk3), &bytes_len);
        ISO_CHECK_EQ_INT(midi_parse_smf(s1, bytes_len, &file), MIDI_ERR_UNEXPECTED_EOF);
        free(s1);
    }

    /* Exact-length truncated Channel message inside MTrk */
    {
        const uint8_t trk[3] = {0x00u, 0x90u, 0x3Cu};
        uint8_t *smf = build_single_track_smf(0u, 1u, 480u, trk, sizeof(trk), &bytes_len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, bytes_len, &file), MIDI_ERR_UNEXPECTED_EOF);
        free(smf);
    }

    /* Idempotent volatile zero-on-free & NULL-ing */
    {
        const uint8_t trk[8] = {0x00u, 0x90u, 0x3Cu, 0x40u, 0x00u, 0xFFu, 0x2Fu, 0x00u};
        uint8_t *smf = build_single_track_smf(0u, 1u, 480u, trk, sizeof(trk), &bytes_len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, bytes_len, &file), MIDI_OK);
        ISO_CHECK(file != NULL);
        ISO_CHECK_EQ_INT(midi_encode_smf(file, &bytes, &bytes_len), MIDI_OK);
        ISO_CHECK(bytes != NULL);
        midi_free_bytes(&bytes, bytes_len);
        ISO_CHECK(bytes == NULL);
        midi_free_bytes(&bytes, bytes_len); /* idempotent second call */
        midi_file_destroy(&file);
        ISO_CHECK(file == NULL);
        midi_file_destroy(&file); /* idempotent second call */
        free(smf);
    }

    {
        midi_mpe_config_t cfg;
        midi_mpe_config_default_lower_15(&cfg);
        ISO_CHECK_EQ_INT(midi_mpe_processor_create(&cfg, &proc), MIDI_OK);
        ISO_CHECK(proc != NULL);
        midi_mpe_processor_destroy(&proc);
        ISO_CHECK(proc == NULL);
        midi_mpe_processor_destroy(&proc);
    }

    {
        ISO_CHECK_EQ_INT(midi_tempo_map_create(480u, NULL, 0u, &tmap), MIDI_OK);
        ISO_CHECK(tmap != NULL);
        midi_tempo_map_destroy(&tmap);
        ISO_CHECK(tmap == NULL);
        midi_tempo_map_destroy(&tmap);
    }
}

static void test_hostile_smf_and_limits(void) {
    midi_file_t *file = NULL;
    size_t len = 0u;

    /* Bad magic */
    {
        const uint8_t bad[14] = {'R','I','F','F',0,0,0,6,0,0,0,1,1,0xE0};
        ISO_CHECK_EQ_INT(midi_parse_smf(bad, sizeof(bad), &file), MIDI_ERR_INVALID_HEADER);
    }
    /* MThd len != 6 */
    {
        const uint8_t trk[4] = {0x00u, 0xFFu, 0x2Fu, 0x00u};
        uint8_t *smf = build_single_track_smf(0u, 1u, 480u, trk, sizeof(trk), &len);
        smf[7] = 7u;
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_INVALID_HEADER);
        free(smf);
    }
    /* Format 3 unsupported & Format 0 with 2 tracks */
    {
        const uint8_t trk[4] = {0x00u, 0xFFu, 0x2Fu, 0x00u};
        uint8_t *smf = build_single_track_smf(3u, 1u, 480u, trk, sizeof(trk), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_INVALID_HEADER);
        free(smf);
        smf = build_single_track_smf(0u, 2u, 480u, trk, sizeof(trk), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_INVALID_HEADER);
        free(smf);
    }
    /* Zero tracks / > MAX_TRACKS / zero PPQN / invalid SMPTE */
    {
        const uint8_t trk[4] = {0x00u, 0xFFu, 0x2Fu, 0x00u};
        uint8_t *smf = build_single_track_smf(1u, 0u, 480u, trk, sizeof(trk), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_INVALID_HEADER);
        free(smf);
        smf = build_single_track_smf(1u, (uint16_t)(MIDI_MAX_TRACKS + 1u), 480u, trk, sizeof(trk), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_LIMIT_EXCEEDED);
        free(smf);
        smf = build_single_track_smf(0u, 1u, 0u, trk, sizeof(trk), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_INVALID_HEADER);
        free(smf);
        smf = build_single_track_smf(0u, 1u, 0x9010u, trk, sizeof(trk), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_INVALID_HEADER);
        free(smf);
        smf = build_single_track_smf(0u, 1u, 0xE800u, trk, sizeof(trk), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_INVALID_HEADER);
        free(smf);
    }
    /* Allocation bomb: MTrk declared length 0xFFFFFFFF */
    {
        const uint8_t bomb[26] = {
            'M','T','h','d', 0,0,0,6, 0,0, 0,1, 1,0xE0,
            'M','T','r','k', 0xFF,0xFF,0xFF,0xFF, 0,0xFF,0x2F,0
        };
        ISO_CHECK_EQ_INT(midi_parse_smf(bomb, sizeof(bomb), &file), MIDI_ERR_TRACK_LENGTH_MISMATCH);
    }
    /* Missing initial running status & clearing on Meta / SysEx F0 / F7 */
    {
        const uint8_t trk_missing[7] = {0x00u, 0x3Cu, 0x40u, 0x00u, 0xFFu, 0x2Fu, 0x00u};
        const uint8_t trk_meta_clr[15] = {
            0x00u, 0x90u, 0x3Cu, 0x40u,
            0x00u, 0xFFu, 0x03u, 0x00u,
            0x00u, 0x3Eu, 0x40u,
            0x00u, 0xFFu, 0x2Fu, 0x00u
        };
        const uint8_t trk_f0_clr[15] = {
            0x00u, 0x90u, 0x3Cu, 0x40u,
            0x00u, 0xF0u, 0x01u, 0x7Fu,
            0x00u, 0x3Eu, 0x40u,
            0x00u, 0xFFu, 0x2Fu, 0x00u
        };
        const uint8_t trk_f7_clr[15] = {
            0x00u, 0x90u, 0x3Cu, 0x40u,
            0x00u, 0xF7u, 0x01u, 0x7Fu,
            0x00u, 0x3Eu, 0x40u,
            0x00u, 0xFFu, 0x2Fu, 0x00u
        };
        uint8_t *smf = build_single_track_smf(0u, 1u, 480u, trk_missing, sizeof(trk_missing), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_MISSING_STATUS_BYTE);
        free(smf);
        smf = build_single_track_smf(0u, 1u, 480u, trk_meta_clr, sizeof(trk_meta_clr), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_MISSING_STATUS_BYTE);
        free(smf);
        smf = build_single_track_smf(0u, 1u, 480u, trk_f0_clr, sizeof(trk_f0_clr), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_MISSING_STATUS_BYTE);
        free(smf);
        smf = build_single_track_smf(0u, 1u, 480u, trk_f7_clr, sizeof(trk_f7_clr), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_MISSING_STATUS_BYTE);
        free(smf);
    }
    /* Invalid data byte >= 0x80, invalid status 0xF8, bad meta type >= 0x80 */
    {
        const uint8_t trk_data[8] = {0x00u, 0x90u, 0x80u, 0x40u, 0x00u, 0xFFu, 0x2Fu, 0x00u};
        const uint8_t trk_stat[6] = {0x00u, 0xF8u, 0x00u, 0xFFu, 0x2Fu, 0x00u};
        const uint8_t trk_meta[8] = {0x00u, 0xFFu, 0x80u, 0x00u, 0x00u, 0xFFu, 0x2Fu, 0x00u};
        uint8_t *smf = build_single_track_smf(0u, 1u, 480u, trk_data, sizeof(trk_data), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_INVALID_DATA_BYTE);
        free(smf);
        smf = build_single_track_smf(0u, 1u, 480u, trk_stat, sizeof(trk_stat), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_INVALID_STATUS_BYTE);
        free(smf);
        smf = build_single_track_smf(0u, 1u, 480u, trk_meta, sizeof(trk_meta), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_INVALID_DATA_BYTE);
        free(smf);
    }
    /* SysEx & Meta bombs (65537 > 64 KiB) */
    {
        uint8_t vlq[4];
        size_t vlen = 0u;
        uint8_t trk[16];
        size_t pos = 0u;
        uint8_t *smf;
        ISO_CHECK_EQ_INT(midi_encode_vlq(MIDI_MAX_SYSEX_BYTES + 1u, vlq, &vlen), MIDI_OK);
        trk[pos++] = 0x00u;
        trk[pos++] = 0xF0u;
        memcpy(trk + pos, vlq, vlen);
        pos += vlen;
        trk[pos++] = 0x00u; trk[pos++] = 0xFFu; trk[pos++] = 0x2Fu; trk[pos++] = 0x00u;
        smf = build_single_track_smf(0u, 1u, 480u, trk, pos, &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_LIMIT_EXCEEDED);
        free(smf);

        pos = 0u;
        trk[pos++] = 0x00u;
        trk[pos++] = 0xFFu;
        trk[pos++] = 0x01u;
        memcpy(trk + pos, vlq, vlen);
        pos += vlen;
        trk[pos++] = 0x00u; trk[pos++] = 0xFFu; trk[pos++] = 0x2Fu; trk[pos++] = 0x00u;
        smf = build_single_track_smf(0u, 1u, 480u, trk, pos, &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_LIMIT_EXCEEDED);
        free(smf);
    }
    /* Missing EndOfTrack, bytes after EndOfTrack, trailing bytes after final MTrk */
    {
        const uint8_t trk_no_eot[4] = {0x00u, 0x90u, 0x3Cu, 0x40u};
        const uint8_t trk_after_eot[8] = {0x00u, 0xFFu, 0x2Fu, 0x00u, 0x00u, 0x90u, 0x3Cu, 0x40u};
        const uint8_t trk_ok[4] = {0x00u, 0xFFu, 0x2Fu, 0x00u};
        uint8_t *smf = build_single_track_smf(0u, 1u, 480u, trk_no_eot, sizeof(trk_no_eot), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_TRACK_LENGTH_MISMATCH);
        free(smf);
        smf = build_single_track_smf(0u, 1u, 480u, trk_after_eot, sizeof(trk_after_eot), &len);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_TRACK_LENGTH_MISMATCH);
        free(smf);
        smf = build_single_track_smf(0u, 1u, 480u, trk_ok, sizeof(trk_ok), &len);
        {
            uint8_t *longer = (uint8_t *)realloc(smf, len + 2u);
            ISO_CHECK(longer != NULL);
            longer[len] = 0x01u;
            longer[len + 1u] = 0x02u;
            ISO_CHECK_EQ_INT(midi_parse_smf(longer, len + 2u, &file), MIDI_ERR_INVALID_TRACK_HEADER);
            free(longer);
        }
    }
    /* MAX_EVENTS cap (500,000 + EOT = 500,001 events) */
    {
        size_t trk_len = (size_t)MIDI_MAX_EVENTS * 4u + 4u;
        uint8_t *trk = (uint8_t *)malloc(trk_len);
        uint8_t *smf;
        size_t i;
        ISO_CHECK(trk != NULL);
        for (i = 0u; i < (size_t)MIDI_MAX_EVENTS; ++i) {
            trk[i * 4u + 0u] = 0x00u;
            trk[i * 4u + 1u] = 0x90u;
            trk[i * 4u + 2u] = 0x3Cu;
            trk[i * 4u + 3u] = 0x40u;
        }
        trk[trk_len - 4u] = 0x00u;
        trk[trk_len - 3u] = 0xFFu;
        trk[trk_len - 2u] = 0x2Fu;
        trk[trk_len - 1u] = 0x00u;
        smf = build_single_track_smf(0u, 1u, 480u, trk, trk_len, &len);
        free(trk);
        ISO_CHECK(smf != NULL);
        ISO_CHECK_EQ_INT(midi_parse_smf(smf, len, &file), MIDI_ERR_LIMIT_EXCEEDED);
        ISO_CHECK(file == NULL);
        free(smf);
    }
}

static void test_mpe_tempo_and_meta_guards(void) {
    uint32_t us = 0u;
    double hz = 0.0;
    uint16_t bend = 0u;
    midi_event_t *glide = NULL;
    size_t glide_cnt = 0u;
    double bad_vals[5];
    size_t i;

    bad_vals[0] = make_nan();
    bad_vals[1] = make_pos_inf();
    bad_vals[2] = make_neg_inf();
    bad_vals[3] = 0.0;
    bad_vals[4] = -120.0;

    for (i = 0u; i < 5u; ++i) {
        ISO_CHECK_EQ_INT(midi_bpm_to_us_per_quarter(bad_vals[i], &us), MIDI_ERR_INVALID_PARAMETER);
        ISO_CHECK_EQ_INT(midi_mpe_note_frequency_hz(69u, 8192u, 48u, bad_vals[i], &hz), MIDI_ERR_INVALID_PARAMETER);
    }
    for (i = 0u; i < 3u; ++i) {
        ISO_CHECK_EQ_INT(midi_semitones_to_pitch_bend_14(bad_vals[i], 48u, &bend), MIDI_ERR_INVALID_PARAMETER);
        ISO_CHECK_EQ_INT(midi_encode_meend_glide(1u, bad_vals[i], 0.0, 48u, 8u, 10u, &glide, &glide_cnt), MIDI_ERR_INVALID_PARAMETER);
        ISO_CHECK_EQ_INT(midi_encode_meend_glide(1u, 0.0, bad_vals[i], 48u, 8u, 10u, &glide, &glide_cnt), MIDI_ERR_INVALID_PARAMETER);
    }

    /* -0.0 and extreme finite endpoints */
    ISO_CHECK_EQ_INT(midi_mpe_note_frequency_hz(69u, 8192u, 48u, 440.0, &hz), MIDI_OK);
    ISO_CHECK_EQ_DBL(hz, 440.0, 1e-12);
    ISO_CHECK_EQ_INT(midi_mpe_note_frequency_hz(81u, 8192u, 48u, 440.0, &hz), MIDI_OK);
    ISO_CHECK_EQ_DBL(hz, 880.0, 1e-12);
    ISO_CHECK_EQ_INT(midi_mpe_note_frequency_hz(60u, 8192u, 48u, 440.0, &hz), MIDI_OK);
    ISO_CHECK_EQ_DBL(hz, 261.6255653005986, 1e-9);

    ISO_CHECK_EQ_INT(midi_semitones_to_pitch_bend_14(make_neg_zero(), 48u, &bend), MIDI_OK);
    ISO_CHECK_EQ_UINT(bend, MIDI_PITCH_BEND_CENTER);
    ISO_CHECK_EQ_INT(midi_semitones_to_pitch_bend_14(DBL_MAX, 48u, &bend), MIDI_OK);
    ISO_CHECK_EQ_UINT(bend, MIDI_PITCH_BEND_MAX);
    ISO_CHECK_EQ_INT(midi_semitones_to_pitch_bend_14(-DBL_MAX, 48u, &bend), MIDI_OK);
    ISO_CHECK_EQ_UINT(bend, 0u);

    ISO_CHECK_EQ_INT(midi_encode_meend_glide(1u, 0.0, 2.0, 48u, 0u, 10u, &glide, &glide_cnt), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_encode_meend_glide(1u, -DBL_MAX, DBL_MAX, 48u, 3u, 10u, &glide, &glide_cnt), MIDI_OK);
    ISO_CHECK_EQ_UINT(glide_cnt, 3u);
    ISO_CHECK_EQ_UINT(glide[0].channel_msg.pitch_bend, 0u);
    ISO_CHECK_EQ_UINT(glide[1].channel_msg.pitch_bend, 8192u);
    ISO_CHECK_EQ_UINT(glide[2].channel_msg.pitch_bend, 16383u);
    midi_events_destroy(&glide, glide_cnt);
    ISO_CHECK(glide == NULL);

    /* Overlapping MPE zones rejected; NRPN clears RPN; zone shrink keeps ranges */
    {
        midi_mpe_zone_config_t lower, upper;
        midi_mpe_config_t cfg;
        midi_mpe_processor_t *proc = NULL;
        midi_channel_msg_t msg;

        ISO_CHECK_EQ_INT(midi_mpe_zone_init(MIDI_MPE_LOWER, 8u, &lower), MIDI_OK);
        ISO_CHECK_EQ_INT(midi_mpe_zone_init(MIDI_MPE_UPPER, 7u, &upper), MIDI_OK);
        ISO_CHECK_EQ_INT(midi_mpe_config_init(&lower, &upper, &cfg), MIDI_ERR_INVALID_PARAMETER);

        ISO_CHECK_EQ_INT(midi_mpe_zone_init(MIDI_MPE_LOWER, 5u, &lower), MIDI_OK);
        ISO_CHECK_EQ_INT(midi_mpe_zone_with_bend_ranges(&lower, 36u, 7u), MIDI_OK);
        ISO_CHECK_EQ_INT(midi_mpe_zone_init(MIDI_MPE_UPPER, 7u, &upper), MIDI_OK);
        ISO_CHECK_EQ_INT(midi_mpe_zone_with_bend_ranges(&upper, 24u, 12u), MIDI_OK);
        ISO_CHECK_EQ_INT(midi_mpe_config_init(&lower, &upper, &cfg), MIDI_OK);
        ISO_CHECK_EQ_INT(midi_mpe_processor_create(&cfg, &proc), MIDI_OK);

        memset(&msg, 0, sizeof(msg));
        msg.kind = MIDI_CH_CONTROL_CHANGE;
        msg.channel = 0u;
        msg.data1 = 101u; msg.data2 = 0u;
        ISO_CHECK_EQ_INT(midi_mpe_processor_process(proc, &msg), MIDI_OK);
        msg.data1 = 100u; msg.data2 = 6u;
        ISO_CHECK_EQ_INT(midi_mpe_processor_process(proc, &msg), MIDI_OK);
        msg.data1 = 6u; msg.data2 = 10u;
        ISO_CHECK_EQ_INT(midi_mpe_processor_process(proc, &msg), MIDI_OK);

        ISO_CHECK_EQ_INT(proc->config.has_upper, 1);
        ISO_CHECK_EQ_UINT(proc->config.upper.member_channels, 4u);
        ISO_CHECK_EQ_UINT(proc->config.upper.member_pitch_bend_range_semitones, 24u);
        ISO_CHECK_EQ_UINT(proc->config.upper.master_pitch_bend_range_semitones, 12u);

        /* NRPN clears active RPN */
        msg.data1 = 99u; msg.data2 = 1u;
        ISO_CHECK_EQ_INT(midi_mpe_processor_process(proc, &msg), MIDI_OK);
        msg.data1 = 98u; msg.data2 = 20u;
        ISO_CHECK_EQ_INT(midi_mpe_processor_process(proc, &msg), MIDI_OK);
        msg.data1 = 6u; msg.data2 = 0u;
        ISO_CHECK_EQ_INT(midi_mpe_processor_process(proc, &msg), MIDI_OK);
        ISO_CHECK_EQ_UINT(proc->config.lower.member_channels, 10u);

        midi_mpe_processor_destroy(&proc);
    }

    /* MetaEvent from_raw <-> to_raw symmetry & validation */
    {
        const uint8_t ks_raw[2] = {0xFDu, 0x01u};
        midi_meta_event_t meta;
        uint8_t mtype = 0u;
        uint8_t *raw = NULL;
        size_t raw_len = 0u;

        ISO_CHECK_EQ_INT(midi_meta_from_raw(0x59u, ks_raw, 2u, &meta), MIDI_OK);
        ISO_CHECK_EQ_INT(meta.kind, MIDI_META_KEY_SIGNATURE);
        ISO_CHECK_EQ_INT(meta.sharps_flats, -3);
        ISO_CHECK_EQ_UINT(meta.is_minor, 1u);
        ISO_CHECK_EQ_INT(midi_meta_to_raw(&meta, &mtype, &raw, &raw_len), MIDI_OK);
        ISO_CHECK_EQ_UINT(mtype, 0x59u);
        ISO_CHECK_EQ_UINT(raw_len, 2u);
        ISO_CHECK_MEM_EQ(raw, ks_raw, 2u);
        midi_free_bytes(&raw, raw_len);
        midi_meta_free(&meta);
    }

    /* Subnormal a4_hz rejection and subnormal output flush to +0.0 */
    ISO_CHECK_EQ_INT(midi_mpe_note_frequency_hz(69u, 8192u, 48u, make_subnormal(), &hz), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_mpe_note_frequency_hz(69u, 8192u, 48u, 1.0e-31, &hz), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_mpe_note_frequency_hz(69u, 8192u, 48u, make_neg_zero(), &hz), MIDI_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(midi_mpe_note_frequency_hz(0u, 0u, 96u, 1.0e-30, &hz), MIDI_OK);
    ISO_CHECK_EQ_UINT(double_bits(hz), UINT64_C(0));

    /* Non-monotonic tempo changes, forged TempoMap invariants & overflow */
    {
        midi_tempo_change_t bad_tc[2];
        midi_tempo_map_t *tmap = NULL;
        midi_tempo_map_t forged;
        uint64_t out_val = 0u;
        bad_tc[0].tick = 100u; bad_tc[0].microseconds_per_quarter = 500000u;
        bad_tc[1].tick = 50u; bad_tc[1].microseconds_per_quarter = 400000u;
        ISO_CHECK_EQ_INT(midi_tempo_map_create(480u, bad_tc, 2u, &tmap), MIDI_ERR_INVALID_PARAMETER);
        ISO_CHECK(tmap == NULL);

        /* Forged non-monotonic map must be rejected by all query entry points */
        bad_tc[0].tick = 0u; bad_tc[0].microseconds_per_quarter = 500000u;
        bad_tc[1].tick = 100u; bad_tc[1].microseconds_per_quarter = 400000u;
        forged.ticks_per_quarter = 480u;
        forged.changes = bad_tc;
        forged.change_count = 2u;
        /* Non-zero start tick */
        bad_tc[0].tick = 10u;
        ISO_CHECK_EQ_INT(midi_tempo_map_tick_to_micros(&forged, 100u, &out_val), MIDI_ERR_INVALID_PARAMETER);
        ISO_CHECK_EQ_INT(midi_tempo_map_tick_to_samples(&forged, 100u, 48000u, &out_val), MIDI_ERR_INVALID_PARAMETER);
        ISO_CHECK_EQ_INT(midi_tempo_map_micros_to_tick(&forged, 100u, &out_val), MIDI_ERR_INVALID_PARAMETER);
        ISO_CHECK_EQ_INT(midi_tempo_map_samples_to_tick(&forged, 100u, 48000u, &out_val), MIDI_ERR_INVALID_PARAMETER);

        /* Non-monotonic tick[1] < tick[0] -> would underflow CWE-191 */
        {
            midi_tempo_change_t non_mono[3];
            non_mono[0].tick = 0u; non_mono[0].microseconds_per_quarter = 500000u;
            non_mono[1].tick = 200u; non_mono[1].microseconds_per_quarter = 500000u;
            non_mono[2].tick = 100u; non_mono[2].microseconds_per_quarter = 500000u;
            forged.changes = non_mono;
            forged.change_count = 3u;
            ISO_CHECK_EQ_INT(midi_tempo_map_tick_to_micros(&forged, 300u, &out_val), MIDI_ERR_INVALID_PARAMETER);
            ISO_CHECK_EQ_INT(midi_tempo_map_tick_to_samples(&forged, 300u, 48000u, &out_val), MIDI_ERR_INVALID_PARAMETER);
            ISO_CHECK_EQ_INT(midi_tempo_map_micros_to_tick(&forged, 1000000u, &out_val), MIDI_ERR_INVALID_PARAMETER);
            ISO_CHECK_EQ_INT(midi_tempo_map_samples_to_tick(&forged, 48000u, 48000u, &out_val), MIDI_ERR_INVALID_PARAMETER);
        }

        /* Invalid tempo in map */
        bad_tc[0].tick = 0u;
        bad_tc[1].microseconds_per_quarter = 0u;
        forged.changes = bad_tc;
        forged.change_count = 2u;
        ISO_CHECK_EQ_INT(midi_tempo_map_tick_to_micros(&forged, 50u, &out_val), MIDI_ERR_INVALID_PARAMETER);
        ISO_CHECK_EQ_INT(midi_tempo_map_micros_to_tick(&forged, 50u, &out_val), MIDI_ERR_INVALID_PARAMETER);
    }

    /* midi_tempo_map_from_midi_file validates file (missing EndOfTrack rejected) */
    {
        midi_file_t *f = NULL;
        midi_tempo_map_t *tmap = NULL;
        midi_time_division_t div;
        midi_channel_msg_t ch;
        memset(&div, 0, sizeof(div));
        div.kind = MIDI_DIV_PPQN;
        div.ppqn = 480u;
        ISO_CHECK_EQ_INT(midi_file_create(MIDI_SMF_SINGLE_TRACK, div, 1u, &f), MIDI_OK);
        memset(&ch, 0, sizeof(ch));
        ch.kind = MIDI_CH_NOTE_ON;
        ch.channel = 0u;
        ch.data1 = 60u;
        ch.data2 = 64u;
        ISO_CHECK_EQ_INT(midi_track_push_channel(&f->tracks[0], 0u, &ch), MIDI_OK);
        ISO_CHECK_EQ_INT(midi_tempo_map_from_midi_file(f, &tmap), MIDI_ERR_TRACK_LENGTH_MISMATCH);
        ISO_CHECK(tmap == NULL);
        midi_file_destroy(&f);
    }
}

static void test_pbt_suites(void) {
    /* 1. VLQ PBT (4000 cases) */
    {
        splitmix64_t rng = {UINT64_C(0x4D494449564C5131)};
        int iter;
        for (iter = 0; iter < 4000; ++iter) {
            uint64_t bucket = sm64_bounded(&rng, 5u);
            uint32_t val;
            uint8_t enc[MIDI_MAX_VLQ_BYTES];
            size_t elen = 0u;
            midi_vlq_decoded_t dec;
            size_t j;
            if (bucket == 0u) {
                val = (uint32_t)sm64_bounded(&rng, 0x80u);
            } else if (bucket == 1u) {
                val = 0x80u + (uint32_t)sm64_bounded(&rng, 0x4000u - 0x80u);
            } else if (bucket == 2u) {
                val = 0x4000u + (uint32_t)sm64_bounded(&rng, 0x200000u - 0x4000u);
            } else if (bucket == 3u) {
                val = 0x200000u + (uint32_t)sm64_bounded(&rng, (uint64_t)(MIDI_MAX_VLQ_VALUE - 0x200000u + 1u));
            } else {
                val = (uint32_t)sm64_bounded(&rng, (uint64_t)MIDI_MAX_VLQ_VALUE + 1u);
            }
            ISO_CHECK_EQ_INT(midi_encode_vlq(val, enc, &elen), MIDI_OK);
            ISO_CHECK(elen >= 1u && elen <= 4u);
            for (j = 0u; j + 1u < elen; ++j) {
                ISO_CHECK((enc[j] & 0x80u) != 0u);
            }
            ISO_CHECK((enc[elen - 1u] & 0x80u) == 0u);
            ISO_CHECK_EQ_INT(midi_decode_vlq(enc, elen, &dec), MIDI_OK);
            ISO_CHECK_EQ_UINT(dec.value, val);
            ISO_CHECK_EQ_UINT(dec.consumed, elen);
        }
    }

    /* 2. SMF encode/parse roundtrip PBT (200 cases) */
    {
        splitmix64_t rng = {UINT64_C(0x534D465F524F554E)};
        int c;
        for (c = 0; c < 200; ++c) {
            uint64_t fmt_r = sm64_bounded(&rng, 3u);
            midi_smf_format_t fmt = (fmt_r == 0u) ? MIDI_SMF_SINGLE_TRACK
                                    : (fmt_r == 1u ? MIDI_SMF_MULTI_TRACK_SYNC
                                                   : MIDI_SMF_MULTI_TRACK_ASYNC);
            size_t trk_cnt = (fmt == MIDI_SMF_SINGLE_TRACK)
                                 ? 1u
                                 : (size_t)(1u + sm64_bounded(&rng, 6u));
            midi_time_division_t div;
            midi_file_t *file = NULL;
            midi_file_t *reparsed = NULL;
            uint8_t *encoded = NULL;
            size_t enc_len = 0u;
            size_t t;

            memset(&div, 0, sizeof(div));
            if ((c % 5) == 0) {
                div.kind = MIDI_DIV_SMPTE;
                div.smpte_fps = (midi_smpte_fps_t)sm64_bounded(&rng, 4u);
                div.ticks_per_frame = (uint8_t)(1u + sm64_bounded(&rng, 80u));
            } else {
                div.kind = MIDI_DIV_PPQN;
                div.ppqn = (uint16_t)(1u + sm64_bounded(&rng, 1920u));
            }
            ISO_CHECK_EQ_INT(midi_file_create(fmt, div, trk_cnt, &file), MIDI_OK);
            for (t = 0u; t < trk_cnt; ++t) {
                size_t ev_cnt = (size_t)(1u + sm64_bounded(&rng, 24u));
                size_t e;
                for (e = 0u; e < ev_cnt; ++e) {
                    uint32_t dt = (uint32_t)sm64_bounded(&rng, 50000u);
                    uint8_t ch = (uint8_t)sm64_bounded(&rng, 16u);
                    uint64_t kind = sm64_bounded(&rng, 9u);
                    if (kind <= 6u) {
                        midi_channel_msg_t msg;
                        memset(&msg, 0, sizeof(msg));
                        msg.kind = (midi_channel_msg_kind_t)kind;
                        msg.channel = ch;
                        if (msg.kind == MIDI_CH_PITCH_BEND) {
                            msg.pitch_bend = (uint16_t)sm64_bounded(&rng, (uint64_t)MIDI_PITCH_BEND_MAX + 1u);
                        } else {
                            msg.data1 = (uint8_t)sm64_bounded(&rng, 128u);
                            msg.data2 = (uint8_t)sm64_bounded(&rng, 128u);
                        }
                        ISO_CHECK_EQ_INT(midi_track_push_channel(&file->tracks[t], dt, &msg), MIDI_OK);
                    } else if (kind == 7u) {
                        uint8_t payload[32];
                        size_t plen = (size_t)sm64_bounded(&rng, 32u);
                        size_t k;
                        midi_sysex_kind_t sk = (sm64_bounded(&rng, 2u) == 0u)
                                                   ? MIDI_SYSEX_F0
                                                   : MIDI_SYSEX_F7;
                        for (k = 0u; k < plen; ++k) {
                            payload[k] = (uint8_t)sm64_bounded(&rng, 128u);
                        }
                        ISO_CHECK_EQ_INT(midi_track_push_sysex(&file->tracks[t], dt, sk, payload, plen), MIDI_OK);
                    } else {
                        uint32_t us = 200000u + (uint32_t)sm64_bounded(&rng, 800000u);
                        uint8_t td[3];
                        td[0] = (uint8_t)((us >> 16) & 0xFFu);
                        td[1] = (uint8_t)((us >> 8) & 0xFFu);
                        td[2] = (uint8_t)(us & 0xFFu);
                        ISO_CHECK_EQ_INT(midi_track_push_meta(&file->tracks[t], dt, 0x51u, td, 3u), MIDI_OK);
                    }
                }
                ISO_CHECK_EQ_INT(midi_track_push_meta(&file->tracks[t],
                                                      (uint32_t)sm64_bounded(&rng, 480u),
                                                      0x2Fu, NULL, 0u),
                                 MIDI_OK);
            }
            ISO_CHECK_EQ_INT(midi_encode_smf(file, &encoded, &enc_len), MIDI_OK);
            ISO_CHECK_EQ_INT(midi_parse_smf(encoded, enc_len, &reparsed), MIDI_OK);
            ISO_CHECK_EQ_UINT(reparsed->track_count, file->track_count);
            ISO_CHECK_EQ_INT(reparsed->format, file->format);
            for (t = 0u; t < trk_cnt; ++t) {
                ISO_CHECK_EQ_UINT(reparsed->tracks[t].event_count,
                                  file->tracks[t].event_count);
            }
            midi_free_bytes(&encoded, enc_len);
            midi_file_destroy(&reparsed);
            midi_file_destroy(&file);
        }
    }

    /* 3. TempoMap monotonicity & inverse bounds PBT (250 cases) */
    {
        splitmix64_t rng = {UINT64_C(0x54454D504F5F4D41)};
        int c;
        for (c = 0; c < 250; ++c) {
            uint16_t ppqn = (uint16_t)(1u + sm64_bounded(&rng, 1920u));
            uint32_t sr = 8000u + (uint32_t)sm64_bounded(&rng, 184000u);
            size_t n_chg = (size_t)(1u + sm64_bounded(&rng, 8u));
            midi_tempo_change_t chg[8];
            midi_tempo_map_t *map = NULL;
            uint64_t tick = 0u;
            uint64_t prev_us = 0u;
            uint64_t prev_smp = 0u;
            size_t i;

            for (i = 0u; i < n_chg; ++i) {
                chg[i].tick = tick;
                chg[i].microseconds_per_quarter = 100000u + (uint32_t)sm64_bounded(&rng, 1500000u);
                tick += 1u + sm64_bounded(&rng, 10000u);
            }
            ISO_CHECK_EQ_INT(midi_tempo_map_create(ppqn, chg, n_chg, &map), MIDI_OK);
            for (i = 0u; i < 16u; ++i) {
                uint64_t t = (uint64_t)i * 1500u + sm64_bounded(&rng, 500u);
                uint64_t us = 0u, smp = 0u, back_us = 0u, back_smp = 0u;
                ISO_CHECK_EQ_INT(midi_tempo_map_tick_to_micros(map, t, &us), MIDI_OK);
                ISO_CHECK_EQ_INT(midi_tempo_map_tick_to_samples(map, t, sr, &smp), MIDI_OK);
                ISO_CHECK(us >= prev_us);
                ISO_CHECK(smp >= prev_smp);
                prev_us = us;
                prev_smp = smp;
                ISO_CHECK_EQ_INT(midi_tempo_map_micros_to_tick(map, us, &back_us), MIDI_OK);
                ISO_CHECK_EQ_INT(midi_tempo_map_samples_to_tick(map, smp, sr, &back_smp), MIDI_OK);
                ISO_CHECK(back_us <= t);
                ISO_CHECK(back_smp <= t);
            }
            midi_tempo_map_destroy(&map);
        }
    }

    /* 4. MPE pitch-bend & random mutated bytes PBT */
    {
        splitmix64_t rng = {UINT64_C(0x4D50455F47414D41)};
        int i;
        for (i = 0; i < 500; ++i) {
            uint8_t range = (uint8_t)sm64_bounded(&rng, 97u);
            uint16_t b1 = (uint16_t)sm64_bounded(&rng, MIDI_PITCH_BEND_MAX);
            uint16_t b2 = (uint16_t)(b1 + 1u + sm64_bounded(&rng, (uint64_t)(MIDI_PITCH_BEND_MAX - b1)));
            int64_t c1 = 0, c2 = 0;
            double hz = 0.0;
            uint8_t note = (uint8_t)sm64_bounded(&rng, 128u);
            ISO_CHECK_EQ_INT(midi_mpe_pitch_bend_cents_x1000(b1, range, &c1), MIDI_OK);
            ISO_CHECK_EQ_INT(midi_mpe_pitch_bend_cents_x1000(b2, range, &c2), MIDI_OK);
            ISO_CHECK(c2 >= c1);
            ISO_CHECK_EQ_INT(midi_mpe_note_frequency_hz(note, b1, range, 440.0, &hz), MIDI_OK);
            ISO_CHECK(hz > 0.0);
            if (range >= 1u) {
                uint16_t q = 0u;
                int32_t diff;
                ISO_CHECK_EQ_INT(midi_semitones_to_pitch_bend_14((double)c1 / 100000.0, range, &q), MIDI_OK);
                diff = (int32_t)q - (int32_t)b1;
                if (diff < 0) diff = -diff;
                ISO_CHECK(diff <= 1);
            }
        }
    }

    {
        splitmix64_t rng = {UINT64_C(0xDEAFBEEFCAFEBABE)};
        int i;
        for (i = 0; i < 1000; ++i) {
            size_t len = (size_t)sm64_bounded(&rng, 96u);
            uint8_t *buf = (uint8_t *)malloc(len == 0u ? 1u : len);
            size_t k;
            midi_vlq_decoded_t dec;
            midi_file_t *file = NULL;
            ISO_CHECK(buf != NULL);
            for (k = 0u; k < len; ++k) {
                buf[k] = (uint8_t)sm64_next(&rng);
            }
            if (len >= 14u && sm64_bounded(&rng, 2u) == 0u) {
                const uint8_t hdr[8] = {'M','T','h','d',0,0,0,6};
                memcpy(buf, hdr, 8u);
            }
            (void)midi_decode_vlq(buf, len, &dec);
            if (midi_parse_smf(buf, len, &file) == MIDI_OK) {
                midi_file_destroy(&file);
            }
            ISO_CHECK(file == NULL);
            free(buf);
        }
    }
}

int main(void) {
    test_warrant_examples();
    test_exact_heap_boundaries_and_null_guards();
    test_hostile_smf_and_limits();
    test_mpe_tempo_and_meta_guards();
    test_pbt_suites();
    return ISO_TEST_RESULT();
}
