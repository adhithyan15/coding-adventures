using System.Diagnostics;
using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Lz77.Tests;

/// <summary>
/// Security regression tests: hostile headers must not drive work or memory.
/// Each case is a few bytes whose header claims an enormous count or length;
/// they must finish quickly with the data actually present.  Also round-trips
/// every input of length &lt;= 2 and a seeded random sample.
/// </summary>
public static class HostileHeadersTests
{
    public static void Register(Suite suite)
    {
        suite.Add("HostileHeadersTests/MaxCountHeaderOnly", _ => { MaxCountHeaderOnly(); return Verdict.Pass; });
        suite.Add("HostileHeadersTests/CountLargerThanRemainingBytes_YieldsPresentTokens", _ => { CountLargerThanRemainingBytes_YieldsPresentTokens(); return Verdict.Pass; });
        suite.Add("HostileHeadersTests/CountSmallerThanRemainingBytes_StopsAtCount", _ => { CountSmallerThanRemainingBytes_StopsAtCount(); return Verdict.Pass; });
        suite.Add("HostileHeadersTests/InvalidOffsets_AreRejected", _ => { InvalidOffsets_AreRejected(); return Verdict.Pass; });
        suite.Add("HostileHeadersTests/RoundTrip_EveryInputUpToLength2", _ => { RoundTrip_EveryInputUpToLength2(); return Verdict.Pass; });
        suite.Add("HostileHeadersTests/RoundTrip_SeededRandomInputs", _ => { RoundTrip_SeededRandomInputs(); return Verdict.Pass; });
    }

    private static byte[] B(params int[] v) => v.Select(x => (byte)x).ToArray();

    private static byte[] Cat(params byte[][] parts) => parts.SelectMany(p => p).ToArray();

    private static byte[] Str(string s) => Encoding.Latin1.GetBytes(s);

    private static T Quick<T>(Func<T> body)
    {
        var sw = Stopwatch.StartNew();
        var result = body();
        Expect(sw.Elapsed < TimeSpan.FromSeconds(10)).ToBeTrue();
        return result;
    }

    private static void MaxCountHeaderOnly() =>
        Expect(Quick(() => Lz77.Decompress(B(255, 255, 255, 255)))).ToHaveLength(0);

    private static void CountLargerThanRemainingBytes_YieldsPresentTokens()
    {
        var d = B(255, 255, 255, 255, 0, 0, 0, 104, 0, 0, 0, 105);
        Expect(Quick(() => Lz77.Decompress(d))).ToEqual(Str("hi"));
        Expect(Lz77.Decompress(Cat(d, B(0, 0, 0)))).ToEqual(Str("hi"));
    }

    private static void CountSmallerThanRemainingBytes_StopsAtCount() =>
        Expect(Lz77.Decompress(B(0, 0, 0, 1, 0, 0, 0, 104, 0, 0, 0, 105))).ToEqual(Str("h"));

    private static void InvalidOffsets_AreRejected()
    {
        Expect(() => Lz77.Decompress(B(0, 0, 0, 1, 0, 5, 3, 120))).ToThrow<InvalidOperationException>();
        Expect(() => Lz77.Decompress(B(0, 0, 0, 1, 0, 0, 3, 120))).ToThrow<InvalidOperationException>();
    }

    private static void RoundTrip_EveryInputUpToLength2()
    {
        var inputs = new List<byte[]> { Array.Empty<byte>() };
        for (var a = 0; a < 256; a++)
        {
            inputs.Add(B(a));
            for (var b = 0; b < 256; b++)
            {
                inputs.Add(B(a, b));
            }
        }

        foreach (var d in inputs)
        {
            Expect(Lz77.Decompress(Lz77.Compress(d))).ToEqual(d);
        }
    }

    private static void RoundTrip_SeededRandomInputs()
    {
        var rng = new Random(0x5EED);
        int[] alphabets = [2, 4, 16, 256];
        for (var i = 0; i < 300; i++)
        {
            var d = new byte[3 + rng.Next(597)];
            for (var j = 0; j < d.Length; j++)
            {
                d[j] = (byte)rng.Next(alphabets[i % 4]);
            }

            Expect(Lz77.Decompress(Lz77.Compress(d))).ToEqual(d);
        }
    }
}
