using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using Sha1Algorithm = CodingAdventures.Sha1.Sha1;

namespace CodingAdventures.Sha1.Tests;

public static class Sha1Tests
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
        Register(suite, "hash-matches-fips-vectors/empty", () => HashMatchesFipsVectors("", "da39a3ee5e6b4b0d3255bfef95601890afd80709"));
        Register(suite, "hash-matches-fips-vectors/abc", () => HashMatchesFipsVectors("abc", "a9993e364706816aba3e25717850c26c9cd0d89d"));
        Register(suite, "hash-matches-fips-vectors/448bit", () => HashMatchesFipsVectors("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", "84983e441c3bd26ebaae4aa1f95129e5e54670f1"));
        Register(suite, "hash-handles-large-input", HashHandlesLargeInput);
        Register(suite, "hex-digest-is-lowercase", HexDigestIsLowercase);
        Register(suite, "hash-rejects-null", HashRejectsNull);
        Register(suite, "streaming-matches-one-shot-across-chunking", StreamingMatchesOneShotAcrossChunking);
        Register(suite, "streaming-digest-is-non-destructive-and-chainable", StreamingDigestIsNonDestructiveAndChainable);
        Register(suite, "streaming-can-continue-after-digest", StreamingCanContinueAfterDigest);
        Register(suite, "copy-is-independent", CopyIsIndependent);
        Register(suite, "update-rejects-null", UpdateRejectsNull);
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

    private static void HashMatchesFipsVectors(string input, string expected)
    {
        var data = Encoding.ASCII.GetBytes(input);

        Expect(Sha1Algorithm.Hash(data).Length).ToBe(Sha1Algorithm.DigestLength);
        Expect(Sha1Algorithm.HashHex(data)).ToBe(expected);
    }

    private static void HashHandlesLargeInput()
    {
        var data = Enumerable.Repeat((byte)'a', 1_000_000).ToArray();

        Expect(Sha1Algorithm.HashHex(data)).ToBe("34aa973cd4c4daa4f61eeb2bdbad27316534016f");
    }

    private static void HexDigestIsLowercase()
    {
        var hex = Sha1Algorithm.HashHex(Encoding.ASCII.GetBytes("abc"));

        Expect(hex.Length).ToBe(40);
        Expect(hex).ToBe(hex.ToLowerInvariant());
    }

    private static void HashRejectsNull()
    {
        Expect(() => Sha1Algorithm.Hash(null!)).ToThrow<ArgumentNullException>();
        Expect(() => Sha1Algorithm.HashHex(null!)).ToThrow<ArgumentNullException>();
    }

    private static void StreamingMatchesOneShotAcrossChunking()
    {
        var data = Enumerable.Range(0, 200).Select(value => (byte)value).ToArray();

        foreach (var chunkSize in new[] { 1, 7, 13, 32, 63, 64, 65, 100, 200 })
        {
            var hasher = new Sha1Hasher();
            for (var offset = 0; offset < data.Length; offset += chunkSize)
            {
                hasher.Update(data.Skip(offset).Take(chunkSize).ToArray());
            }

            Expect(hasher.Digest()).ToEqual(Sha1Algorithm.Hash(data));
        }
    }

    private static void StreamingDigestIsNonDestructiveAndChainable()
    {
        var hasher = new Sha1Hasher();

        var result = hasher.Update("a"u8.ToArray()).Update("b"u8.ToArray()).Update("c"u8.ToArray());

        Expect(result).ToBe(hasher);
        Expect(hasher.Digest()).ToEqual(hasher.Digest());
        Expect(hasher.HexDigest()).ToBe(Sha1Algorithm.HashHex("abc"u8.ToArray()));
    }

    private static void StreamingCanContinueAfterDigest()
    {
        var hasher = new Sha1Hasher();

        hasher.Update("ab"u8.ToArray());
        _ = hasher.Digest();
        hasher.Update("c"u8.ToArray());

        Expect(hasher.Digest()).ToEqual(Sha1Algorithm.Hash("abc"u8.ToArray()));
    }

    private static void CopyIsIndependent()
    {
        var baseHasher = new Sha1Hasher();
        baseHasher.Update("ab"u8.ToArray());

        var copy = baseHasher.Copy();
        copy.Update("c"u8.ToArray());
        baseHasher.Update("x"u8.ToArray());

        Expect(copy.Digest()).ToEqual(Sha1Algorithm.Hash("abc"u8.ToArray()));
        Expect(baseHasher.Digest()).ToEqual(Sha1Algorithm.Hash("abx"u8.ToArray()));
    }

    private static void UpdateRejectsNull()
    {
        Expect(() => new Sha1Hasher().Update(null!)).ToThrow<ArgumentNullException>();
    }
}
