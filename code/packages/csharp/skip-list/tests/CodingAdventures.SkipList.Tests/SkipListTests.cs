using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.SkipList.Tests;

public static class SkipListTests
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
        Register(suite, "inserts-searches-and-deletes-in-sorted-order", InsertsSearchesAndDeletesInSortedOrder);
        Register(suite, "computes-rank-and-by-rank-consistently", ComputesRankAndByRankConsistently);
        Register(suite, "returns-bounded-ranges", ReturnsBoundedRanges);
        Register(suite, "supports-custom-comparators-for-composite-keys", SupportsCustomComparatorsForCompositeKeys);
        Register(suite, "exposes-helpers-and-boundary-behaviors", ExposesHelpersAndBoundaryBehaviors);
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

    private static void ExpectEntries(IReadOnlyList<KeyValuePair<int, string>> actual, params (int Key, string Value)[] expected)
    {
        Expect(actual).ToHaveLength(expected.Length);
        for (int i = 0; i < expected.Length; i++)
        {
            Expect(actual[i].Key).ToBe(expected[i].Key);
            Expect(actual[i].Value).ToBe(expected[i].Value);
        }
    }

    private static void InsertsSearchesAndDeletesInSortedOrder()
    {
        var list = new SkipList<int, string>();
        list.Insert(20, "b");
        list.Insert(10, "a");
        list.Insert(30, "c");

        Expect(list.ToList()).ToEqual(new[] { 10, 20, 30 });
        Expect(list.Search(20)).ToBe("b");
        Expect(list.Delete(20)).ToBeTrue();
        Expect(list.Search(20)).ToBeNull();
        Expect(list.ToList()).ToEqual(new[] { 10, 30 });
    }

    private static void ComputesRankAndByRankConsistently()
    {
        var list = new SkipList<int, string>();
        foreach (var key in new[] { 50, 10, 30, 20 })
        {
            list.Insert(key, key.ToString());
        }

        Expect(list.Rank(10)).ToBe(0);
        Expect(list.Rank(20)).ToBe(1);
        Expect(list.ByRank(2)).ToBe(30);

        var stringList = new SkipList<string, int>();
        stringList.Insert("alpha", 1);
        Expect(stringList.ByRank(10)).ToBeNull();
    }

    private static void ReturnsBoundedRanges()
    {
        var list = new SkipList<int, string>();
        foreach (var key in new[] { 10, 20, 30, 40, 50 })
        {
            list.Insert(key, key.ToString());
        }

        ExpectEntries(
            list.Range(15, 45, inclusive: true),
            (20, "20"),
            (30, "30"),
            (40, "40"));

        ExpectEntries(
            list.Range(10, 40, inclusive: false),
            (20, "20"),
            (30, "30"));
    }

    private static void SupportsCustomComparatorsForCompositeKeys()
    {
        Comparator<(int Score, string Member)> comparator = (left, right) =>
        {
            var byScore = left.Score.CompareTo(right.Score);
            return byScore != 0 ? byScore : StringComparer.Ordinal.Compare(left.Member, right.Member);
        };

        var list = new SkipList<(int Score, string Member), string>(comparator);
        list.Insert((10, "b"), "b");
        list.Insert((10, "a"), "a");
        list.Insert((5, "z"), "z");

        var items = list.ToList();
        Expect(items).ToHaveLength(3);
        Expect(items[0]).ToBe((5, "z"));
        Expect(items[1]).ToBe((10, "a"));
        Expect(items[2]).ToBe((10, "b"));
    }

    private static void ExposesHelpersAndBoundaryBehaviors()
    {
        var list = SkipList<int, string>.WithParams(maxLevel: -1, probability: 2);
        var emptyStrings = new SkipList<string, int>();
        Expect(list.IsEmpty()).ToBeTrue();
        Expect(list.MaxLevel()).ToBe(1);
        Expect(list.Probability()).ToBe(0.5);
        Expect(list.CurrentMax()).ToBe(1);
        Expect(emptyStrings.Min()).ToBeNull();
        Expect(emptyStrings.Max()).ToBeNull();
        Expect(list.RangeQuery(10, 1, inclusive: true)).ToHaveLength(0);

        list.Insert(1, "one");
        list.Insert(2, "two");
        list.Insert(2, "two-updated");
        list.Insert(3, "three");

        Expect(list.Contains(2)).ToBeTrue();
        Expect(list.ContainsKey(3)).ToBeTrue();
        Expect(list.Contains(99)).ToBeFalse();
        Expect(list.Search(2)).ToBe("two-updated");
        Expect(list.Len()).ToBe(3);
        Expect(list.Size()).ToBe(3);
        Expect(list.Min()).ToBe(1);
        Expect(list.Max()).ToBe(3);
        Expect(list.ByRank(0)).ToBe(1);
        Expect(list.Rank(99)).ToBeNull();
        Expect(list.CurrentMax()).ToBeGreaterThanOrEqual(1);
        ExpectEntries(
            list.Entries(),
            (1, "one"),
            (2, "two-updated"),
            (3, "three"));
        Expect(list.Delete(3)).ToBeTrue();
        Expect(list.Delete(3)).ToBeFalse();
    }
}
