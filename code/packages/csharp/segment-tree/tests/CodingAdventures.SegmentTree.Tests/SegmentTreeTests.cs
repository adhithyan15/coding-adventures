using System.Text;
using CodingAdventures.SegmentTree;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.SegmentTree.Tests;

public static class SegmentTreeTests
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
        Register(suite, "empty-tree-metadata-and-rejects-operations", EmptyTreeHasMetadataAndRejectsOperations);
        Register(suite, "single-element-trees-query-and-update", SingleElementTreesQueryAndUpdate);
        Register(suite, "sum-tree-matches-spec-example-and-updates", SumTreeMatchesSpecExampleAndUpdates);
        Register(suite, "sum-tree-all-ranges-match-brute-force", SumTreeAllRangesMatchBruteForce);
        Register(suite, "min-tree-all-ranges-and-updates-match-brute-force", MinTreeAllRangesAndUpdatesMatchBruteForce);
        Register(suite, "max-tree-all-ranges-and-updates-match-brute-force", MaxTreeAllRangesAndUpdatesMatchBruteForce);
        Register(suite, "gcd-tree-all-ranges-match-brute-force", GcdTreeAllRangesMatchBruteForce);
        Register(suite, "non-power-of-two-and-multiple-updates-stay-consistent", NonPowerOfTwoAndMultipleUpdatesStayConsistent);
        Register(suite, "invalid-ranges-and-indices-throw", InvalidRangesAndIndicesThrow);
        Register(suite, "custom-combine-supports-product-and-bitwise-or", CustomCombineSupportsProductAndBitwiseOr);
        Register(suite, "random-stress-matches-reference-array", RandomStressMatchesReferenceArray);
        Register(suite, "constructors-validate-null-arguments-and-tostring", ConstructorsValidateNullArgumentsAndToStringReportsMetadata);
        return RunMain.Run(suite, args);
    }

    private static void Register(Suite suite, string id, Action body) =>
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

    private static void EmptyTreeHasMetadataAndRejectsOperations()
    {
        var tree = SegmentTree<int>.SumTree(Array.Empty<int>());

        Expect(tree.Size).ToBe(0);
        Expect(tree.Count).ToBe(0);
        Expect(tree.IsEmpty).ToBeTrue();
        Expect(tree.ToList()).ToHaveLength(0);
        Expect(() => tree.Query(0, 0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => tree.Update(0, 1)).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void SingleElementTreesQueryAndUpdate()
    {
        var sum = SegmentTree<int>.SumTree(new[] { 42 });
        var min = SegmentTree<int>.MinTree(new[] { -7 });
        var max = SegmentTree<int>.MaxTree(new[] { 99 });

        Expect(sum.Query(0, 0)).ToBe(42);
        Expect(min.Query(0, 0)).ToBe(-7);
        Expect(max.Query(0, 0)).ToBe(99);
        sum.Update(0, 55);
        Expect(sum.Query(0, 0)).ToBe(55);
    }

    private static void SumTreeMatchesSpecExampleAndUpdates()
    {
        var values = new[] { 2, 1, 5, 3, 4 };
        var tree = SegmentTree<int>.SumTree(values);

        Expect(tree.Query(0, 4)).ToBe(15);
        Expect(tree.Query(1, 3)).ToBe(9);
        Expect(tree.Query(0, 1)).ToBe(3);
        Expect(tree.Query(3, 4)).ToBe(7);
        Expect(tree.Query(2, 2)).ToBe(5);

        tree.Update(2, 7);

        Expect(tree.Query(1, 3)).ToBe(11);
        Expect(tree.Query(0, 4)).ToBe(17);
        Expect(tree.ToList()).ToEqual(new[] { 2, 1, 7, 3, 4 });
    }

    private static void SumTreeAllRangesMatchBruteForce()
    {
        var values = new[] { -3, 1, -4, 1, 5, -9, 2, 6 };
        var tree = SegmentTree<int>.SumTree(values);

        AssertAllRanges(values, tree, BruteSum);
    }

    private static void MinTreeAllRangesAndUpdatesMatchBruteForce()
    {
        var values = new[] { 5, 3, 7, 1, 9, 2 };
        var tree = SegmentTree<int>.MinTree(values);

        AssertAllRanges(values, tree, BruteMin);
        values[3] = 10;
        tree.Update(3, 10);
        Expect(tree.Query(0, 5)).ToBe(2);
        AssertAllRanges(values, tree, BruteMin);
    }

    private static void MaxTreeAllRangesAndUpdatesMatchBruteForce()
    {
        var values = new[] { 3, -1, 4, 1, 5, 9, 2, 6 };
        var tree = SegmentTree<int>.MaxTree(values);

        AssertAllRanges(values, tree, BruteMax);
        values[2] = 100;
        tree.Update(2, 100);
        Expect(tree.Query(0, 7)).ToBe(100);
        Expect(tree.Query(1, 3)).ToBe(100);
        AssertAllRanges(values, tree, BruteMax);
    }

    private static void GcdTreeAllRangesMatchBruteForce()
    {
        var values = new[] { 12, 8, 6, 4, 9 };
        var tree = SegmentTree<int>.GcdTree(values);

        Expect(tree.Query(0, 2)).ToBe(2);
        Expect(tree.Query(1, 4)).ToBe(1);
        Expect(tree.Query(0, 1)).ToBe(4);
        AssertAllRanges(values, tree, BruteGcd);
    }

    private static void NonPowerOfTwoAndMultipleUpdatesStayConsistent()
    {
        var values = new[] { 1, 2, 3, 4, 5, 6, 7 };
        var tree = SegmentTree<int>.SumTree(values);

        Expect(tree.Query(0, 6)).ToBe(28);
        Expect(tree.Query(1, 3)).ToBe(9);
        values[0] = 10;
        values[6] = 20;
        values[2] = 0;
        tree.Update(0, 10);
        tree.Update(6, 20);
        tree.Update(2, 0);
        Expect(tree.ToList()).ToEqual(values);
        AssertAllRanges(values, tree, BruteSum);
    }

    private static void InvalidRangesAndIndicesThrow()
    {
        var tree = SegmentTree<int>.SumTree(new[] { 1, 2, 3 });

        Expect(() => tree.Query(2, 1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => tree.Query(-1, 2)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => tree.Query(0, 3)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => tree.Update(-1, 5)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => tree.Update(3, 5)).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void CustomCombineSupportsProductAndBitwiseOr()
    {
        var product = new SegmentTree<int>(new[] { 2, 3, 4, 5 }, static (a, b) => a * b, 1);
        Expect(product.Query(0, 3)).ToBe(120);
        Expect(product.Query(0, 2)).ToBe(24);
        Expect(product.Query(2, 3)).ToBe(20);

        var bitwiseOr = new SegmentTree<int>(new[] { 0b0001, 0b0010, 0b0100, 0b1000 }, static (a, b) => a | b, 0);
        Expect(bitwiseOr.Query(0, 3)).ToBe(0b1111);
        Expect(bitwiseOr.Query(0, 1)).ToBe(0b0011);
        Expect(bitwiseOr.Query(1, 2)).ToBe(0b0110);
    }

    private static void RandomStressMatchesReferenceArray()
    {
        var random = new Random(12345);
        var values = Enumerable.Range(0, 200).Select(_ => random.Next(1000) - 500).ToArray();
        var sum = SegmentTree<int>.SumTree(values);
        var min = SegmentTree<int>.MinTree(values);
        var max = SegmentTree<int>.MaxTree(values);

        for (var i = 0; i < 50; i++)
        {
            var left = random.Next(values.Length);
            var right = left + random.Next(values.Length - left);
            Expect(sum.Query(left, right)).ToBe(BruteSum(values, left, right));
            Expect(min.Query(left, right)).ToBe(BruteMin(values, left, right));
            Expect(max.Query(left, right)).ToBe(BruteMax(values, left, right));
        }

        for (var i = 0; i < 200; i++)
        {
            var index = random.Next(values.Length);
            var value = random.Next(1000) - 500;
            values[index] = value;
            sum.Update(index, value);
            min.Update(index, value);
            max.Update(index, value);

            var left = random.Next(values.Length);
            var right = left + random.Next(values.Length - left);
            Expect(sum.Query(left, right)).ToBe(BruteSum(values, left, right));
            Expect(min.Query(left, right)).ToBe(BruteMin(values, left, right));
            Expect(max.Query(left, right)).ToBe(BruteMax(values, left, right));
        }
    }

    private static void ConstructorsValidateNullArgumentsAndToStringReportsMetadata()
    {
        Expect(() => new SegmentTree<int>(null!, static (a, b) => a + b, 0)).ToThrow<ArgumentNullException>();
        Expect(() => new SegmentTree<int>(new[] { 1 }, null!, 0)).ToThrow<ArgumentNullException>();
        Expect(SegmentTree<int>.SumTree(new[] { 1, 2, 3 }).ToString()).ToBe("SegmentTree{n=3, identity=0}");
    }

    private static void AssertAllRanges(int[] values, SegmentTree<int> tree, Func<int[], int, int, int> reference)
    {
        for (var left = 0; left < values.Length; left++)
        {
            for (var right = left; right < values.Length; right++)
            {
                Expect(tree.Query(left, right)).ToBe(reference(values, left, right));
            }
        }
    }

    private static int BruteSum(int[] values, int left, int right)
    {
        var sum = 0;
        for (var i = left; i <= right; i++)
        {
            sum += values[i];
        }

        return sum;
    }

    private static int BruteMin(int[] values, int left, int right)
    {
        var min = values[left];
        for (var i = left + 1; i <= right; i++)
        {
            min = Math.Min(min, values[i]);
        }

        return min;
    }

    private static int BruteMax(int[] values, int left, int right)
    {
        var max = values[left];
        for (var i = left + 1; i <= right; i++)
        {
            max = Math.Max(max, values[i]);
        }

        return max;
    }

    private static int BruteGcd(int[] values, int left, int right)
    {
        var gcd = Math.Abs(values[left]);
        for (var i = left + 1; i <= right; i++)
        {
            gcd = Gcd(gcd, values[i]);
        }

        return gcd;
    }

    private static int Gcd(int a, int b)
    {
        a = Math.Abs(a);
        b = Math.Abs(b);
        while (b != 0)
        {
            var next = a % b;
            a = b;
            b = next;
        }

        return a;
    }
}
