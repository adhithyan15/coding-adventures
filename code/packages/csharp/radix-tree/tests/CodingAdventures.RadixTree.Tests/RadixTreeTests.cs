using System.Text;
using CodingAdventures.RadixTree;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.RadixTree.Tests;

public static class RadixTreeTests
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
        Register(suite, "insert-and-search-split-cases", InsertAndSearchCoverSplitCases);
        Register(suite, "updating-existing-key-preserves-count", UpdatingExistingKeyDoesNotChangeCount);
        Register(suite, "delete-prunes-and-merges", DeletePrunesAndMerges);
        Register(suite, "prefix-queries-and-matches", SupportsPrefixQueriesAndMatches);
        Register(suite, "empty-string-and-sorted-keys", SupportsEmptyStringAndSortedKeys);
        Register(suite, "constructor-and-dictionary-export", ConstructorAndDictionaryExportKeepSortedKeys);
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

    private static void InsertAndSearchCoverSplitCases()
    {
        var tree = new RadixTree<int>();

        tree.Insert("application", 1);
        tree.Insert("apple", 2);
        tree.Insert("app", 3);
        tree.Insert("apt", 4);

        Expect(tree.Search("application")).ToBe(1);
        Expect(tree.Search("apple")).ToBe(2);
        Expect(tree.Search("app")).ToBe(3);
        Expect(tree.Search("apt")).ToBe(4);
        Expect(tree.Search("appl")).ToBe(default);
        Expect(tree.Count).ToBe(4);
    }

    private static void UpdatingExistingKeyDoesNotChangeCount()
    {
        var tree = new RadixTree<string>();

        tree.Insert("alpha", "first");
        tree.Put("alpha", "second");

        Expect(tree.ContainsKey("alpha")).ToBeTrue();
        Expect(tree.Get("alpha")).ToBe("second");
        Expect(tree).ToHaveLength(1);
    }

    private static void DeletePrunesAndMerges()
    {
        var tree = new RadixTree<int>();
        tree.Insert("app", 1);
        tree.Insert("apple", 2);

        Expect(tree.NodeCount()).ToBe(3);
        Expect(tree.Delete("app")).ToBeTrue();
        Expect(tree.ContainsKey("app")).ToBeFalse();
        Expect(tree.Search("apple")).ToBe(2);
        Expect(tree.NodeCount()).ToBe(2);
        Expect(tree.Delete("app")).ToBeFalse();
    }

    private static void SupportsPrefixQueriesAndMatches()
    {
        var tree = new RadixTree<int>();
        tree.Insert("search", 1);
        tree.Insert("searcher", 2);
        tree.Insert("searching", 3);
        tree.Insert("banana", 4);

        Expect(tree.StartsWith("sear")).ToBeTrue();
        Expect(tree.StartsWith("seek")).ToBeFalse();
        Expect(tree.WordsWithPrefix("search")).ToEqual(new[] { "search", "searcher", "searching" });
        Expect(tree.LongestPrefixMatch("search-party")).ToBe("search");
        Expect(tree.LongestPrefixMatch("xyz")).ToBeNull();
    }

    private static void SupportsEmptyStringAndSortedKeys()
    {
        var tree = new RadixTree<int>();
        tree.Insert("", 1);
        tree.Insert("banana", 2);
        tree.Insert("apple", 3);
        tree.Insert("apricot", 4);
        tree.Insert("app", 5);

        Expect(tree.Search("")).ToBe(1);
        Expect(tree.LongestPrefixMatch("xyz")).ToBe("");
        Expect(tree.Delete("")).ToBeTrue();
        Expect(tree.Search("")).ToBe(default);
        Expect(tree.Keys()).ToEqual(new[] { "app", "apple", "apricot", "banana" });
        Expect(tree.Values()).ToEqual(new[] { 5, 3, 4, 2 });
        Expect(tree.Size).ToBe(4);
        Expect(tree.IsEmpty).ToBeFalse();
    }

    private static void ConstructorAndDictionaryExportKeepSortedKeys()
    {
        var tree = new RadixTree<int>(
        [
            new KeyValuePair<string, int>("delta", 4),
            new KeyValuePair<string, int>("alpha", 1),
            new KeyValuePair<string, int>("charlie", 3),
        ]);

        Expect(tree.ToDictionary().Keys).ToEqual(new[] { "alpha", "charlie", "delta" });
        Expect(tree.ToString()).ToBe("RadixTree(3 keys: [alpha=1, charlie=3, delta=4])");
    }
}
