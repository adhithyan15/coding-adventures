using System.Diagnostics;
using System.Text;
using CodingAdventures.Lz78;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Lz78.Tests;

/// <summary>
/// Security regression tests: hostile headers must not drive work or memory.
/// Each case is a few bytes whose header claims an enormous count or length;
/// they must finish quickly with the data actually present.  Also round-trips
/// every input of length &lt;= 2 and a seeded random sample.
/// </summary>
public static class HostileHeadersTests
{
    private static byte[] B(params int[] v) => v.Select(x => (byte)x).ToArray();

    private static byte[] Cat(params byte[][] parts) => parts.SelectMany(p => p).ToArray();

    private static byte[] U32(uint v) => B((int)(v >> 24) & 255, (int)(v >> 16) & 255, (int)(v >> 8) & 255, (int)v & 255);

    private static byte[] Str(string s) => Encoding.Latin1.GetBytes(s);

    private static T Quick<T>(Func<T> body)
    {
        var sw = Stopwatch.StartNew();
        var result = body();
        Expect(sw.Elapsed < TimeSpan.FromSeconds(10)).ToBeTrue();
        return result;
    }

    private static byte[] Hdr(uint len, uint count) => Cat(U32(len), U32(count));

    public static void Register(Suite suite)
    {
        suite.Add("HostileHeadersTests/MaxHeaderOnly", _ =>
        {
            Expect(Quick(() => Lz78.Decompress(Enumerable.Repeat((byte)255, 8).ToArray()))).ToHaveLength(0);
            return Verdict.Pass;
        });

        suite.Add("HostileHeadersTests/MaxLengthZeroTokens", _ =>
        {
            Expect(Quick(() => Lz78.Decompress(Hdr(0xFFFFFFFF, 0)))).ToHaveLength(0);
            return Verdict.Pass;
        });

        suite.Add("HostileHeadersTests/CountLargerThanRemainingBytes_YieldsPresentTokens", _ =>
        {
            Expect(Quick(() => Lz78.Decompress(Cat(Hdr(2, 0xFFFFFFFF), B(0, 0, 104, 0, 0, 0, 105, 0))))).ToEqual(Str("hi"));
            return Verdict.Pass;
        });

        suite.Add("HostileHeadersTests/LengthLargerThanTokensSupply", _ =>
        {
            Expect(Quick(() => Lz78.Decompress(Cat(Hdr(0xFFFFFFFF, 1), B(0, 0, 104, 0))))).ToEqual(Str("h"));
            return Verdict.Pass;
        });

        suite.Add("HostileHeadersTests/DanglingDictIndex_IsRejected", _ =>
        {
            Expect(() => Lz78.Decompress(Cat(Hdr(10, 2), B(0, 0, 97, 0, 0x27, 0x0F, 98, 0)))).ToThrow<InvalidOperationException>();
            return Verdict.Pass;
        });

        suite.Add("HostileHeadersTests/ChainTokens_StopAtDeclaredLength", _ =>
        {
            const int n = 20000;
            var body = new List<byte>();
            for (var i = 0; i < n; i++)
            {
                body.AddRange(B(i >> 8, i & 255, 97, 0));
            }

            var d = Cat(Hdr(1000, n), body.ToArray());
            Expect(Quick(() => Lz78.Decompress(d)).Length).ToBe(1000);
            return Verdict.Pass;
        });

        suite.Add("HostileHeadersTests/RoundTrip_EveryInputUpToLength2", _ =>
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
                Expect(Lz78.Decompress(Lz78.Compress(d))).ToEqual(d);
            }

            return Verdict.Pass;
        });

        suite.Add("HostileHeadersTests/RoundTrip_SeededRandomInputs", _ =>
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

                Expect(Lz78.Decompress(Lz78.Compress(d))).ToEqual(d);
            }

            return Verdict.Pass;
        });
    }
}
