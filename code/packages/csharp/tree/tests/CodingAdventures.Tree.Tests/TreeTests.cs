using System.Text;
using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.Tree;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Tree.Tests;

public static class TreeTests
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
        Register(suite, "construction-and-queries", ConstructionAndQueriesWork);
        Register(suite, "traversals-and-paths-are-deterministic", TraversalsAndPathsAreDeterministic);
        Register(suite, "subtree-and-remove-subtree", SubtreeAndRemoveSubtreeWork);
        Register(suite, "errors-are-specific", ErrorsAreSpecific);
        Register(suite, "ascii-rendering-includes-shape", AsciiRenderingIncludesShape);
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

    private static TException ExpectThrows<TException>(Action action)
        where TException : Exception
    {
        try
        {
            action();
        }
        catch (TException ex)
        {
            return ex;
        }
        catch (Exception ex)
        {
            throw new AssertionFailedException(
                $"expected exception {typeof(TException).Name}, got {ex.GetType().Name}",
                failureId: L0FailureIds.WrongError);
        }

        throw new AssertionFailedException(
            $"expected exception {typeof(TException).Name}, none thrown",
            failureId: L0FailureIds.NoError);
    }

    private static Tree Sample() =>
        new Tree("root")
            .AddChild("root", "child1")
            .AddChild("root", "child2")
            .AddChild("child1", "grandchild");

    private static void ConstructionAndQueriesWork()
    {
        var tree = Sample();

        Expect(tree.Root).ToBe("root");
        Expect(tree.Size).ToBe(4);
        Expect(tree.Height()).ToBe(2);
        Expect(tree.Parent("grandchild")).ToBe("child1");
        Expect(tree.Parent("root")).ToBeNull();
        Expect(tree.Children("root")).ToEqual(new[] { "child1", "child2" });
        Expect(tree.Siblings("child1")).ToEqual(new[] { "child2" });
        Expect(tree.IsLeaf("grandchild")).ToBeTrue();
        Expect(tree.IsRoot("root")).ToBeTrue();
        Expect(tree.HasNode("child2")).ToBeTrue();
        Expect(tree.ToString()).ToBe("Tree(root=root, size=4, height=2)");
    }

    private static void TraversalsAndPathsAreDeterministic()
    {
        var tree = Sample();

        Expect(tree.Nodes()).ToEqual(new[] { "child1", "child2", "grandchild", "root" });
        Expect(tree.Leaves()).ToEqual(new[] { "child2", "grandchild" });
        Expect(tree.Preorder()).ToEqual(new[] { "root", "child1", "grandchild", "child2" });
        Expect(tree.Postorder()).ToEqual(new[] { "grandchild", "child1", "child2", "root" });
        Expect(tree.LevelOrder()).ToEqual(new[] { "root", "child1", "child2", "grandchild" });
        Expect(tree.PathTo("grandchild")).ToEqual(new[] { "root", "child1", "grandchild" });
        Expect(tree.LowestCommonAncestor("grandchild", "child2")).ToBe("root");
        Expect(tree.Lca("child1", "grandchild")).ToBe("child1");
    }

    private static void SubtreeAndRemoveSubtreeWork()
    {
        var tree = Sample();
        var subtree = tree.Subtree("child1");

        Expect(subtree.Root).ToBe("child1");
        Expect(subtree.Preorder()).ToEqual(new[] { "child1", "grandchild" });

        tree.RemoveSubtree("child1");

        Expect(tree.Preorder()).ToEqual(new[] { "root", "child2" });
        Expect(tree.HasNode("grandchild")).ToBeFalse();
    }

    private static void ErrorsAreSpecific()
    {
        var tree = Sample();

        var missing = ExpectThrows<TreeException>(() => tree.AddChild("missing", "x"));
        Expect(missing.Kind).ToBe(TreeErrorKind.NodeNotFound);
        var duplicate = ExpectThrows<TreeException>(() => tree.AddChild("root", "child1"));
        Expect(duplicate.Kind).ToBe(TreeErrorKind.DuplicateNode);
        var rootRemoval = ExpectThrows<TreeException>(() => tree.RemoveSubtree("root"));
        Expect(rootRemoval.Kind).ToBe(TreeErrorKind.RootRemoval);
        Expect(() => tree.Depth("missing")).ToThrow<TreeException>();
        Expect(() => new Tree("")).ToThrow<ArgumentException>();
    }

    private static void AsciiRenderingIncludesShape()
    {
        var ascii = Sample().ToAscii();

        Expect(ascii).ToContain("root");
        Expect(ascii).ToContain("|-- child1");
        Expect(ascii).ToContain("`-- child2");
    }
}
