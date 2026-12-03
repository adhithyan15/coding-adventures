using CodingAdventures.ImmutableList;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.ImmutableList.Tests;

public static class ImmutableListTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        suite.Add("EmptyListHasExpectedShape", _ =>
        {
            EmptyListHasExpectedShape();
            return Verdict.Pass;
        });
        suite.Add("PushReturnsNewListAndLeavesOriginalUnchanged", _ =>
        {
            PushReturnsNewListAndLeavesOriginalUnchanged();
            return Verdict.Pass;
        });
        suite.Add("FromEnumerableAndFromSlicePreserveOrder", _ =>
        {
            FromEnumerableAndFromSlicePreserveOrder();
            return Verdict.Pass;
        });
        suite.Add("SetReturnsChangedCopy", _ =>
        {
            SetReturnsChangedCopy();
            return Verdict.Pass;
        });
        suite.Add("PopReturnsRemainderAndRemovedValue", _ =>
        {
            PopReturnsRemainderAndRemovedValue();
            return Verdict.Pass;
        });
        suite.Add("GetTryGetAndIndexerHandleBounds", _ =>
        {
            GetTryGetAndIndexerHandleBounds();
            return Verdict.Pass;
        });
        suite.Add("EnumerationUsesSnapshotOrder", _ =>
        {
            EnumerationUsesSnapshotOrder();
            return Verdict.Pass;
        });
        return RunMain.Run(suite, args);
    }

    private static void EmptyListHasExpectedShape()
    {
        var list = ImmutableList<string>.Empty;

        Expect(list.IsEmpty).ToBeTrue();
        Expect(list.Count == 0).ToBeTrue();
        Expect(list.Length).ToBe(0);
        Expect(list.Get(0)).ToBeNull();
        Expect(list.TryGet(0, out string? value)).ToBeFalse();
        Expect(value).ToBeNull();
        Expect(list).ToHaveLength(0);
        Expect(list.ToString()).ToBe("ImmutableList(count=0)");
    }

    private static void PushReturnsNewListAndLeavesOriginalUnchanged()
    {
        var empty = ImmutableList<string>.Empty;
        var one = empty.Push("hello");
        var two = one.Push("world");

        Expect(empty).ToHaveLength(0);
        Expect(one.ToArray()).ToEqual(new[] { "hello" });
        Expect(two.ToList()).ToEqual(new[] { "hello", "world" });
        Expect(two[1]).ToBe("world");
    }

    private static void FromEnumerableAndFromSlicePreserveOrder()
    {
        var list = ImmutableList<int>.FromEnumerable(new[] { 3, 1, 4 });
        var slice = ImmutableList<int>.FromSlice(new[] { 1, 5, 9 });

        Expect(list.ToArray()).ToEqual(new[] { 3, 1, 4 });
        Expect(slice.ToArray()).ToEqual(new[] { 1, 5, 9 });
        Expect(ReferenceEquals(ImmutableList<int>.Empty, ImmutableList<int>.FromEnumerable(Array.Empty<int>()))).ToBeTrue();
        Expect(() => ImmutableList<int>.FromEnumerable(null!)).ToThrow<ArgumentNullException>();
    }

    private static void SetReturnsChangedCopy()
    {
        var list = ImmutableList<string>.FromSlice(new[] { "a", "b", "c" });
        var updated = list.Set(1, "B");

        Expect(list.ToArray()).ToEqual(new[] { "a", "b", "c" });
        Expect(updated.ToArray()).ToEqual(new[] { "a", "B", "c" });
        Expect(() => list.Set(-1, "x")).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => list.Set(3, "x")).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void PopReturnsRemainderAndRemovedValue()
    {
        var list = ImmutableList<int>.FromSlice(new[] { 1, 2, 3 });
        var (two, removed) = list.Pop();
        var (one, secondRemoved) = two.Pop();
        var (empty, firstRemoved) = one.Pop();

        Expect(removed).ToBe(3);
        Expect(secondRemoved).ToBe(2);
        Expect(firstRemoved).ToBe(1);
        Expect(two.ToArray()).ToEqual(new[] { 1, 2 });
        Expect(ReferenceEquals(ImmutableList<int>.Empty, empty)).ToBeTrue();
        Expect(() => empty.Pop()).ToThrow<InvalidOperationException>();
    }

    private static void GetTryGetAndIndexerHandleBounds()
    {
        var list = ImmutableList<int>.FromSlice(new[] { 10, 20 });

        Expect(list.Get(0)).ToBe(10);
        Expect(list.Get(20)).ToBe(0);
        Expect(list.TryGet(1, out var value)).ToBeTrue();
        Expect(value).ToBe(20);
        Expect(list.TryGet(-1, out value)).ToBeFalse();
        Expect(value).ToBe(0);
        Expect(() => { _ = list[-1]; }).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => { _ = list[2]; }).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void EnumerationUsesSnapshotOrder()
    {
        var list = new ImmutableList<string>().Push("a").Push("b").Push("c");

        Expect(list.Select(item => item)).ToEqual(new[] { "a", "b", "c" });
        Expect(list.ToString()).ToBe("ImmutableList(count=3)");
    }
}
