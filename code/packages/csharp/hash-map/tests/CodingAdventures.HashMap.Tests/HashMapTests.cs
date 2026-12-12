using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.HashMap.Tests;

public static class HashMapTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        Register(suite);
        return RunMain.Run(suite, args);
    }

    private static void Check(Suite suite, string id, Action body)
    {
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
    }

    public static void Register(Suite suite)
    {
        Check(suite, "hash-map/creates-reads-updates-and-deletes-immutably", () =>
        {
            var empty = new HashMap<string, int>();
            var filled = empty.Set("a", 1).Set("b", 2);

            Expect(empty.Size).ToBe(0);
            Expect(filled.Size).ToBe(2);
            Expect(filled.Get("a")).ToBe(1);
            Expect(filled.Has("b")).ToBeTrue();

            var updated = filled.Set("a", 3);
            Expect(updated.Get("a")).ToBe(3);
            Expect(filled.Get("a")).ToBe(1);

            var removed = updated.Delete("a");
            Expect(removed.Has("a")).ToBeFalse();
            Expect(updated.Has("a")).ToBeTrue();
        });

        Check(suite, "hash-map/enumerates-keys-values-and-entries", () =>
        {
            var map = HashMap<string, int>.FromEntries(
            [
                new KeyValuePair<string, int>("x", 1),
                new KeyValuePair<string, int>("y", 2)
            ]);

            Expect(map.Keys()).ToEqual(new[] { "x", "y" });
            Expect(map.Values()).ToEqual(new[] { 1, 2 });

            var entries = map.Entries();
            Expect(entries).ToHaveLength(2);
            Expect(entries[0]).ToBe(new KeyValuePair<string, int>("x", 1));
            Expect(entries[1]).ToBe(new KeyValuePair<string, int>("y", 2));
        });
    }
}
