using System.Text;
using CodingAdventures.BTree;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.BTree.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="BTree{TKey, TValue}"/>.
/// Verifies node splitting, borrow/merge deletion, min/max/range queries,
/// error conditions, and randomized parity against <see cref="SortedDictionary{TKey, TValue}"/>.
/// </summary>
public static class BTreeTests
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

        suite.Add("b-tree/constructor-rejects-invalid-degree", _ =>
        {
            Expect(() => new BTree<int, string>(1)).ToThrow<ArgumentOutOfRangeException>();

            BTree<int, string> tree = new();
            Expect(tree.IsEmpty).ToBeTrue();
            Expect(tree.Height()).ToBe(0);
            Expect(tree.IsValid()).ToBeTrue();
            Expect(tree.MinimumDegree).ToBe(2);
            return Verdict.Pass;
        });

        suite.Add("b-tree/insert-search-and-update", _ =>
        {
            BTree<int, string> tree = new(3);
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

        suite.Add("b-tree/sequential-inserts-split-root-and-traverse", _ =>
        {
            BTree<int, string> tree = new(2);
            for (int i = 0; i < 100; i++)
            {
                tree.Insert(i, $"v{i}");
                Expect(tree.IsValid()).ToBeTrue();
            }

            Expect(tree.Count).ToBe(100);
            Expect(tree.Height()).ToBeGreaterThan(0);
            Expect(tree.InOrder().Select(entry => entry.Key)).ToEqual(Enumerable.Range(0, 100));
            return Verdict.Pass;
        });

        suite.Add("b-tree/delete-handles-borrow-merge-and-root-shrink", _ =>
        {
            BTree<int, string> tree = new(2);
            for (int i = 1; i <= 25; i++)
            {
                tree.Insert(i, $"v{i}");
            }

            int[] deletionOrder = { 7, 12, 1, 25, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 2, 3, 4, 5, 6, 8, 9, 10 };
            foreach (int key in deletionOrder)
            {
                tree.Delete(key);
                Expect(tree.Contains(key)).ToBeFalse();
                Expect(tree.IsValid()).ToBeTrue();
            }

            Expect(tree.Count).ToBe(1);
            Expect(tree.MinKey()).ToBe(11);
            Expect(tree.MaxKey()).ToBe(11);
            Expect(tree.Height()).ToBe(0);
            return Verdict.Pass;
        });

        suite.Add("b-tree/delete-missing-key-throws", _ =>
        {
            BTree<int, string> tree = new();
            tree.Insert(10, "ten");

            Expect(() => tree.Delete(99)).ToThrow<KeyNotFoundException>();
            Expect(tree.Contains(10)).ToBeTrue();
            Expect(tree.IsValid()).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("b-tree/min-max-and-range-query", _ =>
        {
            BTree<int, string> tree = new(3);
            for (int i = 1; i <= 50; i++)
            {
                tree.Insert(i, $"v{i}");
            }

            Expect(tree.MinKey()).ToBe(1);
            Expect(tree.MaxKey()).ToBe(50);
            Expect(tree.RangeQuery(10, 20).Select(entry => entry.Key)).ToEqual(Enumerable.Range(10, 11));
            Expect(tree.RangeQuery(60, 70)).ToHaveLength(0);
            Expect(tree.IsValid()).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("b-tree/empty-min-max-throw-and-range-empty", _ =>
        {
            BTree<int, string> tree = new();

            Expect(() => tree.MinKey()).ToThrow<InvalidOperationException>();
            Expect(() => tree.MaxKey()).ToThrow<InvalidOperationException>();
            Expect(tree.RangeQuery(1, 10)).ToHaveLength(0);
            Expect(tree.InOrder()).ToHaveLength(0);
            Expect(tree.ToString()).ToBe("BTree(t=2, size=0, height=0)");
            return Verdict.Pass;
        });

        suite.Add("b-tree/stress-matches-sorted-dictionary", _ =>
        {
            BTree<int, string> tree = new(3);
            SortedDictionary<int, string> reference = new();
            Random random = new(1234);
            List<int> keys = Enumerable.Range(0, 400).OrderBy(_key => random.Next()).ToList();

            foreach (int key in keys)
            {
                string value = $"v{key}";
                tree.Insert(key, value);
                reference[key] = value;
            }

            foreach (int key in keys)
            {
                Expect(tree.Search(key)).ToBe(reference[key]);
            }

            foreach (int key in keys.Take(175))
            {
                tree.Delete(key);
                reference.Remove(key);
            }

            for (int i = 0; i < 100; i++)
            {
                int key = random.Next(600);
                if (random.Next(2) == 0)
                {
                    tree.Insert(key, $"v{key}");
                    reference[key] = $"v{key}";
                }
                else if (reference.Remove(key))
                {
                    tree.Delete(key);
                }
            }

            Expect(tree.Count).ToBe(reference.Count);
            Expect(tree.IsValid()).ToBeTrue();
            Expect(tree.InOrder().Select(entry => entry.Key)).ToEqual(reference.Keys);
            return Verdict.Pass;
        });

        return suite;
    }
}
