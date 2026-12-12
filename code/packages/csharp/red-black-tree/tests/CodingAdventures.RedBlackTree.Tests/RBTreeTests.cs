using System.Text;
using CodingAdventures.RedBlackTree;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.RedBlackTree.Tests;

public static class RBTreeTests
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
        Register(suite, "empty-tree-metadata-and-missing-values", EmptyTreeReportsMetadataAndMissingValues);
        Register(suite, "single-insert-creates-black-root", SingleInsertCreatesBlackRoot);
        Register(suite, "insert-sequences-stay-valid-and-sorted", InsertSequencesStayValidAndSorted);
        Register(suite, "duplicates-are-ignored", DuplicatesAreIgnored);
        Register(suite, "search-min-max-predecessor-successor", SearchMinMaxPredecessorSuccessorWork);
        Register(suite, "kth-smallest-uses-sorted-order", KthSmallestUsesSortedOrder);
        Register(suite, "delete-cases-preserve-invariants", DeleteCasesPreserveInvariants);
        Register(suite, "delete-all-elements-in-several-orders", DeleteAllElementsInSeveralOrders);
        Register(suite, "immutability-keeps-old-tree-unchanged", ImmutabilityKeepsOldTreeUnchanged);
        Register(suite, "height-black-height-and-tostring", HeightBlackHeightAndToStringAreConsistent);
        Register(suite, "random-stress-matches-sorted-set", RandomStressMatchesSortedSet);
        Register(suite, "node-records-expose-color-and-is-red", NodeRecordsExposeColorAndIsRed);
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

    private static void ExpectInvariant(bool condition, string context)
    {
        if (!condition)
        {
            throw new AssertionFailedException(context);
        }
    }

    private static void EmptyTreeReportsMetadataAndMissingValues()
    {
        var tree = RBTree.Empty();

        Expect(tree.IsValidRB()).ToBeTrue();
        Expect(tree.IsEmpty).ToBeTrue();
        Expect(tree.Size()).ToBe(0);
        Expect(tree.Height()).ToBe(0);
        Expect(tree.BlackHeight()).ToBe(0);
        Expect(tree.Contains(42)).ToBeFalse();
        Expect(tree.Min()).ToBeNull();
        Expect(tree.Max()).ToBeNull();
        Expect(tree.ToSortedList()).ToHaveLength(0);
        Expect(() => tree.KthSmallest(1)).ToThrow<InvalidOperationException>();
    }

    private static void SingleInsertCreatesBlackRoot()
    {
        var tree = Build(10);

        Expect(tree.IsValidRB()).ToBeTrue();
        Expect(tree.GetRoot()!.Color).ToBe(Color.Black);
        Expect(tree.GetRoot()).ToBe(tree.Root);
        Expect(tree.Size()).ToBe(1);
        Expect(tree.Contains(10)).ToBeTrue();
        Expect(tree.Contains(11)).ToBeFalse();
        Expect(tree.Min()).ToBe(10);
        Expect(tree.Max()).ToBe(10);
    }

    private static void InsertSequencesStayValidAndSorted()
    {
        var ascending = RBTree.Empty();
        for (var i = 1; i <= 40; i++)
        {
            ascending = ascending.Insert(i);
            ExpectInvariant(ascending.IsValidRB(), $"after inserting {i}");
        }

        Expect(ascending.ToSortedList()).ToEqual(Enumerable.Range(1, 40));

        var descending = RBTree.Empty();
        for (var i = 40; i >= 1; i--)
        {
            descending = descending.Insert(i);
            ExpectInvariant(descending.IsValidRB(), $"after inserting {i}");
        }

        Expect(descending.ToSortedList()).ToEqual(Enumerable.Range(1, 40));
    }

    private static void DuplicatesAreIgnored()
    {
        var tree = Build(5, 5, 5, 3, 3, 7);

        Expect(tree.IsValidRB()).ToBeTrue();
        Expect(tree.Size()).ToBe(3);
        Expect(tree.ToSortedList()).ToEqual(new[] { 3, 5, 7 });
    }

    private static void SearchMinMaxPredecessorSuccessorWork()
    {
        var tree = Build(10, 5, 15, 3, 7, 12, 20);

        Expect(tree.Contains(10)).ToBeTrue();
        Expect(tree.Contains(20)).ToBeTrue();
        Expect(tree.Contains(11)).ToBeFalse();
        Expect(tree.Min()).ToBe(3);
        Expect(tree.Max()).ToBe(20);
        Expect(tree.Predecessor(12)).ToBe(10);
        Expect(tree.Predecessor(10)).ToBe(7);
        Expect(tree.Predecessor(3)).ToBeNull();
        Expect(tree.Successor(10)).ToBe(12);
        Expect(tree.Successor(7)).ToBe(10);
        Expect(tree.Successor(20)).ToBeNull();
    }

    private static void KthSmallestUsesSortedOrder()
    {
        var tree = Build(5, 3, 8, 1, 9, 4);

        Expect(tree.KthSmallest(1)).ToBe(1);
        Expect(tree.KthSmallest(2)).ToBe(3);
        Expect(tree.KthSmallest(3)).ToBe(4);
        Expect(tree.KthSmallest(4)).ToBe(5);
        Expect(tree.KthSmallest(5)).ToBe(8);
        Expect(tree.KthSmallest(6)).ToBe(9);
        Expect(() => tree.KthSmallest(0)).ToThrow<InvalidOperationException>();
        Expect(() => tree.KthSmallest(7)).ToThrow<InvalidOperationException>();
    }

    private static void DeleteCasesPreserveInvariants()
    {
        var absent = Build(5, 3, 7).Delete(99);
        Expect(absent.IsValidRB()).ToBeTrue();
        Expect(absent.ToSortedList()).ToEqual(new[] { 3, 5, 7 });

        Expect(Build(42).Delete(42).IsEmpty).ToBeTrue();

        var rootDeleted = Build(5, 3).Delete(5);
        Expect(rootDeleted.IsValidRB()).ToBeTrue();
        Expect(rootDeleted.ToSortedList()).ToEqual(new[] { 3 });

        var leafDeleted = Build(5, 3, 7).Delete(3);
        Expect(leafDeleted.IsValidRB()).ToBeTrue();
        Expect(leafDeleted.ToSortedList()).ToEqual(new[] { 5, 7 });

        var internalDeleted = Build(10, 5, 15, 3, 7, 12, 20).Delete(5);
        Expect(internalDeleted.IsValidRB()).ToBeTrue();
        Expect(internalDeleted.ToSortedList()).ToEqual(new[] { 3, 7, 10, 12, 15, 20 });
    }

    private static void DeleteAllElementsInSeveralOrders()
    {
        var values = new[] { 10, 5, 15, 3, 7, 12, 20 };
        var tree = Build(values);

        foreach (var value in values)
        {
            tree = tree.Delete(value);
            ExpectInvariant(tree.IsValidRB(), $"after deleting {value}");
            Expect(tree.Contains(value)).ToBeFalse();
        }

        Expect(tree.IsEmpty).ToBeTrue();

        var minOrder = Build(1, 2, 3, 4, 5);
        for (var i = 1; i <= 5; i++)
        {
            minOrder = minOrder.Delete(i);
            Expect(minOrder.IsValidRB()).ToBeTrue();
        }

        var maxOrder = Build(1, 2, 3, 4, 5);
        for (var i = 5; i >= 1; i--)
        {
            maxOrder = maxOrder.Delete(i);
            Expect(maxOrder.IsValidRB()).ToBeTrue();
        }
    }

    private static void ImmutabilityKeepsOldTreeUnchanged()
    {
        var original = Build(5, 3, 7);
        var modified = original.Insert(1).Insert(9).Delete(3);

        Expect(original.ToSortedList()).ToEqual(new[] { 3, 5, 7 });
        Expect(modified.ToSortedList()).ToEqual(new[] { 1, 5, 7, 9 });
        Expect(modified.IsValidRB()).ToBeTrue();
    }

    private static void HeightBlackHeightAndToStringAreConsistent()
    {
        var tree = Build(Enumerable.Range(1, 100).ToArray());
        var maxAllowedHeight = (int)(2 * Math.Ceiling(Math.Log2(101)));

        Expect(tree.IsValidRB()).ToBeTrue();
        Expect(tree.Height()).ToBeLessThanOrEqual(maxAllowedHeight);
        Expect(tree.BlackHeight()).ToBeGreaterThan(0);
        Expect(tree.ToString()).ToBe($"RBTree{{size={tree.Size()}, height={tree.Height()}, blackHeight={tree.BlackHeight()}}}");
    }

    private static void RandomStressMatchesSortedSet()
    {
        var random = new Random(42);
        var tree = RBTree.Empty();
        var reference = new SortedSet<int>();

        for (var i = 0; i < 200; i++)
        {
            var value = random.Next(100);
            tree = tree.Insert(value);
            reference.Add(value);
            Expect(tree.IsValidRB()).ToBeTrue();
            Expect(tree.ToSortedList()).ToEqual(reference);
        }

        foreach (var value in reference.OrderBy(_ => random.Next()).ToArray())
        {
            tree = tree.Delete(value);
            reference.Remove(value);
            Expect(tree.IsValidRB()).ToBeTrue();
            Expect(tree.ToSortedList()).ToEqual(reference);
        }

        Expect(tree.IsEmpty).ToBeTrue();
    }

    private static void NodeRecordsExposeColorAndIsRed()
    {
        var red = new RBTree.Node(5, Color.Red);
        var black = red with { Color = Color.Black };

        Expect(red.IsRed).ToBeTrue();
        Expect(black.IsRed).ToBeFalse();
        Expect(red.Value).ToBe(5);
    }

    private static RBTree Build(params int[] values)
    {
        var tree = RBTree.Empty();
        foreach (var value in values)
        {
            tree = tree.Insert(value);
        }

        return tree;
    }
}
