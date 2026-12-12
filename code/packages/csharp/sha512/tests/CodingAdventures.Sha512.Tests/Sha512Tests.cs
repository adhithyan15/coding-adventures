using System.Text;
using System.Text.RegularExpressions;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using Sha512Algorithm = CodingAdventures.Sha512.Sha512;

namespace CodingAdventures.Sha512.Tests;

public static class Sha512Tests
{
    private static readonly Regex IdPattern = new("^[a-z0-9]+(?:-[a-z0-9]+)*$", RegexOptions.CultureInvariant);
    private static readonly Regex EvenHexPattern = new("^(?:[0-9a-f]{2})*$", RegexOptions.CultureInvariant);
    private static readonly Regex DigestPattern = new("^[0-9a-f]{128}$", RegexOptions.CultureInvariant);
    private static readonly Regex WordPattern = new("^[0-9a-f]{16}$", RegexOptions.CultureInvariant);
    private static readonly Regex ChunksPattern = new("^[1-9][0-9]*(?:,[1-9][0-9]*)*$", RegexOptions.CultureInvariant);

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
        Register(suite, "fixture-reader-rejects-oversized-file", FixtureReaderRejectsOversizedFile);
        Register(suite, "fixture-reader-rejects-malformed-rows", FixtureReaderRejectsMalformedRows);
        Register(suite, "portable-corpus-matches-one-shot-and-streaming", PortableCorpusMatchesOneShotAndStreaming);
        Register(suite, "portable-length-corpus-exercises-full-128bit-field", PortableLengthCorpusExercisesFull128BitField);
        Register(suite, "hash-matches-fips-vectors/empty", () => HashMatchesFipsVectors("", "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"));
        Register(suite, "hash-matches-fips-vectors/abc", () => HashMatchesFipsVectors("abc", "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"));
        Register(suite, "hash-matches-fips-vectors/896bit", () => HashMatchesFipsVectors("abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu", "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909"));
        Register(suite, "hash-handles-large-input", HashHandlesLargeInput);
        Register(suite, "hex-digest-is-lowercase", HexDigestIsLowercase);
        Register(suite, "hash-rejects-null", HashRejectsNull);
        Register(suite, "streaming-matches-one-shot-across-chunking", StreamingMatchesOneShotAcrossChunking);
        Register(suite, "streaming-digest-is-non-destructive-and-chainable", StreamingDigestIsNonDestructiveAndChainable);
        Register(suite, "streaming-can-continue-after-digest", StreamingCanContinueAfterDigest);
        Register(suite, "copy-is-independent", CopyIsIndependent);
        Register(suite, "update-rejects-null", UpdateRejectsNull);
        Register(suite, "update-consumes-input-without-aliasing", UpdateConsumesInputWithoutAliasing);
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

    private static string[] ParseFixture(byte[] raw)
    {
        if (raw.Length is < 1 or > 4096) throw new InvalidDataException("fixture byte size outside bounds");
        var text = new UTF8Encoding(false, true).GetString(raw);
        var lines = text.Split('\n').Select(line => line.TrimEnd('\r'))
            .Where(line => line.Length > 0 && line[0] != '#').ToArray();
        if (lines.Length is < 1 or > 64) throw new InvalidDataException("fixture row count outside bounds");
        foreach (var line in lines) ValidateFixtureRow(line);
        return lines;
    }

    private static string FindFixture()
    {
        for (var directory = new DirectoryInfo(AppContext.BaseDirectory); directory is not null; directory = directory.Parent)
        {
            var candidate = Path.Combine(directory.FullName, "code", "specs", "fixtures", "sha512-v1", "cases.txt");
            if (File.Exists(candidate)) return candidate;
        }
        throw new FileNotFoundException("sha512-v1 fixture not found");
    }

    private static string[] FixtureLines(string? path = null)
    {
        using var stream = File.OpenRead(path ?? FindFixture());
        var raw = new byte[4097];
        var length = 0;
        while (length < raw.Length)
        {
            var count = stream.Read(raw, length, raw.Length - length);
            if (count == 0) break;
            length += count;
        }
        var lines = ParseFixture(raw[..length]);
        Expect(lines.Count(line => line.StartsWith("V|", StringComparison.Ordinal))).ToBe(9);
        Expect(lines.Count(line => line.StartsWith("L|", StringComparison.Ordinal))).ToBe(6);
        return lines;
    }

