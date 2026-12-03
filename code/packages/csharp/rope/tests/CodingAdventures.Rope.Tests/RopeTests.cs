using System.Text;
using CodingAdventures.Rope;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Rope.Tests;

public static class RopeTests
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
        Register(suite, "empty-and-from-string-expose-length", EmptyAndFromStringExposeLength);
        Register(suite, "concat-split-and-index-work", ConcatSplitAndIndexWork);
        Register(suite, "instance-concat-preserves-empty-identities", InstanceConcatPreservesEmptyIdentities);
        Register(suite, "insert-delete-and-substring-clamp", InsertDeleteAndSubstringClampLikeRust);
        Register(suite, "rebalance-produces-balanced-tree", RebalanceProducesBalancedTreeWithSameText);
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

    private static void EmptyAndFromStringExposeLength()
    {
        var empty = Rope.Empty();
        var rope = Rope.FromString("hello");

        Expect(empty.IsEmpty).ToBeTrue();
        Expect(empty.Length).ToBe(0);
        Expect(empty.Count).ToBe(0);
        Expect(empty.ToString()).ToBe(string.Empty);
        Expect(empty.IsBalanced()).ToBeTrue();
        Expect(empty.Depth()).ToBe(0);
        Expect(Rope.RopeFromString("hello").ToString()).ToBe("hello");
        Expect(rope.Length).ToBe(5);
        Expect(() => Rope.FromString(null!)).ToThrow<ArgumentNullException>();
    }

    private static void ConcatSplitAndIndexWork()
    {
        var rope = Rope.Concat(Rope.FromString("hello"), Rope.FromString(" world"));

        Expect(rope.Length).ToBe(11);
        Expect(rope.ToString()).ToBe("hello world");
        Expect(rope.Index(1)).ToBe('e');
        Expect(rope.Index(-1)).ToBeNull();
        Expect(rope.Index(11)).ToBeNull();

        var (left, right) = rope.Split(5);
        Expect(left.ToString()).ToBe("hello");
        Expect(right.ToString()).ToBe(" world");
    }

    private static void InstanceConcatPreservesEmptyIdentities()
    {
        var left = Rope.Empty().Concat(Rope.FromString("a"));
        var right = Rope.FromString("b").Concat(Rope.Empty());

        Expect(left.ToString()).ToBe("a");
        Expect(right.ToString()).ToBe("b");
        Expect(() => Rope.Concat(null!, Rope.Empty())).ToThrow<ArgumentNullException>();
        Expect(() => Rope.Concat(Rope.Empty(), null!)).ToThrow<ArgumentNullException>();
    }

    private static void InsertDeleteAndSubstringClampLikeRust()
    {
        var rope = Rope.FromString("ace").Insert(1, "b").Insert(3, "d");

        Expect(rope.ToString()).ToBe("abcde");
        Expect(rope.Substring(1, 4)).ToBe("bcd");
        Expect(rope.Substring(4, 1)).ToBe(string.Empty);
        Expect(rope.Substring(-20, 20)).ToBe("abcde");
        Expect(rope.Delete(1, 2).ToString()).ToBe("ade");
        Expect(rope.Insert(99, "!").ToString()).ToBe("abcde!");
        Expect(rope.Delete(-10, 1).ToString()).ToBe("bcde");
        Expect(() => rope.Insert(0, null!)).ToThrow<ArgumentNullException>();
        Expect(() => rope.Delete(0, -1)).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void RebalanceProducesBalancedTreeWithSameText()
    {
        var rope = Rope.FromString("a")
            .Concat(Rope.FromString("b"))
            .Concat(Rope.FromString("c"))
            .Concat(Rope.FromString("d"))
            .Concat(Rope.FromString("e"))
            .Concat(Rope.FromString("f"));

        Expect(rope.IsBalanced()).ToBeFalse();

        var balanced = rope.Rebalance();

        Expect(balanced.ToString()).ToBe("abcdef");
        Expect(balanced.IsBalanced()).ToBeTrue();
        Expect(balanced.Depth()).ToBeLessThanOrEqual(3);
    }
}
