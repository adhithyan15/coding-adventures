using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.HashFunctions.Tests;

public static class HashFunctionsTests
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
        Check(suite, "hash-functions/fnv1a-known-vectors", () =>
        {
            Expect(HashFunctions.Fnv1a32(Array.Empty<byte>())).ToBe(0x811C9DC5u);
            Expect(HashFunctions.Fnv1a32("a")).ToBe(0xE40C292Cu);
            Expect(HashFunctions.Fnv1a32("abc")).ToBe(0x1A47E90Bu);
            Expect(HashFunctions.Fnv1a32("hello")).ToBe(1_335_831_723u);
            Expect(HashFunctions.Fnv1a32("foobar")).ToBe(3_214_735_720u);

            Expect(HashFunctions.Fnv1a64(Array.Empty<byte>())).ToBe(0xCBF29CE484222325UL);
            Expect(HashFunctions.Fnv1a64("a")).ToBe(0xAF63DC4C8601EC8CUL);
            Expect(HashFunctions.Fnv1a64("abc")).ToBe(0xE71FA2190541574BUL);
            Expect(HashFunctions.Fnv1a64("hello")).ToBe(0xA430D84680AABD0BUL);
        });

        Check(suite, "hash-functions/djb2-and-polynomial-known-vectors", () =>
        {
            Expect(HashFunctions.Djb2(Array.Empty<byte>())).ToBe(5_381UL);
            Expect(HashFunctions.Djb2("a")).ToBe(177_670UL);
            Expect(HashFunctions.Djb2("abc")).ToBe(193_485_963UL);

            Expect(HashFunctions.PolynomialRolling(Array.Empty<byte>())).ToBe(0UL);
            Expect(HashFunctions.PolynomialRolling("a")).ToBe(97UL);
            Expect(HashFunctions.PolynomialRolling("ab")).ToBe(3_105UL);
            Expect(HashFunctions.PolynomialRolling("abc")).ToBe(96_354UL);
            Expect(HashFunctions.PolynomialRolling("abc", 37, 1_000_000_007)).ToBe((97UL * 37 + 98) * 37 + 99);
            Expect(() => HashFunctions.PolynomialRolling("abc", modulus: 0)).ToThrow<ArgumentOutOfRangeException>();
        });

        Check(suite, "hash-functions/murmur3-known-vectors", () =>
        {
            Expect(HashFunctions.Murmur3_32(Array.Empty<byte>())).ToBe(0u);
            Expect(HashFunctions.Murmur3_32(Array.Empty<byte>(), 1)).ToBe(0x514E28B7u);
            Expect(HashFunctions.Murmur3_32("a")).ToBe(0x3C2569B2u);
            Expect(HashFunctions.Murmur3_32("abc")).ToBe(0xB3DD93FAu);
            Expect(HashFunctions.Murmur3_32("abcd")).ToBe(0x43ED676Au);
        });

        Check(suite, "hash-functions/siphash-known-vectors-and-string-helpers", () =>
        {
            var key = Enumerable.Range(0, 16).Select(value => (byte)value).ToArray();

            Expect(HashFunctions.SipHash24(Array.Empty<byte>(), key)).ToBe(0x726FDB47DD0E0E31UL);
            Expect(HashFunctions.SipHash24(new byte[] { 0 }, key)).ToBe(0x74F839C593DC67FDUL);
            Expect(HashFunctions.HashStringFnv1a32("hello")).ToBe(HashFunctions.Fnv1a32("hello"));
            Expect(HashFunctions.HashStringSipHash("hello", key)).ToBe(HashFunctions.SipHash24("hello"u8.ToArray(), key));
            Expect(() => HashFunctions.SipHash24(Array.Empty<byte>(), new byte[8])).ToThrow<ArgumentException>();
        });

        Check(suite, "hash-functions/strategy-types-forward-to-free-functions", () =>
        {
            IHashFunction[] strategies =
            [
                new Fnv1a32(),
                new Fnv1a64(),
                new Djb2Hash(),
                new PolynomialRollingHash(),
                new Murmur3_32(),
                new SipHash24(new byte[16]),
            ];

            var input = "abc"u8.ToArray();

            Expect((uint)strategies[0].Hash(input)).ToBe(HashFunctions.Fnv1a32(input));
            Expect(strategies[1].Hash(input)).ToBe(HashFunctions.Fnv1a64(input));
            Expect(strategies[2].Hash(input)).ToBe(HashFunctions.Djb2(input));
            Expect(strategies[3].Hash(input)).ToBe(HashFunctions.PolynomialRolling(input));
            Expect((uint)strategies[4].Hash(input)).ToBe(HashFunctions.Murmur3_32(input));
            Expect(strategies[5].Hash(input)).ToBe(HashFunctions.SipHash24(input, new byte[16]));
            Expect(strategies.Select(strategy => strategy.OutputBits).ToArray()).ToEqual(new[] { 32, 64, 64, 64, 32, 64 });
        });

        Check(suite, "hash-functions/distribution-test-matches-exact-constant-hash-math", () =>
        {
            var inputs = new[]
            {
                "a"u8.ToArray(),
                "b"u8.ToArray(),
                "c"u8.ToArray(),
                "d"u8.ToArray(),
            };

            Expect(HashFunctions.DistributionTest(_ => 0UL, inputs, 4)).ToBe(12.0);
            Expect(() => HashFunctions.DistributionTest(_ => 0UL, inputs, 0)).ToThrow<ArgumentOutOfRangeException>();
            Expect(() => HashFunctions.DistributionTest(_ => 0UL, Array.Empty<byte[]>(), 4)).ToThrow<ArgumentException>();
        });

        Check(suite, "hash-functions/avalanche-score-handles-small-samples", () =>
        {
            Expect(HashFunctions.AvalancheScore(_ => 0UL, 32, sampleSize: 1)).ToBe(0.0);
            Expect(() => HashFunctions.AvalancheScore(_ => 0UL, 65, sampleSize: 1)).ToThrow<ArgumentOutOfRangeException>();
            Expect(() => HashFunctions.AvalancheScore(_ => 0UL, 32, sampleSize: 0)).ToThrow<ArgumentOutOfRangeException>();
        });
    }
}