    private static void FixtureReaderRejectsOversizedFile()
    {
        var path = Path.GetTempFileName();
        try
        {
            File.WriteAllBytes(path, new byte[4097]);
            Expect(() => FixtureLines(path)).ToThrow<InvalidDataException>();
        }
        finally
        {
            File.Delete(path);
        }
    }

    private static void ValidateFixtureRow(string line)
    {
        var fields = line.Split('|');
        if (fields.Length != 5 || !IdPattern.IsMatch(fields[1])) throw new InvalidDataException("malformed fixture row");
        if (fields[0] == "V")
        {
            if (fields[2].Length > 8192 || !EvenHexPattern.IsMatch(fields[2]) || !DigestPattern.IsMatch(fields[4]))
                throw new InvalidDataException("malformed vector row");
            var byteCount = fields[2].Length / 2;
            if (byteCount > 4096 || (byteCount == 0) != (fields[3].Length == 0)) throw new InvalidDataException("malformed vector size");
            var chunks = fields[3].Length == 0 ? Array.Empty<int>() : fields[3].Split(',').Select(value =>
                int.TryParse(value, out var size) && size <= 4096 ? size : throw new InvalidDataException("malformed chunk")).ToArray();
            if (chunks.Length > 64 || (fields[3].Length > 0 && !ChunksPattern.IsMatch(fields[3])) || chunks.Sum() != byteCount)
                throw new InvalidDataException("malformed chunks");
        }
        else if (fields[0] == "L")
        {
            if (!WordPattern.IsMatch(fields[2]) || !WordPattern.IsMatch(fields[3]) ||
                (fields[4] != "ERROR" && !Regex.IsMatch(fields[4], "^[0-9a-f]{32}$", RegexOptions.CultureInvariant)))
                throw new InvalidDataException("malformed length row");
        }
        else throw new InvalidDataException("unknown fixture row tag");
    }

    private static void FixtureReaderRejectsMalformedRows()
    {
        foreach (var row in new[] { "X|id|||", "V|UPPER|00|1|" + new string('0', 128),
                     "V|bad|0|1|" + new string('0', 128), "V|bad|00|2|" + new string('0', 128),
                     "L|bad|000000000000000G|0000000000000000|ERROR", "L|bad|0000000000000000|0000000000000000|ABC" })
            Expect(() => ParseFixture(Encoding.ASCII.GetBytes(row))).ToThrow<InvalidDataException>();
    }

    private static void PortableCorpusMatchesOneShotAndStreaming()
    {
        foreach (var line in FixtureLines().Where(line => line.StartsWith("V|", StringComparison.Ordinal)))
        {
            var fields = line.Split('|');
            var data = Convert.FromHexString(fields[2]);
            Expect(Sha512Algorithm.HashHex(data)).ToBe(fields[4]);

            var hasher = new Sha512Hasher();
            var offset = 0;
            var chunks = fields[3].Length == 0 ? Array.Empty<int>() : fields[3].Split(',').Select(int.Parse).ToArray();
            Expect(chunks.Length).ToBeGreaterThanOrEqual(0);
            Expect(chunks.Length).ToBeLessThanOrEqual(64);
            foreach (var size in chunks)
            {
                Expect(size > 0 && offset + size <= data.Length).ToBeTrue();
                hasher.Update(data.AsSpan(offset, size).ToArray());
                offset += size;
            }
            Expect(offset).ToBe(data.Length);
            Expect(hasher.HexDigest()).ToBe(fields[4]);
        }
    }

    private static void PortableLengthCorpusExercisesFull128BitField()
    {
        foreach (var line in FixtureLines().Where(line => line.StartsWith("L|", StringComparison.Ordinal)))
        {
            var fields = line.Split('|');
            var high = Convert.ToUInt64(fields[2], 16);
            var low = Convert.ToUInt64(fields[3], 16);
            if (fields[4] == "ERROR")
            {
                Expect(() => Sha512Algorithm.EncodeBitLength(high, low)).ToThrow<ArgumentOutOfRangeException>();
            }
            else
            {
                Expect(Convert.ToHexString(Sha512Algorithm.EncodeBitLength(high, low)).ToLowerInvariant()).ToBe(fields[4]);
            }
        }
    }

