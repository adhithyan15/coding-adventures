using System.Text;
using CodingAdventures.SuffixTree;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.SuffixTree.Tests;

public static class SuffixTreeTests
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
        Register(suite, "build-search-and-count", BuildSearchAndCountWork);
        Register(suite, "static-helpers-delegate-to-tree", StaticHelpersDelegateToTree);
        Register(suite, "suffix-and-repeated-substring-helpers", SuffixAndRepeatedSubstringHelpersWork);
        Register(suite, "longest-common-substring-edges", LongestCommonSubstringHandlesEdges);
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

    private static void BuildSearchAndCountWork()
    {
        var tree = SuffixTree.Build("banana");

        Expect(tree.Text).ToBe("banana");
        Expect(tree.Search("ana")).ToEqual(new[] { 1, 3 });
        Expect(tree.Search("")).ToEqual(new[] { 0, 1, 2, 3, 4, 5, 6 });
        Expect(tree.Search("band")).ToHaveLength(0);
        Expect(tree.CountOccurrences("ana")).ToBe(2);
        Expect(tree.NodeCount()).ToBe(7);
    }

    private static void StaticHelpersDelegateToTree()
    {
        var tree = SuffixTree.BuildUkkonen("banana");

        Expect(SuffixTree.Search(tree, "n")).ToEqual(new[] { 2, 4 });
        Expect(SuffixTree.CountOccurrences(tree, "nan")).ToBe(1);
        Expect(SuffixTree.NodeCount(tree)).ToBe(7);
        Expect(() => SuffixTree.Build(null!)).ToThrow<ArgumentNullException>();
        Expect(() => tree.Search(null!)).ToThrow<ArgumentNullException>();
        Expect(() => SuffixTree.Search(null!, "a")).ToThrow<ArgumentNullException>();
    }

    private static void SuffixAndRepeatedSubstringHelpersWork()
    {
        var tree = SuffixTree.Build("banana");

        Expect(tree.LongestRepeatedSubstring()).ToBe("ana");
        Expect(SuffixTree.LongestRepeatedSubstring(tree)).ToBe("ana");
        Expect(tree.AllSuffixes()[0]).ToBe("banana");
        Expect(SuffixTree.AllSuffixes(tree)[^1]).ToBe("a");
        Expect(() => SuffixTree.AllSuffixes(null!)).ToThrow<ArgumentNullException>();
        Expect(() => SuffixTree.LongestRepeatedSubstring(null!)).ToThrow<ArgumentNullException>();
    }

    private static void LongestCommonSubstringHandlesEdges()
    {
        Expect(SuffixTree.LongestCommonSubstring("xabxac", "abcabxabcd")).ToBe("abxa");
        Expect(SuffixTree.LongestCommonSubstring("", "abc")).ToBe(string.Empty);
        Expect(SuffixTree.LongestCommonSubstring("abc", "")).ToBe(string.Empty);
        Expect(() => SuffixTree.LongestCommonSubstring(null!, "abc")).ToThrow<ArgumentNullException>();
        Expect(() => SuffixTree.LongestCommonSubstring("abc", null!)).ToThrow<ArgumentNullException>();
    }
}
