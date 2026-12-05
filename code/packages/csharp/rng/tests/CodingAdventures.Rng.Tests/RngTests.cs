using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Rng.Tests;

// RngTests.cs — Level 0 tests for Lcg, Xorshift64, and Pcg32
// ============================================================
//
// Three categories of tests for each generator:
//
//   1. Known-vector tests — verify the first three outputs for seed=1
//      against the reference Go implementation. These catch any arithmetic
//      error immediately.
//
//   2. Property tests — statistical properties that must hold regardless of
//      exact values: floats in [0,1), range bounds, u64 construction, etc.
//
//   3. Behavioural tests — seed=0 fixup for Xorshift64, determinism
//      (same seed → same sequence), independence (different seeds diverge).

public static class RngTestRunner
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
        }

        Suite suite = new();
        LcgTests.Register(suite);
        Xorshift64Tests.Register(suite);
        Pcg32Tests.Register(suite);
        ConformanceTests.Register(suite);
        return RunMain.Run(suite, args);
    }

    internal static void RegisterTest(Suite suite, string id, Action body) =>
        suite.Add(id, _ =>
        {
            try
            {
                body();
                return Verdict.Pass;
            }
            catch (AssertionFailedException ex)
            {
                return Verdict.Fail(ex.FailureId, ex.Message);
            }
        });
}

public static class LcgTests
{
    // Reference values computed from the Go implementation with seed=1.
    // LCG: [1817669548, 2187888307, 2784682393]
    private const uint LcgSeed1Out0 = 1817669548;
    private const uint LcgSeed1Out1 = 2187888307;
    private const uint LcgSeed1Out2 = 2784682393;

    internal static void Register(Suite suite)
    {
        RngTestRunner.RegisterTest(suite, "lcg/next-u32-known-vectors-seed1", NextU32_MatchesKnownVectors_Seed1);
        RngTestRunner.RegisterTest(suite, "lcg/next-u32-seed0-deterministic", NextU32_Seed0_IsDeterministic);
        RngTestRunner.RegisterTest(suite, "lcg/next-u32-different-seeds-diverge", NextU32_DifferentSeeds_ProduceDifferentSequences);
        RngTestRunner.RegisterTest(suite, "lcg/next-u64-hi-lo-combination-seed1", NextU64_EqualsHiLoCombination_Seed1);
        RngTestRunner.RegisterTest(suite, "lcg/next-float-unit-interval", NextFloat_IsInUnitInterval);
        RngTestRunner.RegisterTest(suite, "lcg/next-float-spans-both-halves-seed1", NextFloat_SpansBothHalves_Seed1);
        RngTestRunner.RegisterTest(suite, "lcg/next-int-in-range-within-bounds", NextIntInRange_StaysWithinBounds);
        RngTestRunner.RegisterTest(suite, "lcg/next-int-in-range-covers-1-to-6", NextIntInRange_CoversAllValues_1to6);
        RngTestRunner.RegisterTest(suite, "lcg/next-int-in-range-single-value", NextIntInRange_SingleValueRange_AlwaysReturnsThatValue);
        RngTestRunner.RegisterTest(suite, "lcg/next-int-in-range-negative-range", NextIntInRange_NegativeRange_WorksCorrectly);
    }

    private static void NextU32_MatchesKnownVectors_Seed1()
    {
        var g = new Lcg(1);
        Expect(g.NextU32()).ToBe(LcgSeed1Out0);
        Expect(g.NextU32()).ToBe(LcgSeed1Out1);
        Expect(g.NextU32()).ToBe(LcgSeed1Out2);
    }

    private static void NextU32_Seed0_IsDeterministic()
    {
        var a = new Lcg(0);
        var b = new Lcg(0);
        for (int i = 0; i < 10; i++)
        {
            Expect(b.NextU32()).ToBe(a.NextU32());
        }
    }

    private static void NextU32_DifferentSeeds_ProduceDifferentSequences()
    {
        var a = new Lcg(1);
        var b = new Lcg(2);
        Expect(b.NextU32()).Not.ToBe(a.NextU32());
    }

