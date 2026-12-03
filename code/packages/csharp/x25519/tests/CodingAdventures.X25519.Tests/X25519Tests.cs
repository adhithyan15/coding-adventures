using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using X25519Algorithm = CodingAdventures.X25519.Curve25519;

namespace CodingAdventures.X25519.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="X25519Algorithm"/>.
/// Exercises RFC 7748 scalar multiplication vectors, key agreement, masking, and validation
/// without external test framework dependencies.
/// </summary>
public static class X25519Tests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain reports unusable standard output cleanly.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();

        (string Name, string Scalar, string U, string Expected)[] rfcVectors =
        [
            (
                "vector-1",
                "a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4",
                "e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c",
                "c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552"
            ),
            (
                "vector-2",
                "4b66e9d4d1b4673c5ad22691957d6af5c11b6421e0ea01d42ca4169e7918ba0d",
                "e5210f12786811d3f4b7959d0538ae2c31dbe7106fc03c3efc4cd549c715a493",
                "95cbde9476e8907d7aade45cb4b873f88b595a68799fa152e6f8f7647aac7957"
            ),
        ];
        foreach (var (name, scalar, u, expected) in rfcVectors)
        {
            suite.Add($"x25519/compute-matches-rfc7748-{name}", _ =>
            {
                Expect(X25519Algorithm.Compute(Hex(scalar), Hex(u))).ToEqual(Hex(expected));
                return Verdict.Pass;
            });
        }

        suite.Add("x25519/compute-base-matches-alice-and-bob-public-keys", _ =>
        {
            Expect(X25519Algorithm.ComputeBase(Hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a")))
                .ToEqual(Hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a"));
            Expect(X25519Algorithm.ComputeBase(Hex("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb")))
                .ToEqual(Hex("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f"));
            return Verdict.Pass;
        });

        suite.Add("x25519/both-parties-derive-rfc-shared-secret", _ =>
        {
            var alicePrivate = Hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
            var bobPrivate = Hex("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb");
            var alicePublic = X25519Algorithm.ComputeBase(alicePrivate);
            var bobPublic = X25519Algorithm.ComputeBase(bobPrivate);
            var expected = Hex("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742");

            Expect(X25519Algorithm.Compute(alicePrivate, bobPublic)).ToEqual(expected);
            Expect(X25519Algorithm.Compute(bobPrivate, alicePublic)).ToEqual(expected);
            return Verdict.Pass;
        });

        suite.Add("x25519/generate-keypair-aliases-base-multiplication", _ =>
        {
            var privateKey = Enumerable.Range(0, 32).Select(value => (byte)value).ToArray();
            Expect(X25519Algorithm.GenerateKeypair(privateKey)).ToEqual(X25519Algorithm.ComputeBase(privateKey));
            return Verdict.Pass;
        });

        suite.Add("x25519/iterated-rfc-vector-after-1000-rounds", _ =>
        {
            var scalar = new byte[32];
            var u = new byte[32];
            scalar[0] = 9;
            u[0] = 9;

            for (var iteration = 0; iteration < 1_000; iteration++)
            {
                var next = X25519Algorithm.Compute(scalar, u);
                u = scalar;
                scalar = next;
            }

            Expect(scalar).ToEqual(Hex("684cf59ba83309552800ef566f2f4d3c1c3887c49360e3875f2eb94d99532c51"));
            return Verdict.Pass;
        });

        suite.Add("x25519/decode-masks-high-bit-of-u-coordinate", _ =>
        {
            var scalar = Enumerable.Repeat((byte)0x42, 32).ToArray();
            var canonical = X25519Algorithm.BasePoint;
            var highBitSet = canonical.ToArray();
            highBitSet[31] = 0x80;

            Expect(X25519Algorithm.Compute(scalar, highBitSet))
                .ToEqual(X25519Algorithm.Compute(scalar, canonical));
            return Verdict.Pass;
        });

        suite.Add("x25519/rejects-null-and-wrong-length-inputs", _ =>
        {
            Expect(() => X25519Algorithm.Compute(null!, new byte[32])).ToThrow<ArgumentNullException>();
            Expect(() => X25519Algorithm.Compute(new byte[32], null!)).ToThrow<ArgumentNullException>();
            Expect(() => X25519Algorithm.Compute(new byte[31], new byte[32])).ToThrow<ArgumentException>();
            Expect(() => X25519Algorithm.Compute(new byte[32], new byte[33])).ToThrow<ArgumentException>();
            return Verdict.Pass;
        });

        suite.Add("x25519/rejects-low-order-all-zero-output", _ =>
        {
            Expect(() => X25519Algorithm.Compute(Enumerable.Repeat((byte)0x11, 32).ToArray(), new byte[32]))
                .ToThrow<InvalidOperationException>();
            return Verdict.Pass;
        });

        suite.Add("x25519/base-point-returns-independent-copy", _ =>
        {
            var first = X25519Algorithm.BasePoint;
            first[0] = 0;
            var second = X25519Algorithm.BasePoint;

            Expect(second).ToHaveLength(32);
            Expect(second[0]).ToBe((byte)9);
            foreach (var value in second.Skip(1))
            {
                Expect(value).ToBe((byte)0);
            }

            return Verdict.Pass;
        });

        return suite;
    }

    private static byte[] Hex(string value) => Convert.FromHexString(value);
}
