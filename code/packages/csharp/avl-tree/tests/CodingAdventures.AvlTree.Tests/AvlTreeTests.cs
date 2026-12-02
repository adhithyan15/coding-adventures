using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.AvlTree.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="AvlTree{T}"/>.
/// Verifies single/double rotations, order statistics, immutable deletion,
/// validation failure detection, and reference-type ordering.
/// </summary>
public static class AvlTreeTests
{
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

        suite.Add("avl-tree/rotations-rebalance", _ =>
        {
            AvlTree<int> tree = AvlTree<int>.FromValues([10, 20, 30]);

            Expect(tree.ToSortedArray()).ToEqual(new[] { 10, 20, 30 });
            Expect(tree.Root?.Value).ToBe(20);
            Expect(tree.IsValidBst()).ToBeTrue();
            Expect(tree.IsValidAvl()).ToBeTrue();
            Expect(tree.Height()).ToBe(1);
            Expect(tree.Size()).ToBe(3);
            Expect(tree.BalanceFactor(tree.Root)).ToBe(0);
            Expect(tree.Count).ToBe(3);

            tree = AvlTree<int>.FromValues([30, 20, 10]);
            Expect(tree.Root?.Value).ToBe(20);
            Expect(tree.IsValidAvl()).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("avl-tree/search-and-order-statistics", _ =>
        {
            AvlTree<int> tree = AvlTree<int>.FromValues([40, 20, 60, 10, 30, 50, 70]);

            Expect(tree.Search(20)?.Value).ToBe(20);
            Expect(tree.Contains(50)).ToBeTrue();
            Expect(tree.MinValue()).ToBe(10);
            Expect(tree.MaxValue()).ToBe(70);
            Expect(tree.Predecessor(40)).ToBe(30);
            Expect(tree.Successor(40)).ToBe(50);
            Expect(tree.KthSmallest(4)).ToBe(40);
            Expect(tree.Rank(35)).ToBe(3);
            Expect(tree.ToList()).ToEqual(new[] { 10, 20, 30, 40, 50, 60, 70 });

            AvlTree<int> deleted = tree.Delete(20);

            Expect(deleted.Contains(20)).ToBeFalse();
            Expect(deleted.IsValidAvl()).ToBeTrue();
            Expect(tree.Contains(20)).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("avl-tree/edge-cases-and-duplicates", _ =>
        {
            AvlTree<int> tree = AvlTree<int>.Empty();

            Expect(tree.Search(1)).ToBeNull();
            Expect(tree.MinValue()).ToBe(0);
            Expect(tree.MaxValue()).ToBe(0);
            Expect(tree.Predecessor(1)).ToBe(0);
            Expect(tree.Successor(1)).ToBe(0);
            Expect(tree.KthSmallest(0)).ToBe(0);
            Expect(tree.Rank(1)).ToBe(0);
            Expect(tree.BalanceFactor(null)).ToBe(0);
            Expect(tree.Height()).ToBe(-1);
            Expect(tree.Size()).ToBe(0);
            Expect(tree.ToString()).ToBe("AvlTree(root=null, size=0, height=-1)");

            tree = AvlTree<int>.FromValues([30, 20, 40, 10, 25, 35, 50]);
            AvlTree<int> duplicate = tree.Insert(25);
            Expect(duplicate.ToSortedArray()).ToEqual(tree.ToSortedArray());
            Expect(tree.Delete(999).ToSortedArray()).ToEqual(tree.ToSortedArray());

            AvlTree<int> single = new(new AvlNode<int>(5));
            Expect(single.Root?.Value).ToBe(5);
            Expect(single.Height()).ToBe(0);
            Expect(AvlTree<int>.FromValues([1, 2]).Delete(1).ToSortedArray()).ToEqual(new[] { 2 });
            Expect(AvlTree<int>.FromValues([2, 1]).Delete(2).ToSortedArray()).ToEqual(new[] { 1 });
            return Verdict.Pass;
        });

        suite.Add("avl-tree/double-rotations-and-validation-failures", _ =>
        {
            AvlTree<int> leftRight = AvlTree<int>.FromValues([30, 10, 20]);
            AvlTree<int> rightLeft = AvlTree<int>.FromValues([10, 30, 20]);

            Expect(leftRight.Root?.Value).ToBe(20);
            Expect(rightLeft.Root?.Value).ToBe(20);
            Expect(leftRight.IsValidAvl()).ToBeTrue();
            Expect(rightLeft.IsValidAvl()).ToBeTrue();

            AvlTree<int> badOrder = new(new AvlNode<int>(5, left: new AvlNode<int>(6), height: 1, size: 2));
            AvlTree<int> badRightOrder = new(new AvlNode<int>(5, right: new AvlNode<int>(4), height: 1, size: 2));
            AvlTree<int> badHeight = new(new AvlNode<int>(5, left: new AvlNode<int>(3), height: 99, size: 2));

            Expect(badOrder.IsValidBst()).ToBeFalse();
            Expect(badOrder.IsValidAvl()).ToBeFalse();
            Expect(badRightOrder.IsValidBst()).ToBeFalse();
            Expect(badRightOrder.IsValidAvl()).ToBeFalse();
            Expect(badHeight.IsValidAvl()).ToBeFalse();
            return Verdict.Pass;
        });

        suite.Add("avl-tree/delete-nested-successor-and-static-helpers", _ =>
        {
            AvlTree<int> tree = AvlTree<int>.FromValues([5, 3, 8, 7, 9, 6]);

            AvlTree<int> deleted = tree.Delete(5);
            Expect(deleted.ToSortedArray()).ToEqual(new[] { 3, 6, 7, 8, 9 });
            Expect(deleted.IsValidAvl()).ToBeTrue();
            Expect(tree.KthSmallest(1)).ToBe(3);
            Expect(tree.KthSmallest(6)).ToBe(9);
            Expect(tree.Rank(5)).ToBe(1);

            AvlNode<int>? root = null;
            root = AvlTree<int>.InsertNode(root, 2);
            root = AvlTree<int>.InsertNode(root, 1);
            root = AvlTree<int>.InsertNode(root, 3);

            Expect(AvlTree<int>.SearchNode(root, 2)?.Value).ToBe(2);
            Expect(AvlTree<int>.MinValue(root)).ToBe(1);
            Expect(AvlTree<int>.MaxValue(root)).ToBe(3);
            Expect(AvlTree<int>.KthSmallest(root, 2)).ToBe(2);
            Expect(AvlTree<int>.Rank(root, 2)).ToBe(1);
            Expect(AvlTree<int>.BalanceFactorNode(root)).ToBe(0);
            Expect(AvlTree<int>.IsValidBst(root)).ToBeTrue();
            Expect(AvlTree<int>.IsValidAvl(root)).ToBeTrue();
            Expect(AvlTree<int>.DeleteNode(null, 1)).ToBeNull();
            return Verdict.Pass;
        });

        suite.Add("avl-tree/reference-comparable-values", _ =>
        {
            AvlTree<string> tree = AvlTree<string>.FromValues(["delta", "alpha", "gamma"]);

            Expect(tree.ToSortedArray()).ToEqual(new[] { "alpha", "delta", "gamma" });
            Expect(tree.ToString()).ToBe("AvlTree(root=delta, size=3, height=1)");
            Expect(tree.Successor("delta")).ToBe("gamma");
            Expect(tree.Predecessor("alpha")).ToBeNull();
            return Verdict.Pass;
        });

        return suite;
    }
}