    private static void NextU64_EqualsHiLoCombination_Seed1()
    {
        // NextU64 must compose two NextU32 calls as (hi << 32) | lo.
        var g1 = new Lcg(1);
        ulong u64 = g1.NextU64();

        var g2 = new Lcg(1);
        ulong hi = (ulong)g2.NextU32();
        ulong lo = (ulong)g2.NextU32();
        Expect(u64).ToBe((hi << 32) | lo);
    }

    private static void NextFloat_IsInUnitInterval()
    {
        var g = new Lcg(42);
        for (int i = 0; i < 1000; i++)
        {
            double f = g.NextFloat();
            Expect(f).ToBeGreaterThanOrEqual(0.0);
            Expect(f).ToBeLessThan(1.0);
        }
    }

    private static void NextFloat_SpansBothHalves_Seed1()
    {
        // A healthy sequence should contain values both below and above 0.5.
        var g = new Lcg(1);
        bool sawLow = false, sawHigh = false;
        for (int i = 0; i < 100; i++)
        {
            double f = g.NextFloat();
            if (f < 0.5) sawLow = true;
            if (f >= 0.5) sawHigh = true;
        }
        Expect(sawLow && sawHigh).ToBeTrue();
    }

    private static void NextIntInRange_StaysWithinBounds()
    {
        var g = new Lcg(7);
        for (int i = 0; i < 1000; i++)
        {
            long v = g.NextIntInRange(1, 6);
            Expect(v).ToBeGreaterThanOrEqual(1L);
            Expect(v).ToBeLessThanOrEqual(6L);
        }
    }

    private static void NextIntInRange_CoversAllValues_1to6()
    {
        var g = new Lcg(0);
        var seen = new HashSet<long>();
        for (int i = 0; i < 10000; i++)
        {
            seen.Add(g.NextIntInRange(1, 6));
        }
        for (long v = 1; v <= 6; v++)
        {
            Expect(seen).ToContain(v);
        }
    }

    private static void NextIntInRange_SingleValueRange_AlwaysReturnsThatValue()
    {
        var g = new Lcg(123);
        for (int i = 0; i < 20; i++)
        {
            Expect(g.NextIntInRange(42, 42)).ToBe(42L);
        }
    }

    private static void NextIntInRange_NegativeRange_WorksCorrectly()
    {
        var g = new Lcg(5);
        for (int i = 0; i < 500; i++)
        {
            long v = g.NextIntInRange(-10, -1);
            Expect(v).ToBeGreaterThanOrEqual(-10L);
            Expect(v).ToBeLessThanOrEqual(-1L);
        }
    }
}

public static class Xorshift64Tests
{
    // Reference values from Go implementation with seed=1.
    // Xorshift64: [1082269761, 201397313, 1854285353]
    private const uint XorSeed1Out0 = 1082269761;
    private const uint XorSeed1Out1 = 201397313;
    private const uint XorSeed1Out2 = 1854285353;

    internal static void Register(Suite suite)
    {
        RngTestRunner.RegisterTest(suite, "xorshift64/next-u32-known-vectors-seed1", NextU32_MatchesKnownVectors_Seed1);
        RngTestRunner.RegisterTest(suite, "xorshift64/seed0-replaced-with-1", Seed0_IsReplacedWith1_ProducingSameSequenceAsSeed1);
        RngTestRunner.RegisterTest(suite, "xorshift64/next-u32-deterministic-same-seed", NextU32_Deterministic_SameSeed);
        RngTestRunner.RegisterTest(suite, "xorshift64/next-u64-hi-lo-combination", NextU64_EqualsHiLoCombination);
        RngTestRunner.RegisterTest(suite, "xorshift64/next-float-unit-interval", NextFloat_IsInUnitInterval);
        RngTestRunner.RegisterTest(suite, "xorshift64/next-int-in-range-within-bounds", NextIntInRange_StaysWithinBounds_LargeRange);
        RngTestRunner.RegisterTest(suite, "xorshift64/next-int-in-range-covers-1-to-6", NextIntInRange_CoversAllValues_1to6);
        RngTestRunner.RegisterTest(suite, "xorshift64/next-int-in-range-single-value", NextIntInRange_SingleValueRange);
    }

    private static void NextU32_MatchesKnownVectors_Seed1()
    {
        var g = new Xorshift64(1);
        Expect(g.NextU32()).ToBe(XorSeed1Out0);
        Expect(g.NextU32()).ToBe(XorSeed1Out1);
        Expect(g.NextU32()).ToBe(XorSeed1Out2);
    }

