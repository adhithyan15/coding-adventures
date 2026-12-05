using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using Sha256Algorithm = CodingAdventures.Sha256.Sha256;

namespace CodingAdventures.Sha256.Tests;

public static class Sha256Tests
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
        Register(suite, "hash-matches-fips-vectors/empty", () => HashMatchesFipsVectors("", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"));
        Register(suite, "hash-matches-fips-vectors/abc", () => HashMatchesFipsVectors("abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
        Register(suite, "hash-matches-fips-vectors/448bit", () => HashMatchesFipsVectors("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"));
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

        Expect(Sha256Algorithm.Hash(data).Length).ToBe(Sha256Algorithm.DigestLength);
        Expect(Sha256Algorithm.HashHex(data)).ToBe(expected);
    }

    private static void HashHandlesLargeInput()
    {
        var data = Enumerable.Repeat((byte)'a', 1_000_000).ToArray();

        Expect(Sha256Algorithm.HashHex(data)).ToBe("cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    private static void HexDigestIsLowercase()
    {
        var hex = Sha256Algorithm.HashHex(Encoding.ASCII.GetBytes("abc"));

        Expect(hex.Length).ToBe(64);
        Expect(hex).ToBe(hex.ToLowerInvariant());
    }

    private static void HashRejectsNull()
    {
        Expect(() => Sha256Algorithm.Hash(null!)).ToThrow<ArgumentNullException>();
        Expect(() => Sha256Algorithm.HashHex(null!)).ToThrow<ArgumentNullException>();
    }

    private static void StreamingMatchesOneShotAcrossChunking()
    {
        var data = Enumerable.Range(0, 200).Select(value => (byte)value).ToArray();

        foreach (var chunkSize in new[] { 1, 7, 13, 32, 63, 64, 65, 100, 200 })
        {
            var hasher = new Sha256Hasher();
            for (var offset = 0; offset < data.Length; offset += chunkSize)
            {
                hasher.Update(data.Skip(offset).Take(chunkSize).ToArray());
            }

            Expect(hasher.Digest()).ToEqual(Sha256Algorithm.Hash(data));
        }
    }

    private static void StreamingDigestIsNonDestructiveAndChainable()
    {
        var hasher = new Sha256Hasher();

        var result = hasher.Update("a"u8.ToArray()).Update("b"u8.ToArray()).Update("c"u8.ToArray());

        Expect(result).ToBe(hasher);
        Expect(hasher.Digest()).ToEqual(hasher.Digest());
        Expect(hasher.HexDigest()).ToBe(Sha256Algorithm.HashHex("abc"u8.ToArray()));
    }

    private static void StreamingCanContinueAfterDigest()
    {
        var hasher = new Sha256Hasher();

        hasher.Update("ab"u8.ToArray());
        _ = hasher.Digest();
        hasher.Update("c"u8.ToArray());

        Expect(hasher.Digest()).ToEqual(Sha256Algorithm.Hash("abc"u8.ToArray()));
    }

    private static void CopyIsIndependent()
    {
        var baseHasher = new Sha256Hasher();
        baseHasher.Update("ab"u8.ToArray());

        var copy = baseHasher.Copy();
        copy.Update("c"u8.ToArray());
        baseHasher.Update("x"u8.ToArray());

        Expect(copy.Digest()).ToEqual(Sha256Algorithm.Hash("abc"u8.ToArray()));
        Expect(baseHasher.Digest()).ToEqual(Sha256Algorithm.Hash("abx"u8.ToArray()));
    }

    private static void UpdateRejectsNull()
    {
        Expect(() => new Sha256Hasher().Update(null!)).ToThrow<ArgumentNullException>();
    }
}
