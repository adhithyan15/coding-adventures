// rng_test.dart — Tests for Lcg, Xorshift64, and Pcg32
// =====================================================
//
// Three categories:
//
//   1. Known-vector tests — first three outputs for seed=1 must exactly match
//      the reference Go implementation. These catch arithmetic bugs instantly.
//
//   2. Property tests — output range, float bounds, u64 construction, etc.
//
//   3. Behavioural tests — seed=0 fixup for Xorshift64, determinism,
//      independence across different seeds.

import 'dart:io';

import 'package:coding_adventures_rng/coding_adventures_rng.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    // ─── LCG ────────────────────────────────────────────────────────────────
    ..add('lcg/nextU32_matches_known_vectors_for_seed_1', (ctx) {
      final g = Lcg(1);
      expect(g.nextU32()).toEqual(1817669548);
      expect(g.nextU32()).toEqual(2187888307);
      expect(g.nextU32()).toEqual(2784682393);
      return const Pass();
    })
    ..add('lcg/nextU32_is_deterministic_for_same_seed', (ctx) {
      final a = Lcg(0);
      final b = Lcg(0);
      for (var i = 0; i < 20; i++) {
        expect(a.nextU32()).toEqual(b.nextU32());
      }
      return const Pass();
    })
    ..add('lcg/different_seeds_produce_different_first_outputs', (ctx) {
      final a = Lcg(1);
      final b = Lcg(2);
      expect(a.nextU32()).not.toEqual(b.nextU32());
      return const Pass();
    })
    ..add('lcg/nextU32_output_stays_in_0_to_2_pow_32', (ctx) {
      final g = Lcg(42);
      for (var i = 0; i < 1000; i++) {
        final v = g.nextU32();
        expect(v).toBeGreaterThanOrEqual(0);
        expect(v).toBeLessThan(0x100000000);
      }
      return const Pass();
    })
    ..add('lcg/nextU64_equals_hi_lo_from_two_nextU32_calls', (ctx) {
      final g1 = Lcg(1);
      final u64 = g1.nextU64();

      final g2 = Lcg(1);
      final hi = g2.nextU32();
      final lo = g2.nextU32();
      expect(u64).toEqual((hi << 32) | lo);
      return const Pass();
    })
    ..add('lcg/nextFloat_returns_values_in_0_to_1', (ctx) {
      final g = Lcg(7);
      for (var i = 0; i < 1000; i++) {
        final f = g.nextFloat();
        expect(f).toBeGreaterThanOrEqual(0.0);
        expect(f).toBeLessThan(1.0);
      }
      return const Pass();
    })
    ..add('lcg/nextFloat_spans_both_halves_of_0_to_1', (ctx) {
      final g = Lcg(1);
      var sawLow = false;
      var sawHigh = false;
      for (var i = 0; i < 200; i++) {
        final f = g.nextFloat();
        if (f < 0.5) sawLow = true;
        if (f >= 0.5) sawHigh = true;
      }
      expect(sawLow && sawHigh).toBeTruthy();
      return const Pass();
    })
    ..add('lcg/nextIntInRange_1_to_6_stays_within_bounds', (ctx) {
      final g = Lcg(9);
      for (var i = 0; i < 1000; i++) {
        final v = g.nextIntInRange(1, 6);
        expect(v).toBeGreaterThanOrEqual(1);
        expect(v).toBeLessThanOrEqual(6);
      }
      return const Pass();
    })
    ..add('lcg/nextIntInRange_1_to_6_covers_all_six_values', (ctx) {
      final g = Lcg(0);
      final seen = <int>{};
      for (var i = 0; i < 10000; i++) {
        seen.add(g.nextIntInRange(1, 6));
      }
      for (var v = 1; v <= 6; v++) {
        expect(seen.contains(v)).toBeTruthy();
      }
      return const Pass();
    })
    ..add('lcg/nextIntInRange_42_to_42_always_returns_42', (ctx) {
      final g = Lcg(5);
      for (var i = 0; i < 20; i++) {
        expect(g.nextIntInRange(42, 42)).toEqual(42);
      }
      return const Pass();
    })
    ..add('lcg/nextIntInRange_works_with_negative_range', (ctx) {
      final g = Lcg(3);
      for (var i = 0; i < 500; i++) {
        final v = g.nextIntInRange(-10, -1);
        expect(v).toBeGreaterThanOrEqual(-10);
        expect(v).toBeLessThanOrEqual(-1);
      }
      return const Pass();
    })
    // ─── Xorshift64 ─────────────────────────────────────────────────────────
    ..add('xorshift64/nextU32_matches_known_vectors_for_seed_1', (ctx) {
      final g = Xorshift64(1);
      expect(g.nextU32()).toEqual(1082269761);
      expect(g.nextU32()).toEqual(201397313);
      expect(g.nextU32()).toEqual(1854285353);
      return const Pass();
    })
    ..add('xorshift64/seed_0_replaced_with_1_matching_seed_1', (ctx) {
      final g0 = Xorshift64(0);
      final g1 = Xorshift64(1);
      expect(g0.nextU32()).toEqual(g1.nextU32());
      expect(g0.nextU32()).toEqual(g1.nextU32());
      return const Pass();
    })
    ..add('xorshift64/nextU32_is_deterministic_for_same_seed', (ctx) {
      final a = Xorshift64(99);
      final b = Xorshift64(99);
      for (var i = 0; i < 20; i++) {
        expect(a.nextU32()).toEqual(b.nextU32());
      }
      return const Pass();
    })
    ..add('xorshift64/nextU32_output_stays_in_0_to_2_pow_32', (ctx) {
      final g = Xorshift64(42);
      for (var i = 0; i < 1000; i++) {
        final v = g.nextU32();
        expect(v).toBeGreaterThanOrEqual(0);
        expect(v).toBeLessThan(0x100000000);
      }
      return const Pass();
    })
    ..add('xorshift64/nextU64_equals_hi_lo', (ctx) {
      final g1 = Xorshift64(17);
      final u64 = g1.nextU64();

      final g2 = Xorshift64(17);
      final hi = g2.nextU32();
      final lo = g2.nextU32();
      expect(u64).toEqual((hi << 32) | lo);
      return const Pass();
    })
    ..add('xorshift64/nextFloat_returns_values_in_0_to_1', (ctx) {
      final g = Xorshift64(13);
      for (var i = 0; i < 1000; i++) {
        final f = g.nextFloat();
        expect(f).toBeGreaterThanOrEqual(0.0);
        expect(f).toBeLessThan(1.0);
      }
      return const Pass();
    })
    ..add('xorshift64/nextIntInRange_0_to_99_stays_within_bounds', (ctx) {
      final g = Xorshift64(3);
      for (var i = 0; i < 1000; i++) {
        final v = g.nextIntInRange(0, 99);
        expect(v).toBeGreaterThanOrEqual(0);
        expect(v).toBeLessThanOrEqual(99);
      }
      return const Pass();
    })
    ..add('xorshift64/nextIntInRange_1_to_6_covers_all_six_values', (ctx) {
      final g = Xorshift64(0);
      final seen = <int>{};
      for (var i = 0; i < 10000; i++) {
        seen.add(g.nextIntInRange(1, 6));
      }
      for (var v = 1; v <= 6; v++) {
        expect(seen.contains(v)).toBeTruthy();
      }
      return const Pass();
    })
    ..add('xorshift64/nextIntInRange_minus_5_to_minus_5_returns_minus_5', (
      ctx,
    ) {
      final g = Xorshift64(7);
      for (var i = 0; i < 20; i++) {
        expect(g.nextIntInRange(-5, -5)).toEqual(-5);
      }
      return const Pass();
    })
    // ─── Pcg32 ──────────────────────────────────────────────────────────────
    ..add('pcg32/nextU32_matches_known_vectors_for_seed_1', (ctx) {
      final g = Pcg32(1);
      expect(g.nextU32()).toEqual(1412771199);
      expect(g.nextU32()).toEqual(1791099446);
      expect(g.nextU32()).toEqual(124312908);
      return const Pass();
    })
    ..add('pcg32/nextU32_is_deterministic_for_same_seed', (ctx) {
      final a = Pcg32(0);
      final b = Pcg32(0);
      for (var i = 0; i < 20; i++) {
        expect(a.nextU32()).toEqual(b.nextU32());
      }
      return const Pass();
    })
    ..add('pcg32/different_seeds_produce_different_first_outputs', (ctx) {
      final a = Pcg32(1);
      final b = Pcg32(2);
      expect(a.nextU32()).not.toEqual(b.nextU32());
      return const Pass();
    })
    ..add('pcg32/nextU32_output_stays_in_0_to_2_pow_32', (ctx) {
      final g = Pcg32(42);
      for (var i = 0; i < 1000; i++) {
        final v = g.nextU32();
        expect(v).toBeGreaterThanOrEqual(0);
        expect(v).toBeLessThan(0x100000000);
      }
      return const Pass();
    })
    ..add('pcg32/nextU64_equals_hi_lo', (ctx) {
      final g1 = Pcg32(55);
      final u64 = g1.nextU64();

      final g2 = Pcg32(55);
      final hi = g2.nextU32();
      final lo = g2.nextU32();
      expect(u64).toEqual((hi << 32) | lo);
      return const Pass();
    })
    ..add('pcg32/nextFloat_returns_values_in_0_to_1', (ctx) {
      final g = Pcg32(42);
      for (var i = 0; i < 1000; i++) {
        final f = g.nextFloat();
        expect(f).toBeGreaterThanOrEqual(0.0);
        expect(f).toBeLessThan(1.0);
      }
      return const Pass();
    })
    ..add('pcg32/nextFloat_spans_both_halves_of_0_to_1', (ctx) {
      final g = Pcg32(1);
      var sawLow = false;
      var sawHigh = false;
      for (var i = 0; i < 100; i++) {
        final f = g.nextFloat();
        if (f < 0.5) sawLow = true;
        if (f >= 0.5) sawHigh = true;
      }
      expect(sawLow && sawHigh).toBeTruthy();
      return const Pass();
    })
    ..add('pcg32/nextIntInRange_1_to_6_stays_within_bounds', (ctx) {
      final g = Pcg32(9);
      for (var i = 0; i < 1000; i++) {
        final v = g.nextIntInRange(1, 6);
        expect(v).toBeGreaterThanOrEqual(1);
        expect(v).toBeLessThanOrEqual(6);
      }
      return const Pass();
    })
    ..add('pcg32/nextIntInRange_1_to_6_covers_all_six_values', (ctx) {
      final g = Pcg32(0);
      final seen = <int>{};
      for (var i = 0; i < 10000; i++) {
        seen.add(g.nextIntInRange(1, 6));
      }
      for (var v = 1; v <= 6; v++) {
        expect(seen.contains(v)).toBeTruthy();
      }
      return const Pass();
    })
    ..add('pcg32/nextIntInRange_100_to_100_always_returns_100', (ctx) {
      final g = Pcg32(111);
      for (var i = 0; i < 20; i++) {
        expect(g.nextIntInRange(100, 100)).toEqual(100);
      }
      return const Pass();
    })
    ..add('pcg32/nextIntInRange_works_with_negative_range', (ctx) {
      final g = Pcg32(22);
      for (var i = 0; i < 500; i++) {
        final v = g.nextIntInRange(-20, -10);
        expect(v).toBeGreaterThanOrEqual(-20);
        expect(v).toBeLessThanOrEqual(-10);
      }
      return const Pass();
    })
    ..add('pcg32/all_three_generators_produce_different_first_outputs', (ctx) {
      final lcg = Lcg(1);
      final xor = Xorshift64(1);
      final pcg = Pcg32(1);
      final a = lcg.nextU32();
      final b = xor.nextU32();
      final c = pcg.nextU32();
      expect(a).not.toEqual(b);
      expect(b).not.toEqual(c);
      expect(a).not.toEqual(c);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
