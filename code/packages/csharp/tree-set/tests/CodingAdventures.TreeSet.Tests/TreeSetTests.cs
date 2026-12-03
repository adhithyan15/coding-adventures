using System.Text;
using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.TreeSet;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.TreeSet.Tests;

public static class TreeSetTests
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
        Register(suite, "construction-and-mutation-collapse-duplicates", ConstructionAndMutationCollapseDuplicates);
        Register(suite, "min-max-predecessor-successor-and-rank", MinMaxPredecessorSuccessorAndRankWork);
        Register(suite, "by-rank-kth-and-range-sorted", ByRankKthAndRangeReturnSortedResults);
        Register(suite, "set-algebra-does-not-mutate-inputs", SetAlgebraDoesNotMutateInputs);
        Register(suite, "predicates-and-equality-compare-contents", PredicatesAndEqualityCompareSetContents);
        Register(suite, "iteration-and-to-string-sorted-order", IterationAndToStringUseSortedOrder);
        Register(suite, "stress-matches-framework-sorted-set", StressMatchesFrameworkSortedSet);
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

    private static void ConstructionAndMutationCollapseDuplicates()
    {
        var set = new TreeSet<int>([3, 1, 4, 1, 5]);

        set.Add(9).Add(2).Add(6).Add(5);

        Expect(set.Count).ToBe(7);
        Expect(set.Size).ToBe(7);
        Expect(set.IsEmpty).ToBeFalse();
        Expect(set.Contains(9)).ToBeTrue();
        Expect(set.Has(3)).ToBeTrue();
        Expect(set.Contains(8)).ToBeFalse();
        Expect(set.Remove(4)).ToBeTrue();
        Expect(set.Delete(9)).ToBeTrue();
        Expect(set.Discard(99)).ToBeFalse();
        Expect(set.ToList()).ToEqual(new[] { 1, 2, 3, 5, 6 });
    }

    private static void MinMaxPredecessorSuccessorAndRankWork()
    {
        var set = new TreeSet<int>([10, 20, 30, 40, 50]);

        Expect(set.Min()).ToBe(10);
        Expect(set.Max()).ToBe(50);
        Expect(set.First()).ToBe(10);
        Expect(set.Last()).ToBe(50);
        Expect(new TreeSet<string>().Min()).ToBeNull();
        Expect(new TreeSet<string>(["alpha"]).Predecessor("alpha")).ToBeNull();
        Expect(set.Predecessor(25)).ToBe(20);
        Expect(set.Successor(25)).ToBe(30);
        Expect(new TreeSet<string>(["alpha"]).Successor("alpha")).ToBeNull();
        Expect(set.Rank(30)).ToBe(2);
        Expect(set.Rank(15)).ToBe(1);
    }

    private static void ByRankKthAndRangeReturnSortedResults()
    {
        var set = new TreeSet<int>(Enumerable.Range(1, 10));

        Expect(set.ByRank(0)).ToBe(1);
        Expect(set.ByRank(9)).ToBe(10);
        var words = new TreeSet<string>(["alpha", "beta"]);
        Expect(words.ByRank(-1)).ToBeNull();
        Expect(words.ByRank(2)).ToBeNull();
        Expect(set.KthSmallest(3)).ToBe(3);
        Expect(words.KthSmallest(0)).ToBeNull();
        Expect(set.Range(3, 7)).ToEqual(new[] { 3, 4, 5, 6, 7 });
        Expect(set.Range(3, 7, inclusive: false)).ToEqual(new[] { 4, 5, 6 });
        Expect(set.Range(7, 3)).ToHaveLength(0);
        Expect(set.ToSortedArray()).ToEqual(set.ToList());
    }

    private static void SetAlgebraDoesNotMutateInputs()
    {
        var a = new TreeSet<int>([1, 2, 3, 4]);
        var b = new TreeSet<int>([3, 4, 5, 6]);

        Expect(a.Union(b).ToList()).ToEqual(new[] { 1, 2, 3, 4, 5, 6 });
        Expect(a.Intersection(b).ToList()).ToEqual(new[] { 3, 4 });
        Expect(a.Difference(b).ToList()).ToEqual(new[] { 1, 2 });
        Expect(a.SymmetricDifference(b).ToList()).ToEqual(new[] { 1, 2, 5, 6 });
        Expect(a.ToList()).ToEqual(new[] { 1, 2, 3, 4 });
        Expect(b.ToList()).ToEqual(new[] { 3, 4, 5, 6 });
    }

    private static void PredicatesAndEqualityCompareSetContents()
    {
        var small = new TreeSet<int>([2, 3]);
        var large = new TreeSet<int>([1, 2, 3, 4]);
        var disjoint = new TreeSet<int>([8, 9]);
        var same = new TreeSet<int>([3, 2]);

        Expect(small.IsSubset(large)).ToBeTrue();
        Expect(large.IsSuperset(small)).ToBeTrue();
        Expect(small.IsDisjoint(disjoint)).ToBeTrue();
        Expect(small.IsDisjoint(large)).ToBeFalse();
        Expect(small).ToBe(same);
        Expect(small.GetHashCode()).ToBe(same.GetHashCode());
        Expect(small).Not.ToBe(large);
    }

    private static void IterationAndToStringUseSortedOrder()
    {
        var set = new TreeSet<int>([5, 2, 8, 1, 9, 3]);

        Expect(set.ToArray()).ToEqual(new[] { 1, 2, 3, 5, 8, 9 });
        Expect(set.ToString()).ToBe("TreeSet([1, 2, 3, 5, 8, 9])");
    }

    private static void StressMatchesFrameworkSortedSet()
    {
        var ours = new TreeSet<int>();
        var reference = new SortedSet<int>();
        var random = new Random(314);

        for (var i = 0; i < 500; i++)
        {
            var key = random.Next(300);
            ours.Add(key);
            reference.Add(key);
        }

        foreach (var key in reference.Take(200).ToList())
        {
            Expect(ours.Remove(key)).ToBe(reference.Remove(key));
        }

        for (var i = 0; i < 300; i++)
        {
            var key = random.Next(600);
            if (random.Next(2) == 0)
            {
                ours.Add(key);
                reference.Add(key);
            }
            else
            {
                Expect(ours.Remove(key)).ToBe(reference.Remove(key));
            }
        }

        Expect(ours.ToList()).ToEqual(reference);
        Expect(ours.Min()).ToBe(reference.Min);
        Expect(ours.Max()).ToBe(reference.Max);
    }
}
