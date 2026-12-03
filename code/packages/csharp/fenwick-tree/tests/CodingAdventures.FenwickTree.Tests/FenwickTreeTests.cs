using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using FenwickTreeType = CodingAdventures.FenwickTree.FenwickTree;

namespace CodingAdventures.FenwickTree.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="FenwickTreeType"/>.
/// Exercises construction, prefix/range/point queries, updates, order statistics,
/// and randomized brute-force equivalence without external test framework dependencies.
/// </summary>
public static class FenwickTreeTests
{
    private const double Epsilon = 1e-9;

    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain reports unusable standard output cleanly.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();

        suite.Add("fenwick-tree/construction-validates-size-and-tracks-length", _ =>
        {
            var empty = new FenwickTreeType(0);
            Expect(empty.Length).ToBe(0);
            Expect(empty.IsEmpty).ToBeTrue();
            Expect(empty.PrefixSum(0)).ToBe(0.0);

            var sized = new FenwickTreeType(5);
            Expect(sized.Length).ToBe(5);
            Expect(sized.IsEmpty).ToBeFalse();

            Expect(() => new FenwickTreeType(-1)).ToThrow<FenwickError>();
            return Verdict.Pass;
        });

        suite.Add("fenwick-tree/from-list-builds-expected-prefix-totals", _ =>
        {
            var tree = FenwickTreeType.FromList([3.0, 2.0, 1.0, 7.0, 4.0]);

            AssertClose(tree.PrefixSum(1), 3.0);
            AssertClose(tree.PrefixSum(2), 5.0);
            AssertClose(tree.PrefixSum(3), 6.0);
            AssertClose(tree.PrefixSum(4), 13.0);
            AssertClose(tree.PrefixSum(5), 17.0);
            return Verdict.Pass;
        });

        suite.Add("fenwick-tree/prefix-range-and-point-queries-match-expected-values", _ =>
        {
            var tree = FenwickTreeType.FromList([3.0, 2.0, 1.0, 7.0, 4.0]);

            AssertClose(tree.PrefixSum(0), 0.0);
            AssertClose(tree.RangeSum(1, 5), 17.0);
            AssertClose(tree.RangeSum(2, 4), 10.0);
            AssertClose(tree.PointQuery(4), 7.0);
            return Verdict.Pass;
        });

        suite.Add("fenwick-tree/update-applies-positive-and-negative-deltas", _ =>
        {
            var tree = FenwickTreeType.FromList([3.0, 2.0, 1.0, 7.0, 4.0]);

            tree.Update(3, 5.0);
            AssertClose(tree.PointQuery(3), 6.0);
            AssertClose(tree.PrefixSum(3), 11.0);

            tree.Update(2, -1.0);
            AssertClose(tree.PointQuery(2), 1.0);
            AssertClose(tree.PrefixSum(3), 10.0);
            return Verdict.Pass;
        });

        suite.Add("fenwick-tree/update-from-index-one-propagates-across-power-of-two-parents", _ =>
        {
            var tree = FenwickTreeType.FromList(new double[8]);

            tree.Update(1, 10.0);

            for (var index = 1; index <= 8; index++)
            {
                AssertClose(tree.PrefixSum(index), 10.0);
            }

            return Verdict.Pass;
        });

        suite.Add("fenwick-tree/query-operations-validate-bounds", _ =>
        {
            var tree = FenwickTreeType.FromList([1.0, 2.0, 3.0]);

            Expect(() => tree.PrefixSum(-1)).ToThrow<FenwickIndexOutOfRangeError>();
            Expect(() => tree.PrefixSum(4)).ToThrow<FenwickIndexOutOfRangeError>();
            Expect(() => tree.Update(0, 1.0)).ToThrow<FenwickIndexOutOfRangeError>();
            Expect(() => tree.RangeSum(0, 2)).ToThrow<FenwickIndexOutOfRangeError>();
            Expect(() => tree.PointQuery(4)).ToThrow<FenwickIndexOutOfRangeError>();
            Expect(() => tree.RangeSum(3, 1)).ToThrow<FenwickError>();
            return Verdict.Pass;
        });

