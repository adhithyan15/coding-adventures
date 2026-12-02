using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Intel4004Packager.Tests;

public static class Intel4004PackagerTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        suite.Add("VersionIsExposed", _ =>
        {
            VersionIsExposed();
            return Verdict.Pass;
        });
        suite.Add("EncodesRecordsWithValidChecksumsAndEof", _ =>
        {
            EncodesRecordsWithValidChecksumsAndEof();
            return Verdict.Pass;
        });
        suite.Add("AppliesOriginAndRoundTrips", _ =>
        {
            AppliesOriginAndRoundTrips();
            return Verdict.Pass;
        });
        suite.Add("DecodesSparseSegmentsWithZeroFill", _ =>
        {
            DecodesSparseSegmentsWithZeroFill();
            return Verdict.Pass;
        });
        suite.Add("RejectsInvalidEncodeInputs", _ =>
        {
            RejectsInvalidEncodeInputs();
            return Verdict.Pass;
        });
        suite.Add("RejectsMalformedHex", _ =>
        {
            RejectsMalformedHex();
            return Verdict.Pass;
        });
        suite.Add("EmptyDecodeReturnsEmptyBinary", _ =>
        {
            EmptyDecodeReturnsEmptyBinary();
            return Verdict.Pass;
        });
        return RunMain.Run(suite, args);
    }

    private static void VersionIsExposed()
    {
        Expect(Intel4004Packager.Version).ToBe("0.1.0");
    }

    private static void EncodesRecordsWithValidChecksumsAndEof()
    {
        var hex = Intel4004Packager.EncodeHex(Enumerable.Range(0, 17).Select(i => (byte)i).ToArray());
        var lines = hex.Split('\n', StringSplitOptions.RemoveEmptyEntries);

        Expect(lines).ToHaveLength(3);
        Expect(lines[0][1..3]).ToBe("10");
        Expect(lines[1][1..3]).ToBe("01");
        Expect(lines[^1]).ToBe(":00000001FF");
        foreach (var line in lines)
        {
            VerifyChecksum(line);
        }
    }

    private static void AppliesOriginAndRoundTrips()
    {
        var binary = new byte[] { 0xD5, 0x01, 0xC0 };
        var hex = Intel4004Packager.EncodeHex(binary, 0x0300);
        Expect(hex.Split('\n')[0][3..7]).ToBe("0300");

        var decoded = Intel4004Packager.DecodeHex(hex);

        Expect(decoded.Origin).ToBe(0x0300);
        Expect(decoded.Binary).ToEqual(binary);
    }

    private static void DecodesSparseSegmentsWithZeroFill()
    {
        var first = Intel4004Packager.EncodeHex([0xAA], 0x0010).Split('\n')[0];
        var second = Intel4004Packager.EncodeHex([0xBB], 0x0012).Split('\n')[0];

        var decoded = Intel4004Packager.DecodeHex(first + "\n" + second + "\n:00000001FF\n");

        Expect(decoded.Origin).ToBe(0x0010);
        Expect(decoded.Binary).ToEqual(new byte[] { 0xAA, 0x00, 0xBB });
    }

    private static void RejectsInvalidEncodeInputs()
    {
        Expect(() => Intel4004Packager.EncodeHex([])).ToThrow<ArgumentException>();
        Expect(() => Intel4004Packager.EncodeHex([0x00], -1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => Intel4004Packager.EncodeHex([0x00], 0x10000)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => Intel4004Packager.EncodeHex(new byte[100], 0xFFFF)).ToThrow<ArgumentException>();
    }

    private static void RejectsMalformedHex()
    {
        Expect(() => Intel4004Packager.DecodeHex("020000000000D5012A\n")).ToThrow<FormatException>();
        Expect(() => Intel4004Packager.DecodeHex(":0Z000000D5\n")).ToThrow<FormatException>();
        Expect(() => Intel4004Packager.DecodeHex(":01000000D500\n:00000001FF\n")).ToThrow<FormatException>();
        Expect(() => Intel4004Packager.DecodeHex(":10000002D5AA\n")).ToThrow<FormatException>();
        Expect(() => Intel4004Packager.DecodeHex(":10000000D5\n")).ToThrow<FormatException>();
    }

    private static void EmptyDecodeReturnsEmptyBinary()
    {
        var decoded = Intel4004Packager.DecodeHex("");

        Expect(decoded.Origin).ToBe(0);
        Expect(decoded.Binary).ToHaveLength(0);
    }

    private static void VerifyChecksum(string line)
    {
        var bytes = Convert.FromHexString(line[1..]);
        Expect(bytes.Sum(b => b) % 256).ToBe(0);
    }
}
