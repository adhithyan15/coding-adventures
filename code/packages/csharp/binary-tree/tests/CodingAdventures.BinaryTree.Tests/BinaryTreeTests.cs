using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.BinaryTree.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="BinaryTree{T}"/>.
/// Verifies level-order round-trips, structural predicates, traversals,
/// empty/singleton bounds, and ASCII rendering.
/// </summary>
public static class BinaryTreeTests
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

        suite.Add("binary-tree/level-order-round-trips", _ =>
        {
            BinaryTree<string> tree = BinaryTree<string>.FromLevelOrder(["A", "B", "C", "D", "E", "F", "G"]);

            Expect(tree.Root?.Value).ToBe("A");
            Expect(tree.LevelOrder()).ToEqual(new[] { "A", "B", "C", "D", "E", "F", "G" });
            Expect(tree.ToArray()).ToEqual(new[] { "A", "B", "C", "D", "E", "F", "G" });
            return Verdict.Pass;
        });

        suite.Add("binary-tree/shape-queries", _ =>
        {
            BinaryTree<string> tree = BinaryTree<string>.FromLevelOrder(["A", "B", null]);

            Expect(tree.IsFull()).ToBeFalse();
            Expect(tree.IsComplete()).ToBeTrue();
            Expect(tree.IsPerfect()).ToBeFalse();
            Expect(tree.Height()).ToBe(1);
            Expect(tree.Size()).ToBe(2);
            Expect(tree.LeftChild("A")?.Value).ToBe("B");
            Expect(tree.RightChild("A")).ToBeNull();
            Expect(tree.Find("missing")).ToBeNull();
            return Verdict.Pass;
        });

        suite.Add("binary-tree/traversals", _ =>
        {
            BinaryTree<string> tree = BinaryTree<string>.FromLevelOrder(["A", "B", "C", "D", null, "E", null]);

            Expect(tree.Preorder()).ToEqual(new[] { "A", "B", "D", "C", "E" });
            Expect(tree.Inorder()).ToEqual(new[] { "D", "B", "A", "E", "C" });
            Expect(tree.Postorder()).ToEqual(new[] { "D", "B", "E", "C", "A" });
            Expect(tree.LevelOrder()).ToEqual(new[] { "A", "B", "C", "D", "E" });
            Expect(tree.ToArray()).ToEqual(new string?[] { "A", "B", "C", "D", null, "E", null });
            return Verdict.Pass;
        });

        suite.Add("binary-tree/perfect-and-empty-trees", _ =>
        {
            BinaryTree<string> perfect = BinaryTree<string>.FromLevelOrder(["A", "B", "C", "D", "E", "F", "G"]);
            Expect(perfect.IsFull()).ToBeTrue();
            Expect(perfect.IsComplete()).ToBeTrue();
            Expect(perfect.IsPerfect()).ToBeTrue();

            BinaryTree<string> empty = new();
            Expect(empty.Root).ToBeNull();
            Expect(empty.IsFull()).ToBeTrue();
            Expect(empty.IsComplete()).ToBeTrue();
            Expect(empty.IsPerfect()).ToBeTrue();
            Expect(empty.Height()).ToBe(-1);
            Expect(empty.Size()).ToBe(0);
            Expect(empty.LevelOrder()).ToHaveLength(0);
            Expect(empty.ToArray()).ToHaveLength(0);
            Expect(empty.ToAscii()).ToBe(string.Empty);
            Expect(empty.ToString()).ToBe("BinaryTree(root=null, size=0)");
            return Verdict.Pass;
        });

        suite.Add("binary-tree/explicit-root-and-static-helpers", _ =>
        {
            BinaryTreeNode<string> root = new(
                "root",
                new BinaryTreeNode<string>("left"),
                new BinaryTreeNode<string>("right"));
            BinaryTree<string> tree = BinaryTree<string>.WithRoot(root);

            Expect(ReferenceEquals(root, tree.Root)).ToBeTrue();
            Expect(BinaryTree<string>.Find(root, "root")?.Value).ToBe("root");
            Expect(BinaryTree<string>.IsFull(new BinaryTreeNode<string>("x", new BinaryTreeNode<string>("l")))).ToBeFalse();
            Expect(BinaryTree<string>.IsComplete(root)).ToBeTrue();
            Expect(BinaryTree<string>.IsPerfect(root)).ToBeTrue();
            Expect(BinaryTree<string>.Height(root)).ToBe(1);
            Expect(BinaryTree<string>.Size(root)).ToBe(3);
            Expect(tree.ToAscii()).ToContain("root");

            BinaryTree<string> singleton = BinaryTree<string>.Singleton("solo");
            Expect(singleton.Root?.Value).ToBe("solo");
            return Verdict.Pass;
        });

        return suite;
    }
}
