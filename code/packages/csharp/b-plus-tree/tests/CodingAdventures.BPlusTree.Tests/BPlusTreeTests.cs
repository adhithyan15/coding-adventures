using System.Text;
using CodingAdventures.BPlusTree;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.BPlusTree.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="BPlusTree{TKey, TValue}"/>.
/// Verifies leaf splitting, linked-leaf range/full scans, deletion, null-value
/// retention, null-key rejection, and randomized parity against <see cref="SortedDictionary{TKey, TValue}"/>.
/// </summary>
public static class BPlusTreeTests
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

        suite.Add("b-plus-tree/constructor-rejects-invalid-degree", _ =>
        {
            Expect(() => new BPlusTree<int, string>(1)).ToThrow<ArgumentOutOfRangeException>();

            BPlusTree<int, string> tree = new();
            Expect(tree.MinimumDegree).ToBe(2);
            Expect(tree.Count).ToBe(0);
            Expect(tree.Size).ToBe(0);
            Expect(tree.IsEmpty).ToBeTrue();
            Expect(tree.Height()).ToBe(0);
            Expect(tree.IsValid()).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("b-plus-tree/insert-search-and-update", _ =>
        {
            BPlusTree<int, string> tree = new(3);
            foreach (int key in new[] { 10, 5, 20, 1, 15, 30 })
            {
                tree.Insert(key, $"v{key}");
            }

            tree.Insert(15, "updated");

            Expect(tree.Count).ToBe(6);
            Expect(tree.Contains(20)).ToBeTrue();
            Expect(tree.Contains(99)).ToBeFalse();
            Expect(tree.Search(15)).ToBe("updated");
            Expect(tree.Search(99)).ToBeNull();
            Expect(tree.IsValid()).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("b-plus-tree/contains-handles-null-values", _ =>
        {
            BPlusTree<int, string?> tree = new();

            tree.Insert(42, null);

            Expect(tree.Contains(42)).ToBeTrue();
            Expect(tree.Search(42)).ToBeNull();
            Expect(tree.IsValid()).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("b-plus-tree/null-keys-rejected", _ =>
        {
            BPlusTree<string, int> tree = new();

            Expect(() => tree.Insert(null!, 1)).ToThrow<ArgumentNullException>();
            Expect(() => tree.Search(null!)).ToThrow<ArgumentNullException>();
            Expect(() => tree.Contains(null!)).ToThrow<ArgumentNullException>();
            Expect(() => tree.Delete(null!)).ToThrow<ArgumentNullException>();
            Expect(() => tree.RangeScan(null!, "z")).ToThrow<ArgumentNullException>();
            Expect(() => tree.RangeScan("a", null!)).ToThrow<ArgumentNullException>();
            return Verdict.Pass;
        });

        suite.Add("b-plus-tree/sequential-inserts-split-and-traverse", _ =>
        {
            BPlusTree<int, string> tree = new(2);
            for (int key = 1; key <= 3; key++)
            {
                tree.Insert(key, $"v{key}");
            }

            Expect(tree.Height()).ToBe(0);

            for (int key = 4; key <= 50; key++)
            {
                tree.Insert(key, $"v{key}");
                Expect(tree.IsValid()).ToBeTrue();
            }

            Expect(tree.Height()).ToBeGreaterThanOrEqual(2);
            Expect(tree.FullScan().Select(entry => entry.Key)).ToEqual(Enumerable.Range(1, 50));
            Expect(tree.Select(entry => entry.Key)).ToEqual(tree.FullScan().Select(entry => entry.Key));
            return Verdict.Pass;
        });

        suite.Add("b-plus-tree/range-scan-inclusive-and-rejects-inverted", _ =>
        {
            BPlusTree<int, string> tree = new(2);
            foreach (int key in new[] { 9, 3, 7, 1, 5, 2, 8, 4, 6, 10 })
            {
                tree.Insert(key, $"v{key}");
            }

            Expect(tree.RangeScan(3, 7).Select(entry => entry.Key)).ToEqual(new[] { 3, 4, 5, 6, 7 });
            Expect(tree.RangeQuery(3, 7).Select(entry => entry.Key)).ToEqual(new[] { 3, 4, 5, 6, 7 });
            Expect(tree.RangeScan(11, 20)).ToHaveLength(0);
            Expect(() => tree.RangeScan(7, 3)).ToThrow<ArgumentException>();
            return Verdict.Pass;
        });

        suite.Add("b-plus-tree/min-max-and-empty-edges", _ =>
        {
            BPlusTree<int, string> tree = new();

            Expect(() => tree.MinKey()).ToThrow<InvalidOperationException>();
            Expect(() => tree.MaxKey()).ToThrow<InvalidOperationException>();
            Expect(tree.FullScan()).ToHaveLength(0);
            Expect(tree.InOrder()).ToHaveLength(0);
            Expect(tree.RangeScan(1, 10)).ToHaveLength(0);
            Expect(tree.ToString()).ToBe("BPlusTree(t=2, size=0, height=0)");

            tree.Insert(20, "twenty");
            tree.Insert(10, "ten");
            tree.Insert(30, "thirty");

            Expect(tree.MinKey()).ToBe(10);
            Expect(tree.MaxKey()).ToBe(30);
            Expect(tree.ToString()).ToBe("BPlusTree(t=2, size=3, height=0)");
            return Verdict.Pass;
        });

        suite.Add("b-plus-tree/delete-removes-keys-and-missing-noop", _ =>
        {
            BPlusTree<int, string> tree = new(2);
            for (int key = 1; key <= 25; key++)
            {
                tree.Insert(key, $"v{key}");
            }

            foreach (int key in new[] { 7, 12, 1, 25, 13, 14, 15, 16, 17, 18 })
            {
                tree.Delete(key);
                Expect(tree.Contains(key)).ToBeFalse();
                Expect(tree.IsValid()).ToBeTrue();
            }

            tree.Delete(99);

            Expect(tree.Count).ToBe(15);
            Expect(tree.MinKey()).ToBe(2);
            Expect(tree.MaxKey()).ToBe(24);
            Expect(tree.Height()).ToBeGreaterThan(0);
            return Verdict.Pass;
        });

        suite.Add("b-plus-tree/multiple-minimum-degrees-stay-valid", _ =>
        {
            foreach (int degree in new[] { 2, 3, 5, 8 })
            {
                BPlusTree<int, string> tree = new(degree);
                for (int key = 100; key >= 1; key--)
                {
                    tree.Insert(key, $"v{key}");
                }

                Expect(tree.IsValid()).ToBeTrue();
                Expect(tree.FullScan().Select(entry => entry.Key)).ToEqual(Enumerable.Range(1, 100));
            }

            return Verdict.Pass;
        });

        suite.Add("b-plus-tree/stress-matches-sorted-dictionary", _ =>
        {
            BPlusTree<int, string?> tree = new(3);
            SortedDictionary<int, string?> reference = new();
            Random random = new(1234);

            for (int step = 0; step < 500; step++)
            {
                int key = random.Next(200);
                if (random.Next(4) == 0)
                {
                    tree.Delete(key);
                    reference.Remove(key);
                }
                else
                {
                    string? value = random.Next(5) == 0 ? null : $"v{step}";
                    tree.Insert(key, value);
                    reference[key] = value;
                }

                Expect(tree.Count).ToBe(reference.Count);
                Expect(tree.IsValid()).ToBeTrue();
                Expect(tree.FullScan().Select(entry => entry.Key)).ToEqual(reference.Keys);
                foreach (KeyValuePair<int, string?> entry in reference)
                {
                    Expect(tree.Contains(entry.Key)).ToBeTrue();
                    Expect(tree.Search(entry.Key)).ToBe(entry.Value);
                }
            }

            return Verdict.Pass;
        });

        return suite;
    }
}
