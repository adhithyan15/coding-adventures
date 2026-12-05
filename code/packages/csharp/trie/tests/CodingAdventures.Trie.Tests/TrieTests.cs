using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Trie.Tests;

public static class TrieTests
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
        Register(suite, "insert-get-and-overwrite", InsertGetAndOverwrite);
        Register(suite, "missing-keys-and-prefixes-are-distinct", MissingKeysAndPrefixesAreDistinct);
        Register(suite, "empty-key-and-null-value-supported", EmptyKeyAndNullValueAreSupported);
        Register(suite, "delete-unmarks-only-requested-key", DeleteUnmarksOnlyTheRequestedKey);
        Register(suite, "keys-with-prefix-returns-matches", KeysWithPrefixReturnsMatches);
        Register(suite, "size-and-is-empty-track-mutations", SizeAndIsEmptyTrackMutations);
        Register(suite, "unicode-and-large-datasets-work", UnicodeAndLargeDatasetsWork);
        Register(suite, "null-keys-rejected-or-treated-as-absent", NullKeysAreRejectedOrTreatedAsAbsent);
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

    private static void InsertGetAndOverwrite()
    {
        var trie = new Trie<int>();
        trie.Insert("apple", 1);
        trie.Insert("app", 2);

        Expect(trie.TryGetValue("apple", out var apple)).ToBeTrue();
        Expect(apple).ToBe(1);
        Expect(trie.Get("app")).ToBe(2);
        Expect(trie.Count).ToBe(2);

        trie.Insert("apple", 42);
        Expect(trie.Get("apple")).ToBe(42);
        Expect(trie.Size).ToBe(2);
    }

    private static void MissingKeysAndPrefixesAreDistinct()
    {
        var trie = new Trie<int>();
        trie.Insert("apple", 1);

        Expect(trie.Contains("app")).ToBeFalse();
        Expect(trie.StartsWith("app")).ToBeTrue();
        Expect(trie.TryGetValue("banana", out _)).ToBeFalse();
        Expect(trie.StartsWith("banana")).ToBeFalse();
        Expect(trie.Get("apples")).ToBe(default);
    }

    private static void EmptyKeyAndNullValueAreSupported()
    {
        var trie = new Trie<string>();
        trie.Insert("", "empty");
        trie.Insert("nullable", null);

        Expect(trie.Contains("")).ToBeTrue();
        Expect(trie.Get("")).ToBe("empty");
        Expect(trie.TryGetValue("nullable", out var value)).ToBeTrue();
        Expect(value).ToBeNull();
        Expect(trie.Count).ToBe(2);
    }

    private static void DeleteUnmarksOnlyTheRequestedKey()
    {
        var trie = new Trie<int>();
        trie.Insert("app", 1);
        trie.Insert("apple", 2);
        trie.Insert("apply", 3);

        Expect(trie.Delete("apple")).ToBeTrue();
        Expect(trie.Contains("apple")).ToBeFalse();
        Expect(trie.Contains("app")).ToBeTrue();
        Expect(trie.Contains("apply")).ToBeTrue();
        Expect(trie.Delete("apple")).ToBeFalse();
        Expect(trie.Delete("banana")).ToBeFalse();
        Expect(trie.Count).ToBe(2);
    }

    private static void KeysWithPrefixReturnsMatches()
    {
        var trie = new Trie<int>();
        trie.Insert("app", 1);
        trie.Insert("apple", 2);
        trie.Insert("apply", 3);
        trie.Insert("apt", 4);
        trie.Insert("banana", 5);

        var appKeys = trie.KeysWithPrefix("app");
        Expect(appKeys).ToHaveLength(3);
        Expect(appKeys).ToContain("app");
        Expect(appKeys).ToContain("apple");
        Expect(appKeys).ToContain("apply");
        Expect(appKeys).Not.ToContain("apt");
        Expect(trie.KeysWithPrefix("z")).ToHaveLength(0);

        var allKeys = trie.Keys();
        Expect(allKeys).ToHaveLength(5);
        Expect(allKeys).ToContain("banana");
    }

    private static void SizeAndIsEmptyTrackMutations()
    {
        var trie = new Trie<int>();
        Expect(trie.IsEmpty).ToBeTrue();
        trie.Insert("a", 1);
        trie.Insert("b", 2);
        Expect(trie.IsEmpty).ToBeFalse();
        trie.Delete("a");
        trie.Delete("b");
        Expect(trie.IsEmpty).ToBeTrue();
        Expect(trie.Count).ToBe(0);
    }

    private static void UnicodeAndLargeDatasetsWork()
    {
        var trie = new Trie<int>();
        trie.Insert("cafe\u0301", 1);
        trie.Insert("cafe\u0301s", 2);
        Expect(trie.Contains("cafe\u0301")).ToBeTrue();
        Expect(trie.KeysWithPrefix("caf")).ToHaveLength(2);

        for (var i = 0; i < 250; i++)
        {
            trie.Insert($"key{i}", i);
        }

        Expect(trie.Count).ToBe(252);
        Expect(trie.KeysWithPrefix("key")).ToHaveLength(250);
    }

    private static void NullKeysAreRejectedOrTreatedAsAbsent()
    {
        var trie = new Trie<int>();

        Expect(() => trie.Insert(null!, 1)).ToThrow<ArgumentNullException>();
        Expect(() => trie.KeysWithPrefix(null!)).ToThrow<ArgumentNullException>();
        Expect(trie.Contains(null!)).ToBeFalse();
        Expect(trie.StartsWith(null!)).ToBeFalse();
        Expect(trie.Delete(null!)).ToBeFalse();
    }
}