    private static void Seed0_IsReplacedWith1_ProducingSameSequenceAsSeed1()
    {
        // Seed 0 is a fixed point; we normalise it to 1.
        var g0 = new Xorshift64(0);
        var g1 = new Xorshift64(1);
        Expect(g0.NextU32()).ToBe(g1.NextU32());
        Expect(g0.NextU32()).ToBe(g1.NextU32());
    }

    private static void NextU32_Deterministic_SameSeed()
    {
        var a = new Xorshift64(99);
        var b = new Xorshift64(99);
        for (int i = 0; i < 20; i++)
        {
            Expect(b.NextU32()).ToBe(a.NextU32());
        }
    }

    private static void NextU64_EqualsHiLoCombination()
    {
        var g1 = new Xorshift64(17);
        ulong u64 = g1.NextU64();

        var g2 = new Xorshift64(17);
        ulong hi = (ulong)g2.NextU32();
        ulong lo = (ulong)g2.NextU32();
        Expect(u64).ToBe((hi << 32) | lo);
    }

    private static void NextFloat_IsInUnitInterval()
    {
        var g = new Xorshift64(42);
        for (int i = 0; i < 1000; i++)
        {
            double f = g.NextFloat();
            Expect(f).ToBeGreaterThanOrEqual(0.0);
            Expect(f).ToBeLessThan(1.0);
        }
    }

    private static void NextIntInRange_StaysWithinBounds_LargeRange()
    {
        var g = new Xorshift64(3);
        for (int i = 0; i < 1000; i++)
        {
            long v = g.NextIntInRange(0, 99);
            Expect(v).ToBeGreaterThanOrEqual(0L);
            Expect(v).ToBeLessThanOrEqual(99L);
        }
    }

    private static void NextIntInRange_CoversAllValues_1to6()
    {
        var g = new Xorshift64(0);
        var seen = new HashSet<long>();
        for (int i = 0; i < 10000; i++)
        {
            seen.Add(g.NextIntInRange(1, 6));
        }
        for (long v = 1; v <= 6; v++)
        {
            Expect(seen).ToContain(v);
        }
    }

    private static void NextIntInRange_SingleValueRange()
    {
        var g = new Xorshift64(7);
        for (int i = 0; i < 20; i++)
        {
            Expect(g.NextIntInRange(-5, -5)).ToBe(-5L);
        }
    }
}

public static class Pcg32Tests
{
    // Reference values from Go implementation with seed=1.
    // PCG32: [1412771199, 1791099446, 124312908]
    private const uint PcgSeed1Out0 = 1412771199;
    private const uint PcgSeed1Out1 = 1791099446;
    private const uint PcgSeed1Out2 = 124312908;

    internal static void Register(Suite suite)
    {
        RngTestRunner.RegisterTest(suite, "pcg32/next-u32-known-vectors-seed1", NextU32_MatchesKnownVectors_Seed1);
        RngTestRunner.RegisterTest(suite, "pcg32/next-u32-seed0-deterministic", NextU32_Seed0_IsDeterministic);
        RngTestRunner.RegisterTest(suite, "pcg32/next-u32-different-seeds-diverge", NextU32_DifferentSeeds_DifferentFirstOutput);
        RngTestRunner.RegisterTest(suite, "pcg32/next-u64-hi-lo-combination", NextU64_EqualsHiLoCombination);
        RngTestRunner.RegisterTest(suite, "pcg32/next-float-unit-interval", NextFloat_IsInUnitInterval);
        RngTestRunner.RegisterTest(suite, "pcg32/next-float-spans-both-halves", NextFloat_SpansBothHalves_LongRun);
        RngTestRunner.RegisterTest(suite, "pcg32/next-int-in-range-within-bounds", NextIntInRange_StaysWithinBounds);
        RngTestRunner.RegisterTest(suite, "pcg32/next-int-in-range-covers-1-to-6", NextIntInRange_CoversAllValues_1to6);
        RngTestRunner.RegisterTest(suite, "pcg32/next-int-in-range-single-value", NextIntInRange_SingleValueRange);
        RngTestRunner.RegisterTest(suite, "pcg32/next-int-in-range-negative-range", NextIntInRange_NegativeRange);
        RngTestRunner.RegisterTest(suite, "pcg32/all-three-generators-produce-different-outputs", AllThreeGenerators_ProduceDifferentOutputsForSameSeed);
    }