        suite.Add("fenwick-tree/find-kth-matches-documented-examples-and-validation-rules", _ =>
        {
            var tree = FenwickTreeType.FromList([1.0, 2.0, 3.0, 4.0, 5.0]);

            Expect(tree.FindKth(1.0)).ToBe(1);
            Expect(tree.FindKth(2.0)).ToBe(2);
            Expect(tree.FindKth(3.0)).ToBe(2);
            Expect(tree.FindKth(4.0)).ToBe(3);
            Expect(tree.FindKth(10.0)).ToBe(4);
            Expect(tree.FindKth(11.0)).ToBe(5);

            Expect(() => tree.FindKth(0.0)).ToThrow<FenwickError>();
            Expect(() => tree.FindKth(100.0)).ToThrow<FenwickError>();
            Expect(() => new FenwickTreeType(0).FindKth(1.0)).ToThrow<FenwickEmptyTreeError>();
            return Verdict.Pass;
        });

        suite.Add("fenwick-tree/prefix-and-range-queries-match-brute-force-across-random-arrays", ctx =>
        {
            _ = ctx;
            var seed = 1337;

            static int Next(ref int state)
            {
                state = (int)(((long)state * 1103515245 + 12345) & 0x7fffffff);
                return state;
            }

            for (var run = 0; run < 120; run++)
            {
                var n = (Next(ref seed) % 30) + 1;
                var values = Enumerable.Range(0, n)
                    .Select(_ => (double)((Next(ref seed) % 101) - 50))
                    .ToArray();
                var tree = FenwickTreeType.FromList(values);

                for (var index = 1; index <= n; index++)
                {
                    AssertClose(tree.PrefixSum(index), BrutePrefix(values, index));
                }

                for (var left = 1; left <= n; left++)
                {
                    for (var right = left; right <= n; right++)
                    {
                        AssertClose(tree.RangeSum(left, right), BruteRange(values, left, right));
                    }
                }
            }

            return Verdict.Pass;
        });

        suite.Add("fenwick-tree/tree-stays-consistent-under-interleaved-updates-and-queries", ctx =>
        {
            _ = ctx;
            var seed = 99u;

            static uint Next(ref uint state)
            {
                state = state * 1664525u + 1013904223u;
                return state;
            }

            const int Size = 60;
            var values = Enumerable.Range(0, Size)
                .Select(_ => (double)((Next(ref seed) % 20) + 1))
                .ToArray();
            var tree = FenwickTreeType.FromList(values);

            for (var iteration = 0; iteration < 1200; iteration++)
            {
                if (Next(ref seed) % 10 < 4)
                {
                    var left = (int)(Next(ref seed) % Size) + 1;
                    var right = left + (int)(Next(ref seed) % (Size - left + 1));
                    AssertClose(tree.RangeSum(left, right), BruteRange(values, left, right));
                }
                else
                {
                    var index = (int)(Next(ref seed) % Size) + 1;
                    var delta = (double)((int)(Next(ref seed) % 41) - 20);
                    values[index - 1] += delta;
                    tree.Update(index, delta);
                }
            }

            return Verdict.Pass;
        });

        suite.Add("fenwick-tree/to-string-renders-logical-shape", _ =>
        {
            var tree = FenwickTreeType.FromList([1.0, 2.0, 3.0]);
            Expect(tree.ToString()).ToBe("FenwickTree(n=3, bit=[1, 3, 3])");
            return Verdict.Pass;
        });

        return suite;
    }

    private static void AssertClose(double actual, double expected) =>
        Expect(Math.Abs(actual - expected)).ToBeLessThan(Epsilon);

    private static double BrutePrefix(IReadOnlyList<double> values, int index) =>
        values.Take(index).Sum();

    private static double BruteRange(IReadOnlyList<double> values, int left, int right) =>
        values.Skip(left - 1).Take(right - left + 1).Sum();
}
