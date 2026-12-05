using System;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using Md5HasherType = CodingAdventures.Md5.Md5Hasher;
using Md5Type = CodingAdventures.Md5.Md5;

namespace CodingAdventures.Md5.Tests;

public static class Md5Tests
{
    public static void Register(Suite suite)
    {
        suite.Add("Md5Tests/VersionAndHexUtilitiesMatchExpectedOutput", _ =>
        {
            Expect(Md5Type.VERSION).ToBe("0.1.0");
            Expect(Md5Type.ToHex(Array.Empty<byte>())).ToBe(string.Empty);
            Expect(Md5Type.ToHex([0x00])).ToBe("00");
            Expect(Md5Type.ToHex([0xff])).ToBe("ff");
            Expect(Md5Type.ToHex([0xd4, 0x1d, 0x8c, 0xd9])).ToBe("d41d8cd9");
            return Verdict.Pass;
        });

        suite.Add("Md5Tests/Rfc1321VectorsAllMatch", _ =>
        {
            Expect(Hex("")).ToBe("d41d8cd98f00b204e9800998ecf8427e");
            Expect(Hex("a")).ToBe("0cc175b9c0f1b6a831c399e269772661");
            Expect(Hex("abc")).ToBe("900150983cd24fb0d6963f7d28e17f72");
            Expect(Hex("message digest")).ToBe("f96b697d7cb7938d525a2f31aaf161d0");
            Expect(Hex("abcdefghijklmnopqrstuvwxyz")).ToBe("c3fcd3d76192e4007dfb496cca67e13b");
            Expect(Hex("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"))
                .ToBe("d174ab98d277d9f5a5611c2c9f419d9f");
            Expect(Hex("12345678901234567890123456789012345678901234567890123456789012345678901234567890"))
                .ToBe("57edf4a22be3c955ac49da2e2107b67a");
            return Verdict.Pass;
        });

        suite.Add("Md5Tests/KnownDigestsAndLittleEndianChecksMatch", _ =>
        {
            Expect(Hex("The quick brown fox jumps over the lazy dog")).ToBe("9e107d9d372bb6826bd81d3542a419d6");
            Expect(Hex("The quick brown fox jumps over the lazy dog.")).ToBe("e4d909c290d0fb1ca068ffaddf22cbd0");
            Expect(Md5Type.HexString([0x00])).ToBe("93b885adfe0da089cdf634904fd59f71");
            Expect(Md5Type.HexString([0xff])).ToBe("00594fd4f42ba43fc1ca0427a0576295");

            var emptyDigest = Md5Type.SumMd5(Array.Empty<byte>());
            Expect(emptyDigest.Length).ToBe(16);
            Expect(emptyDigest[0]).ToBe((byte)0xd4);
            Expect(emptyDigest[1]).ToBe((byte)0x1d);
            return Verdict.Pass;
        });

        suite.Add("Md5Tests/OneShotDigestAlwaysReturnsSixteenBytesAndLowercaseHex", _ =>
        {
            Expect(Md5Type.SumMd5(Encode("")).Length).ToBe(16);
            Expect(Md5Type.SumMd5(Encode("abc")).Length).ToBe(16);
            Expect(Md5Type.SumMd5(new byte[1000]).Length).ToBe(16);

            var hex = Md5Type.HexString(Encode("hello world"));
            Expect(hex.Length).ToBe(32);
            Expect(Regex.IsMatch(hex, "^[0-9a-f]{32}$")).ToBeTrue();
            Expect(Md5Type.ToHex(Md5Type.SumMd5(Encode("hello world")))).ToBe(hex);
            return Verdict.Pass;
        });

        suite.Add("Md5Tests/BlockBoundaryLengthsRemainStable", _ =>
        {
            foreach (var length in new[] { 55, 56, 63, 64, 65, 128 })
            {
                var data = Enumerable.Repeat((byte)'a', length).ToArray();
                var oneShot = Md5Type.HexString(data);

                var hasher = new Md5HasherType();
                hasher.Update(data[..Math.Min(13, data.Length)]);
                hasher.Update(data[Math.Min(13, data.Length)..]);

                Expect(hasher.HexDigest()).ToBe(oneShot);
            }

            return Verdict.Pass;
        });

        suite.Add("Md5Tests/StreamingHasherMatchesOneShotAcrossArbitraryChunks", _ =>
        {
            var data = Enumerable.Range(0, 256).Select(value => (byte)value).ToArray();
            var expected = Md5Type.HexString(data);

            var hasher = new Md5HasherType();
            hasher.Update(data[..7]);
            hasher.Update(data[7..111]);
            hasher.Update(data[111..192]);
            hasher.Update(data[192..]);

            Expect(hasher.HexDigest()).ToBe(expected);
            Expect(Md5Type.ToHex(hasher.Digest())).ToBe(expected);
            return Verdict.Pass;
        });

        suite.Add("Md5Tests/DigestIsNonDestructiveAndHasherCanContinueAfterDigesting", _ =>
        {
            var hasher = new Md5HasherType();
            hasher.Update(Encode("hello"));

            var first = hasher.HexDigest();
            Expect(hasher.HexDigest()).ToBe(first);
            Expect(first).ToBe(Md5Type.HexString(Encode("hello")));

            hasher.Update(Encode(" world"));
            Expect(hasher.HexDigest()).ToBe(Md5Type.HexString(Encode("hello world")));
            return Verdict.Pass;
        });

        suite.Add("Md5Tests/CopyCreatesIndependentStreamingStates", _ =>
        {
            var original = new Md5HasherType();
            original.Update(Encode("ab"));

            var copy = original.Copy();
            copy.Update(Encode("c"));
            original.Update(Encode("x"));

            Expect(copy.HexDigest()).ToBe(Md5Type.HexString(Encode("abc")));
            Expect(original.HexDigest()).ToBe(Md5Type.HexString(Encode("abx")));
            return Verdict.Pass;
        });
    }

    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain checks stdout usability cleanly below.
        }

        var suite = new Suite();
        Register(suite);
        return RunMain.Run(suite, args);
    }

    private static byte[] Encode(string value) => Encoding.UTF8.GetBytes(value);

    private static string Hex(string value) => Md5Type.HexString(Encode(value));
}
