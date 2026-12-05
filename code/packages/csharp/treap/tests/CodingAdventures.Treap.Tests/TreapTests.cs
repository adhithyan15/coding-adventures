using System.Text;
using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.Treap;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Treap.Tests;

public static class TreapTests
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
        Register(suite, "empty-and-single-treaps-expose-metrics", EmptyAndSingleTreapsExposeMetrics);
        Register(suite, "explicit-priorities-shape-treap-deterministically", ExplicitPrioritiesShapeTreapDeterministically);
        Register(suite, "insert-ignores-duplicates-and-preserves-original", InsertIgnoresDuplicatesAndPreservesOriginal);
        Register(suite, "contains-min-max-predecessor-successor-and-kth", ContainsMinMaxPredecessorSuccessorAndKthWork);
        Register(suite, "split-and-merge-partition-and-reconstruct", SplitAndMergePartitionAndReconstruct);
        Register(suite, "delete-handles-absent-leaf-root-and-all-keys", DeleteHandlesAbsentLeafRootAndAllKeys);
        Register(suite, "random-stress-preserves-sorted-set-contents", RandomStressPreservesSortedSetContents);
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

    private static Treap Build(params int[] keys)
    {
        var treap = Treap.WithSeed(42);
        foreach (var key in keys)
        {
            treap = treap.Insert(key);
        }

        return treap;
    }

    private static void EmptyAndSingleTreapsExposeMetrics()
    {
        var empty = Treap.WithSeed(1);

        Expect(empty.IsValidTreap()).ToBeTrue();
        Expect(empty.IsEmpty).ToBeTrue();
        Expect(empty.Size).ToBe(0);
        Expect(empty.Height).ToBe(0);
        Expect(empty.Min()).ToBeNull();
        Expect(empty.Max()).ToBeNull();
        Expect(() => empty.KthSmallest(1)).ToThrow<ArgumentOutOfRangeException>();

        var single = empty.Insert(10);
        Expect(single.IsEmpty).ToBeFalse();
        Expect(single.Size).ToBe(1);
        Expect(single.Height).ToBe(1);
        Expect(single.Root?.Key).ToBe(10);
        Expect(single.Min()).ToBe(10);
        Expect(single.Max()).ToBe(10);
        Expect(single.IsValidTreap()).ToBeTrue();
    }

    private static void ExplicitPrioritiesShapeTreapDeterministically()
    {
        var treap = Treap.WithSeed(0)
            .InsertWithPriority(5, 0.91)
            .InsertWithPriority(3, 0.53)
            .InsertWithPriority(7, 0.75)
            .InsertWithPriority(1, 0.22)
            .InsertWithPriority(4, 0.68);

        Expect(treap.IsValidTreap()).ToBeTrue();
        Expect(treap.Root?.Key).ToBe(5);
        Expect(treap.Root?.Priority).ToBe(0.91);
        Expect(treap.ToSortedList()).ToEqual(new[] { 1, 3, 4, 5, 7 });
    }

    private static void InsertIgnoresDuplicatesAndPreservesOriginal()
    {
        var original = Build(5, 3, 7);
        var modified = original.Insert(1).Insert(9).Insert(5);

        Expect(original.ToSortedList()).ToEqual(new[] { 3, 5, 7 });
        Expect(modified.ToSortedList()).ToEqual(new[] { 1, 3, 5, 7, 9 });
        Expect(modified.Size).ToBe(5);
        Expect(modified.IsValidTreap()).ToBeTrue();
    }

    private static void ContainsMinMaxPredecessorSuccessorAndKthWork()
    {
        var treap = Build(10, 5, 15, 3, 7, 12, 20);

        Expect(treap.Contains(10)).ToBeTrue();
        Expect(treap.Contains(11)).ToBeFalse();
        Expect(treap.Min()).ToBe(3);
        Expect(treap.Max()).ToBe(20);
        Expect(treap.Predecessor(3)).ToBeNull();
        Expect(treap.Predecessor(10)).ToBe(7);
        Expect(treap.Successor(10)).ToBe(12);
        Expect(treap.Successor(20)).ToBeNull();
        Expect(treap.KthSmallest(1)).ToBe(3);
        Expect(treap.KthSmallest(4)).ToBe(10);
        Expect(() => treap.KthSmallest(0)).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void SplitAndMergePartitionAndReconstruct()
    {
        var original = Build(1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
        var parts = original.Split(5);
        var left = Treap.FromRoot(parts.Left);
        var right = Treap.FromRoot(parts.Right);

        Expect(left.ToSortedList()).ToEqual(new[] { 1, 2, 3, 4, 5 });
        Expect(right.ToSortedList()).ToEqual(new[] { 6, 7, 8, 9, 10 });

        var merged = Treap.Merge(left, right);
        Expect(merged.IsValidTreap()).ToBeTrue();
        Expect(merged.ToSortedList()).ToEqual(original.ToSortedList());
    }

    private static void DeleteHandlesAbsentLeafRootAndAllKeys()
    {
        var treap = Treap.WithSeed(0)
            .InsertWithPriority(5, 0.9)
            .InsertWithPriority(3, 0.5)
            .InsertWithPriority(7, 0.6);

        Expect(ReferenceEquals(treap, treap.Delete(99))).ToBeTrue();
        var withoutRoot = treap.Delete(5);
        Expect(withoutRoot.IsValidTreap()).ToBeTrue();
        Expect(withoutRoot.ToSortedList()).ToEqual(new[] { 3, 7 });

        var all = Build(10, 5, 15, 3, 7, 12, 20);
        foreach (var key in all.ToSortedList())
        {
            all = all.Delete(key);
            Expect(all.IsValidTreap()).ToBeTrue();
            Expect(all.Contains(key)).ToBeFalse();
        }

        Expect(all.IsEmpty).ToBeTrue();
    }

    private static void RandomStressPreservesSortedSetContents()
    {
        var random = new Random(7);
        var treap = Treap.WithSeed(55);
        var reference = new SortedSet<int>();

        for (var i = 0; i < 200; i++)
        {
            var key = random.Next(100);
            treap = treap.Insert(key);
            reference.Add(key);
            Expect(treap.IsValidTreap()).ToBeTrue();
        }

        foreach (var key in reference.OrderBy(_ => random.Next()).ToList())
        {
            treap = treap.Delete(key);
            Expect(treap.IsValidTreap()).ToBeTrue();
        }

        Expect(treap.IsEmpty).ToBeTrue();
    }
}
