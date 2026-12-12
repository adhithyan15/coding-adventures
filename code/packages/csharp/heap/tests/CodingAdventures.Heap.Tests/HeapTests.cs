using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Heap.Tests;

public static class HeapTests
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
        Check(suite, "heap/min-heap-pushes-and-pops-in-ascending-order", () =>
        {
            var heap = new MinHeap<int>();
            foreach (var value in new[] { 5, 3, 8, 1, 4 })
            {
                heap.Push(value);
            }

            Expect(heap.Peek()).ToBe(1);
            Expect(PopAll(heap)).ToEqual(new[] { 1, 3, 4, 5, 8 });
        });

        Check(suite, "heap/max-heap-pushes-and-pops-in-descending-order", () =>
        {
            var heap = new MaxHeap<int>();
            foreach (var value in new[] { 5, 3, 8, 1, 4 })
            {
                heap.Push(value);
            }

            Expect(heap.Peek()).ToBe(8);
            Expect(PopAll(heap)).ToEqual(new[] { 8, 5, 4, 3, 1 });
        });

        Check(suite, "heap/throws-on-empty-pop-and-peek", () =>
        {
            var heap = new MinHeap<int>();
            Expect(() => heap.Pop()).ToThrow<InvalidOperationException>();
            Expect(() => heap.Peek()).ToThrow<InvalidOperationException>();
        });

        Check(suite, "heap/builds-from-enumerable-and-preserves-all-elements", () =>
        {
            var heap = MinHeap<int>.FromEnumerable([9, 2, 7, 1, 5]);
            Expect(PopAll(heap)).ToEqual(new[] { 1, 2, 5, 7, 9 });
        });

        Check(suite, "heap/pure-functions-cover-sorting-and-top-k", () =>
        {
            var values = new[] { 3, 1, 4, 1, 5, 9, 2, 6 };
            Expect(HeapFunctions.HeapSort(values)).ToEqual(new[] { 1, 1, 2, 3, 4, 5, 6, 9 });
            Expect(HeapFunctions.NLargest(values, 3)).ToEqual(new[] { 9, 6, 5 });
            Expect(HeapFunctions.NSmallest(values, 3)).ToEqual(new[] { 1, 1, 2 });
        });

        Check(suite, "heap/supports-custom-comparators", () =>
        {
            Comparator<string> comparator = (left, right) => left.Length.CompareTo(right.Length);
            var heap = MinHeap<string>.FromEnumerable(["aaaa", "bb", "c", "ddd"], comparator);
            Expect(PopAll(heap)).ToEqual(new[] { "c", "bb", "ddd", "aaaa" });
        });
    }

    private static List<int> PopAll(MinHeap<int> heap)
    {
        var values = new List<int>();
        while (!heap.IsEmpty())
        {
            values.Add(heap.Pop());
        }

        return values;
    }

    private static List<int> PopAll(MaxHeap<int> heap)
    {
        var values = new List<int>();
        while (!heap.IsEmpty())
        {
            values.Add(heap.Pop());
        }

        return values;
    }

    private static List<string> PopAll(MinHeap<string> heap)
    {
        var values = new List<string>();
        while (!heap.IsEmpty())
        {
            values.Add(heap.Pop());
        }

        return values;
    }
}
