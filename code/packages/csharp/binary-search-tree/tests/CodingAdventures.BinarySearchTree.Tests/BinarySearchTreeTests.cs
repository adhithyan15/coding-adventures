using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.BinarySearchTree.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="BinarySearchTree{T}"/>.
/// Verifies immutable insert/delete, balanced construction from sorted arrays,
/// order statistics, raw node helpers, invariant validation, and reference ordering.
/// </summary>
public static class BinarySearchTreeTests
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

        suite.Add("bst/insert-search-and-delete-immutable", _ =>
        {
            BinarySearchTree<int> tree = Populated();

            Expect(tree.ToSortedArray()).ToEqual(new[] { 1, 3, 5, 7, 8 });
            Expect(tree.Size()).ToBe(5);
            Expect(tree.Contains(7)).ToBeTrue();
            Expect(tree.Search(7)?.Value).ToBe(7);
            Expect(tree.MinValue()).ToBe(1);
            Expect(tree.MaxValue()).ToBe(8);
            Expect(tree.Predecessor(5)).ToBe(3);
            Expect(tree.Successor(5)).ToBe(7);
            Expect(tree.Rank(4)).ToBe(2);
            Expect(tree.KthSmallest(4)).ToBe(7);

            BinarySearchTree<int> deleted = tree.Delete(5);

            Expect(deleted.Contains(5)).ToBeFalse();
            Expect(deleted.IsValid()).ToBeTrue();
            Expect(tree.Contains(5)).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("bst/from-sorted-array-builds-balanced-tree", _ =>
        {
            BinarySearchTree<int> tree = BinarySearchTree<int>.FromSortedArray([1, 2, 3, 4, 5, 6, 7]);

            Expect(tree.ToSortedArray()).ToEqual(new[] { 1, 2, 3, 4, 5, 6, 7 });
            Expect(tree.Height()).ToBe(2);
            Expect(tree.Size()).ToBe(7);
            Expect(tree.IsValid()).ToBeTrue();
            Expect(tree.ToList()).ToEqual(new[] { 1, 2, 3, 4, 5, 6, 7 });
            Expect(tree.Count).ToBe(7);
            return Verdict.Pass;
        });

        suite.Add("bst/empty-tree-and-boundary-queries", _ =>
        {
            BinarySearchTree<int> tree = BinarySearchTree<int>.Empty();

            Expect(tree.Search(1)).ToBeNull();
            Expect(tree.MinValue()).ToBe(0);
            Expect(tree.MaxValue()).ToBe(0);
            Expect(tree.Predecessor(1)).ToBe(0);
            Expect(tree.Successor(1)).ToBe(0);
            Expect(tree.KthSmallest(0)).ToBe(0);
            Expect(tree.KthSmallest(1)).ToBe(0);
            Expect(tree.Rank(1)).ToBe(0);
            Expect(tree.Height()).ToBe(-1);
            Expect(tree.Size()).ToBe(0);
            Expect(tree.ToString()).ToBe("BinarySearchTree(root=null, size=0)");
            return Verdict.Pass;
        });

        suite.Add("bst/duplicate-and-single-child-delete", _ =>
        {
            BinarySearchTree<int> tree = BinarySearchTree<int>.FromSortedArray([2, 4, 6, 8]);

            Expect(tree.Root?.Value).ToBe(6);
            BinarySearchTree<int> duplicate = tree.Insert(4);

            Expect(duplicate.ToSortedArray()).ToEqual(tree.ToSortedArray());
            Expect(tree.Delete(2).ToSortedArray()).ToEqual(new[] { 4, 6, 8 });
            return Verdict.Pass;
        });

        suite.Add("bst/static-node-helpers", _ =>
        {
            BstNode<int>? root = BinarySearchTree<int>.InsertNode(null, 5);
            root = BinarySearchTree<int>.InsertNode(root, 2);
            root = BinarySearchTree<int>.InsertNode(root, 9);

            Expect(BinarySearchTree<int>.MinValue(root)).ToBe(2);
            Expect(BinarySearchTree<int>.MaxValue(root)).ToBe(9);
            Expect(BinarySearchTree<int>.KthSmallest(root, 2)).ToBe(5);
            Expect(BinarySearchTree<int>.Rank(root, 5)).ToBe(1);
            Expect(BinarySearchTree<int>.Height(root)).ToBe(1);
            Expect(BinarySearchTree<int>.IsValid(root)).ToBeTrue();
            Expect(ReferenceEquals(root, BinarySearchTree<int>.InsertNode(root, 5))).ToBeTrue();
            Expect(BinarySearchTree<int>.DeleteNode(null, 5)).ToBeNull();
            return Verdict.Pass;
        });

        suite.Add("bst/validation-catches-bad-ordering-and-sizes", _ =>
        {
            BinarySearchTree<int> badOrder = new(new BstNode<int>(5, left: new BstNode<int>(6)));
            BinarySearchTree<int> badSize = new(new BstNode<int>(5, left: new BstNode<int>(3), size: 99));

            Expect(badOrder.IsValid()).ToBeFalse();
            Expect(badSize.IsValid()).ToBeFalse();
            return Verdict.Pass;
        });

        suite.Add("bst/reference-comparable-values", _ =>
        {
            BinarySearchTree<string> tree = BinarySearchTree<string>.Empty()
                .Insert("delta")
                .Insert("alpha")
                .Insert("gamma");

            Expect(tree.ToSortedArray()).ToEqual(new[] { "alpha", "delta", "gamma" });
            Expect(tree.ToString()).ToBe("BinarySearchTree(root=delta, size=3)");
            Expect(tree.Successor("delta")).ToBe("gamma");
            Expect(tree.Predecessor("alpha")).ToBeNull();
            return Verdict.Pass;
        });

        return suite;
    }

    private static BinarySearchTree<int> Populated()
    {
        BinarySearchTree<int> tree = BinarySearchTree<int>.Empty();
        foreach (int value in new[] { 5, 1, 8, 3, 7 })
        {
            tree = tree.Insert(value);
        }

        return tree;
    }
}
