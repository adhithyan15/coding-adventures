using System.Numerics;
using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.TestBootstrap.Tfv;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.TestBootstrap.Tests;

public sealed class L1AssertionsTests
{
    [Fact]
    public void IdentityDeepEqualityAndNegationWork()
    {
        Expect(42).ToBe(42);
        Expect(42).Not.ToBe(43);
        Expect(-0.0).Not.ToBe(+0.0);
        Expect(double.NaN).ToBe(double.NaN);
        Expect(-0.0f).Not.ToBe(+0.0f);
        Expect(float.NaN).ToBe(float.NaN);

        Expect(new object[] { 1, "hi", new byte[] { 1, 2 } }).ToEqual(new object[] { 1, "hi", new byte[] { 1, 2 } });
        Expect(new Dictionary<string, int> { ["a"] = 1, ["b"] = 2 }).ToEqual(new Dictionary<string, int> { ["b"] = 2, ["a"] = 1 });
        Expect(new ReadOnlyMemory<byte>(new byte[] { 0xab })).ToDeepEqual(TfvValue.FromBytes(new byte[] { 0xab }));
        Expect((sbyte)-5).ToDeepEqual(TfvValue.FromInt64(-5));
        Expect((byte)5).ToDeepEqual(TfvValue.FromInt64(5));
        Expect((short)-5).ToDeepEqual(TfvValue.FromInt64(-5));
        Expect((ushort)5).ToDeepEqual(TfvValue.FromInt64(5));
        Expect((uint)5).ToDeepEqual(TfvValue.FromInt64(5));
        Expect((long)-5).ToDeepEqual(TfvValue.FromInt64(-5));
        Expect((ulong)5).ToDeepEqual(TfvValue.FromInt64(5));
        Expect(BigInteger.One).ToDeepEqual(TfvValue.FromInt64(1));
        Expect(1.5f).ToDeepEqual(TfvValue.FromDouble(1.5f));
        Expect((object?)null).ToDeepEqual(TfvValue.Null);

        AssertionFailedException ex = Assert.Throws<AssertionFailedException>(() => Expect(1).ToBe(2));
        Assert.Equal(L0FailureIds.NotDeepEqual, ex.FailureId);
        Assert.Equal(1, ex.Actual);
        Assert.Equal(2, ex.Expected);
        Assert.Throws<AssertionFailedException>(() => Expect(1).Not.ToBe(1));
        Assert.Throws<AssertionFailedException>(() => Expect(1).ToEqual(2));
    }

    [Fact]
    public void BooleanNullNanInstanceAndComparisonMatchersWork()
    {
        Expect(true).ToBeTrue();
        Expect(false).ToBeFalse();
        Expect((string?)null).ToBeNull();
        Expect("x").ToNotBeNull();
        Expect(double.NaN).ToBeNaN();
        Expect(float.NaN).ToBeNaN();
        Expect(1.0).Not.ToBeNaN();
        Expect("abc").ToBeInstanceOf<string>();
        Expect("abc").Not.ToBeInstanceOf<int>();

        Expect(5).ToBeGreaterThan(4);
        Expect(5).ToBeGreaterThanOrEqual(5);
        Expect(4).ToBeLessThan(5);
        Expect(4).ToBeLessThanOrEqual(4);
        Expect(0.1 + 0.2).ToBeCloseTo(0.3, 10);
        Expect(0.301f).ToBeCloseTo(0.3, 2);

        Assert.Throws<AssertionFailedException>(() => Expect(false).ToBeTrue());
        Assert.Throws<AssertionFailedException>(() => Expect(true).ToBeFalse());
        Assert.Throws<AssertionFailedException>(() => Expect("x").ToBeNull());
        Assert.Throws<AssertionFailedException>(() => Expect((string?)null).ToNotBeNull());
        Assert.Throws<AssertionFailedException>(() => Expect("not-a-double").ToBeCloseTo(1.0));
        Assert.Throws<AssertionFailedException>(() => Expect(new object()).ToBeGreaterThan(new object()));
    }

    [Fact]
    public void ContainmentLengthAndThrowsMatchersWork()
    {
        Expect("hello world").ToContain("world");
        Expect("hello world").Not.ToContain("mars");
        Expect(new[] { 10, 20, 30 }).ToContain(20);
        Expect(new Dictionary<string, int> { ["k"] = 1 }).ToContain("k");

        Expect("abc").ToHaveLength(3);
        Expect(new[] { 1, 2 }).ToHaveLength(2);
        Expect(new List<int> { 1, 2, 3, 4 }).ToHaveLength(4);
        Expect(Enumerable.Range(0, 5)).ToHaveLength(5);
        Assert.Throws<AssertionFailedException>(() => Expect(123).ToHaveLength(1));

        Expect(() => throw new InvalidOperationException("bad state")).ToThrow();
        Expect(() => throw new InvalidOperationException("bad state")).ToThrow<InvalidOperationException>();
        Expect(() => throw new InvalidOperationException("bad state")).ToThrow("bad state");
        Expect(() => { }).Not.ToThrow();
        Expect(() => { }).Not.ToThrow<InvalidOperationException>();
        Expect(() => { }).Not.ToThrow("anything");

        AssertionFailedException noThrow = Assert.Throws<AssertionFailedException>(() => Expect(() => { }).ToThrow());
        Assert.Equal(L0FailureIds.NoError, noThrow.FailureId);

        AssertionFailedException noThrowTyped = Assert.Throws<AssertionFailedException>(() => Expect(() => { }).ToThrow<InvalidOperationException>());
        Assert.Equal(L0FailureIds.NoError, noThrowTyped.FailureId);

        AssertionFailedException wrongTyped = Assert.Throws<AssertionFailedException>(() => Expect(() => throw new ArgumentException("x")).ToThrow<InvalidOperationException>());
        Assert.Equal(L0FailureIds.WrongError, wrongTyped.FailureId);

        AssertionFailedException noThrowMsg = Assert.Throws<AssertionFailedException>(() => Expect(() => { }).ToThrow("x"));
        Assert.Equal(L0FailureIds.NoError, noThrowMsg.FailureId);

        AssertionFailedException wrongMsg = Assert.Throws<AssertionFailedException>(() => Expect(() => throw new ArgumentException("abc")).ToThrow("xyz"));
        Assert.Equal(L0FailureIds.WrongError, wrongMsg.FailureId);

        Assert.Throws<AssertionFailedException>(() => Expect(123).ToThrow());
    }

    [Fact]
    public void ToTfvValueRejectsUnsupportedTypesAndExcessiveDepth()
    {
        Assert.Throws<ArgumentException>(() => Assertions.ToTfvValue(new object()));

        List<object> deep = new();
        List<object> cur = deep;
        for (int i = 0; i < TfvValidator.MaxDepth + 1; i++)
        {
            List<object> next = new();
            cur.Add(next);
            cur = next;
        }

        Assert.Throws<ArgumentException>(() => Assertions.ToTfvValue(deep));

        Dictionary<string, object> deepDict = new();
        Dictionary<string, object> curDict = deepDict;
        for (int i = 0; i < TfvValidator.MaxDepth + 1; i++)
        {
            Dictionary<string, object> next = new();
            curDict["k"] = next;
            curDict = next;
        }

        Assert.Throws<ArgumentException>(() => Assertions.ToTfvValue(deepDict));
    }
}