    private static void HashMatchesFipsVectors(string input, string expected)
    {
        var data = Encoding.ASCII.GetBytes(input);

        Expect(Sha512Algorithm.Hash(data).Length).ToBe(Sha512Algorithm.DigestLength);
        Expect(Sha512Algorithm.HashHex(data)).ToBe(expected);
    }

    private static void HashHandlesLargeInput()
    {
        var data = Enumerable.Repeat((byte)'a', 1_000_000).ToArray();

        Expect(Sha512Algorithm.HashHex(data)).ToBe(
            "e718483d0ce769644e2e42c7bc15b4638e1f98b13b2044285632a803afa973ebde0ff244877ea60a4cb0432ce577c31beb009c5c2c49aa2e4eadb217ad8cc09b");
    }

    private static void HexDigestIsLowercase()
    {
        var hex = Sha512Algorithm.HashHex(Encoding.ASCII.GetBytes("abc"));

        Expect(hex.Length).ToBe(128);
        Expect(hex).ToBe(hex.ToLowerInvariant());
    }

    private static void HashRejectsNull()
    {
        Expect(() => Sha512Algorithm.Hash(null!)).ToThrow<ArgumentNullException>();
        Expect(() => Sha512Algorithm.HashHex(null!)).ToThrow<ArgumentNullException>();
    }

    private static void StreamingMatchesOneShotAcrossChunking()
    {
        var data = Enumerable.Range(0, 256).Select(value => (byte)value).ToArray();

        foreach (var chunkSize in new[] { 1, 7, 13, 32, 63, 64, 65, 100, 128, 256 })
        {
            var hasher = new Sha512Hasher();
            for (var offset = 0; offset < data.Length; offset += chunkSize)
            {
                hasher.Update(data.Skip(offset).Take(chunkSize).ToArray());
            }

            Expect(hasher.Digest()).ToEqual(Sha512Algorithm.Hash(data));
        }
    }

    private static void StreamingDigestIsNonDestructiveAndChainable()
    {
        var hasher = new Sha512Hasher();

        var result = hasher.Update("a"u8.ToArray()).Update("b"u8.ToArray()).Update("c"u8.ToArray());

        Expect(result).ToBe(hasher);
        Expect(hasher.Digest()).ToEqual(hasher.Digest());
        Expect(hasher.HexDigest()).ToBe(Sha512Algorithm.HashHex("abc"u8.ToArray()));
    }

    private static void StreamingCanContinueAfterDigest()
    {
        var hasher = new Sha512Hasher();

        hasher.Update("ab"u8.ToArray());
        _ = hasher.Digest();
        hasher.Update("c"u8.ToArray());

        Expect(hasher.Digest()).ToEqual(Sha512Algorithm.Hash("abc"u8.ToArray()));
    }

    private static void CopyIsIndependent()
    {
        var baseHasher = new Sha512Hasher();
        baseHasher.Update("ab"u8.ToArray());

        var copy = baseHasher.Copy();
        copy.Update("c"u8.ToArray());
        baseHasher.Update("x"u8.ToArray());

        Expect(copy.Digest()).ToEqual(Sha512Algorithm.Hash("abc"u8.ToArray()));
        Expect(baseHasher.Digest()).ToEqual(Sha512Algorithm.Hash("abx"u8.ToArray()));
    }

    private static void UpdateRejectsNull()
    {
        Expect(() => new Sha512Hasher().Update(null!)).ToThrow<ArgumentNullException>();
    }

    private static void UpdateConsumesInputWithoutAliasing()
    {
        var input = "abc"u8.ToArray();
        var hasher = new Sha512Hasher().Update(input);
        input[0] = (byte)'z';
        Expect(hasher.Digest()).ToEqual(Sha512Algorithm.Hash("abc"u8.ToArray()));
    }
}
