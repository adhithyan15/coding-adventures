using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.HyperLogLog.Tests;

public static class HyperLogLogTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        Register(suite);
        return RunMain.Run(suite, args);
    }

    private static void Check(Suite suite, string id, Action body)
    {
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

    public static void Register(Suite suite)
    {
        Check(suite, "hyperloglog/starts-empty", () =>
        {
            var hll = new HyperLogLog();
            Expect(hll.Count()).ToBe(0);
            Expect(hll.Len()).ToBe(0);
        });

        Check(suite, "hyperloglog/ignores-duplicates-and-grows-for-unique-values", () =>
        {
            var hll = new HyperLogLog();
            for (var i = 0; i < 1000; i++)
            {
                hll.Add("same");
            }

            Expect(hll.Count()).ToBeLessThan(10);

            var spread = new HyperLogLog();
            for (var i = 0; i < 1000; i++)
            {
                spread.Add($"item-{i}");
            }

            Expect(spread.Count()).ToBeGreaterThanOrEqual(800);
            Expect(spread.Count()).ToBeLessThanOrEqual(1200);
        });

        Check(suite, "hyperloglog/merges-sketches-with-same-precision", () =>
        {
            var left = new HyperLogLog(10);
            var right = new HyperLogLog(10);
            for (var i = 0; i < 200; i++)
            {
                left.Add($"left-{i}");
                right.Add($"right-{i}");
            }

            var merged = left.Merge(right);
            Expect(merged.Count()).ToBeGreaterThanOrEqual(left.Count());
            Expect(merged.Count()).ToBeGreaterThanOrEqual(right.Count());
        });

        Check(suite, "hyperloglog/rejects-precision-mismatches", () =>
        {
            var left = new HyperLogLog(10);
            var right = new HyperLogLog(14);
            Expect(left.TryMerge(right)).ToBeNull();
            Expect(() => left.Merge(right)).ToThrow<HyperLogLogError>();
        });

        Check(suite, "hyperloglog/exposes-helper-math", () =>
        {
            Expect(HyperLogLog.MemoryBytes(14)).ToBe(12288);
            Expect(HyperLogLog.OptimalPrecision(0.01)).ToBe(14);
            Expect(HyperLogLog.ErrorRateForPrecision(14)).ToBeGreaterThan(0.008);
        });

        Check(suite, "hyperloglog/supports-construction-cloning-and-representation", () =>
        {
            Expect(() => new HyperLogLog(2)).ToThrow<HyperLogLogError>();
            Expect(HyperLogLog.TryWithPrecision(99)).ToBeNull();

            var first = HyperLogLog.WithPrecision(8);
            first.AddBytes([1, 2, 3]);
            first.Add(true).Add(123).Add(new { Name = "sample" });

            var clone = first.Clone();

            Expect(first.Equals(clone)).ToBeTrue();
            Expect(first.Equals((object)clone)).ToBeTrue();
            Expect(first.GetHashCode()).ToBe(clone.GetHashCode());
            Expect(first.Precision()).ToBe(8);
            Expect(first.NumRegisters()).ToBe(256);
            Expect(first.ToString()).ToContain("precision=8");
        });
    }
}
