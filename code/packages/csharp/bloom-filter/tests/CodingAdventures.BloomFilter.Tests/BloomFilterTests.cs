using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.BloomFilter.Tests;

public static class BloomFilterTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain handles stdout usability checks.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();
        suite.Add("bloom-filter/constructor-sizes-filter", _ => { ConstructorSizesFilter(); return Verdict.Pass; });
        suite.Add("bloom-filter/explicit-constructor-sets-parameters", _ => { ExplicitConstructorSetsParameters(); return Verdict.Pass; });
        suite.Add("bloom-filter/added-elements-are-always-found", _ => { AddedElementsAreAlwaysFound(); return Verdict.Pass; });
        suite.Add("bloom-filter/empty-filter-rejects-missing-item", _ => { EmptyFilterRejectsMissingItem(); return Verdict.Pass; });
        suite.Add("bloom-filter/works-with-non-string-values", _ => { WorksWithNonStringValues(); return Verdict.Pass; });
        suite.Add("bloom-filter/over-capacity-tracks-auto-sized-filters-only", _ => { OverCapacityTracksAutoSizedFiltersOnly(); return Verdict.Pass; });
        suite.Add("bloom-filter/utility-functions-match-expected-shape", _ => { UtilityFunctionsMatchExpectedShape(); return Verdict.Pass; });
        suite.Add("bloom-filter/invalid-arguments-are-rejected", _ => { InvalidArgumentsAreRejected(); return Verdict.Pass; });
        suite.Add("bloom-filter/to-string-includes-key-fields", _ => { ToStringIncludesKeyFields(); return Verdict.Pass; });
        return suite;
    }

    private static void ConstructorSizesFilter()
    {
        var filter = new BloomFilter<string>(1000, 0.01);

        Expect(filter.BitCount > 8000).ToBeTrue();
        Expect(filter.HashCount >= 5).ToBeTrue();
        Expect(filter.BitsSet).ToBe(0);
        Expect(filter.Count).ToBe(0);
        Expect(filter.SizeBytes * 8 >= filter.BitCount).ToBeTrue();
    }

    private static void ExplicitConstructorSetsParameters()
    {
        var filter = new BloomFilter<string>(1000, 5, explicitParameters: true);

        Expect(filter.BitCount).ToBe(1000);
        Expect(filter.HashCount).ToBe(5);
        Expect(filter.IsOverCapacity).ToBeFalse();
    }

    private static void AddedElementsAreAlwaysFound()
    {
        var filter = new BloomFilter<string>(1000, 0.01);
        var words = new[] { "apple", "banana", "cherry", "date", "elderberry" };

        foreach (var word in words)
        {
            filter.Add(word);
        }

        foreach (var word in words)
        {
            Expect(filter.Contains(word)).ToBeTrue();
        }

        Expect(filter.Size).ToBe(words.Length);
        Expect(filter.BitsSet > 0).ToBeTrue();
        Expect(filter.FillRatio).ToBeGreaterThanOrEqual(0.0);
        Expect(filter.FillRatio).ToBeLessThanOrEqual(1.0);
        Expect(filter.EstimatedFalsePositiveRate > 0.0).ToBeTrue();
    }

    private static void EmptyFilterRejectsMissingItem()
    {
        var filter = new BloomFilter<string>(1000, 0.01);

        Expect(filter.Contains("not-added")).ToBeFalse();
        Expect(filter.FillRatio).ToBe(0.0);
        Expect(filter.EstimatedFalsePositiveRate).ToBe(0.0);
    }

    private static void WorksWithNonStringValues()
    {
        var filter = new BloomFilter<int>(1000, 0.01);
        filter.Add(42);
        filter.Add(100);

        Expect(filter.Contains(42)).ToBeTrue();
        Expect(filter.Contains(100)).ToBeTrue();
    }

    private static void OverCapacityTracksAutoSizedFiltersOnly()
    {
        var auto = new BloomFilter<string>(2, 0.1);
        auto.Add("a");
        auto.Add("b");
        Expect(auto.IsOverCapacity).ToBeFalse();
        auto.Add("c");
        Expect(auto.IsOverCapacity).ToBeTrue();

        var explicitFilter = new BloomFilter<string>(16, 2, true);
        for (var i = 0; i < 20; i++)
        {
            explicitFilter.Add(i.ToString());
        }

        Expect(explicitFilter.IsOverCapacity).ToBeFalse();
    }

    private static void UtilityFunctionsMatchExpectedShape()
    {
        var m100 = BloomFilter<string>.OptimalM(100, 0.01);
        var m1000 = BloomFilter<string>.OptimalM(1000, 0.01);
        Expect(m1000 > m100).ToBeTrue();
        Expect(BloomFilter<string>.OptimalM(1000, 0.001) > m1000).ToBeTrue();
        Expect(BloomFilter<string>.OptimalK(100, 1000) >= 1).ToBeTrue();
        Expect(BloomFilter<string>.CapacityForMemory(1_000_000, 0.01) > 0).ToBeTrue();
    }

    private static void InvalidArgumentsAreRejected()
    {
        Expect(() => new BloomFilter<string>(0, 0.01)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new BloomFilter<string>(100, 0.0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new BloomFilter<string>(0, 5, true)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new BloomFilter<string>(100, 0, true)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => BloomFilter<string>.OptimalM(0, 0.01)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => BloomFilter<string>.OptimalM(100, 1.0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => BloomFilter<string>.OptimalK(100, 0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => BloomFilter<string>.CapacityForMemory(0, 0.01)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new BloomFilter<string>(10, 0.1).Add(null!)).ToThrow<ArgumentNullException>();
    }

    private static void ToStringIncludesKeyFields()
    {
        var filter = new BloomFilter<string>(100, 0.01);
        filter.Add("a");

        var text = filter.ToString();
        Expect(text).ToContain("BloomFilter");
        Expect(text).ToContain("m=");
        Expect(text).ToContain("k=");
        Expect(text).ToContain("~fp=");
    }
}