    private static void NextU32_MatchesKnownVectors_Seed1()
    {
        var g = new Pcg32(1);
        Expect(g.NextU32()).ToBe(PcgSeed1Out0);
        Expect(g.NextU32()).ToBe(PcgSeed1Out1);
        Expect(g.NextU32()).ToBe(PcgSeed1Out2);
    }

    private static void NextU32_Seed0_IsDeterministic()
    {
        var a = new Pcg32(0);
        var b = new Pcg32(0);
        for (int i = 0; i < 10; i++)
        {
            Expect(b.NextU32()).ToBe(a.NextU32());
        }
    }

    private static void NextU32_DifferentSeeds_DifferentFirstOutput()
    {
        var a = new Pcg32(1);
        var b = new Pcg32(2);
        Expect(b.NextU32()).Not.ToBe(a.NextU32());
    }

    private static void NextU64_EqualsHiLoCombination()
    {
        var g1 = new Pcg32(55);
        ulong u64 = g1.NextU64();

        var g2 = new Pcg32(55);
        ulong hi = (ulong)g2.NextU32();
        ulong lo = (ulong)g2.NextU32();
        Expect(u64).ToBe((hi << 32) | lo);
    }

    private static void NextFloat_IsInUnitInterval()
    {
        var g = new Pcg32(42);
        for (int i = 0; i < 1000; i++)
        {
            double f = g.NextFloat();
            Expect(f).ToBeGreaterThanOrEqual(0.0);
            Expect(f).ToBeLessThan(1.0);
        }
    }

    private static void NextFloat_SpansBothHalves_LongRun()
    {
        var g = new Pcg32(1);
        bool sawLow = false, sawHigh = false;
        for (int i = 0; i < 100; i++)
        {
            double f = g.NextFloat();
            if (f < 0.5) sawLow = true;
            if (f >= 0.5) sawHigh = true;
        }
        Expect(sawLow && sawHigh).ToBeTrue();
    }

    private static void NextIntInRange_StaysWithinBounds()
    {
        var g = new Pcg32(9);
        for (int i = 0; i < 1000; i++)
        {
            long v = g.NextIntInRange(1, 6);
            Expect(v).ToBeGreaterThanOrEqual(1L);
            Expect(v).ToBeLessThanOrEqual(6L);
        }
    }

    private static void NextIntInRange_CoversAllValues_1to6()
    {
        var g = new Pcg32(0);
        var seen = new HashSet<long>();
        for (int i = 0; i < 10000; i++)
        {
            seen.Add(g.NextIntInRange(1, 6));
        }
        for (long v = 1; v <= 6; v++)
        {
            Expect(seen).ToContain(v);
        }
    }

    private static void NextIntInRange_SingleValueRange()
    {
        var g = new Pcg32(111);
        for (int i = 0; i < 20; i++)
        {
            Expect(g.NextIntInRange(100, 100)).ToBe(100L);
        }
    }

    private static void NextIntInRange_NegativeRange()
    {
        var g = new Pcg32(22);
        for (int i = 0; i < 500; i++)
        {
            long v = g.NextIntInRange(-20, -10);
            Expect(v).ToBeGreaterThanOrEqual(-20L);
            Expect(v).ToBeLessThanOrEqual(-10L);
        }
    }

    // Cross-generator sanity: all three should produce different sequences
    // from the same seed (they use different algorithms).
    private static void AllThreeGenerators_ProduceDifferentOutputsForSameSeed()
    {
        var lcg = new Lcg(1);
        var xor = new Xorshift64(1);
        var pcg = new Pcg32(1);

        uint lcgVal = lcg.NextU32();
        uint xorVal = xor.NextU32();
        uint pcgVal = pcg.NextU32();

        // They should all be different (this is essentially guaranteed by design).
        Expect(xorVal).Not.ToBe(lcgVal);
        Expect(pcgVal).Not.ToBe(xorVal);
        Expect(pcgVal).Not.ToBe(lcgVal);
    }
}
