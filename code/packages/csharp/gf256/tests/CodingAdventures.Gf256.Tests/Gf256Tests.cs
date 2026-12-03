using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Gf256.Tests;

public static class Gf256Tests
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
        Check(suite, "gf256/exposes-expected-constants", () =>
        {
            Expect(Gf256.VERSION).ToBe("0.1.0");
            Expect(Gf256.ZERO).ToBe((byte)0);
            Expect(Gf256.ONE).ToBe((byte)1);
            Expect(Gf256.PRIMITIVE_POLYNOMIAL).ToBe(0x11d);
        });

        Check(suite, "gf256/log-and-alog-tables-match-known-values", () =>
        {
            Expect(Gf256.ALOG).ToHaveLength(256);
            Expect(Gf256.LOG).ToHaveLength(256);
            Expect(Gf256.ALOG[0]).ToBe((byte)1);
            Expect(Gf256.ALOG[1]).ToBe((byte)2);
            Expect(Gf256.ALOG[8]).ToBe((byte)29);
            Expect(Gf256.LOG[1]).ToBe((byte)0);
            Expect(Gf256.LOG[2]).ToBe((byte)1);

            for (var value = 1; value <= 255; value++)
            {
                Expect((int)Gf256.ALOG[Gf256.LOG[value]]).ToBe(value);
            }
        });

        Check(suite, "gf256/add-and-subtract-are-xor", () =>
        {
            for (var value = 0; value <= 255; value++)
            {
                Expect(Gf256.Add(0, (byte)value)).ToBe((byte)value);
                Expect(Gf256.Add((byte)value, (byte)value)).ToBe((byte)0);
                Expect(Gf256.Subtract((byte)value, 0x42)).ToBe(Gf256.Add((byte)value, 0x42));
            }

            Expect(Gf256.Add(0x53, 0xca)).ToBe((byte)0x99);
        });

        Check(suite, "gf256/multiply-obeys-identity-zero-and-known-spot-checks", () =>
        {
            for (var value = 0; value <= 255; value++)
            {
                Expect(Gf256.Multiply((byte)value, 0)).ToBe((byte)0);
                Expect(Gf256.Multiply((byte)value, 1)).ToBe((byte)value);
            }

            Expect(Gf256.Multiply(0x53, 0x8c)).ToBe((byte)1);
            Expect(Gf256.Multiply(0x56, 0x34)).ToBe(Gf256.Multiply(0x34, 0x56));
        });

        Check(suite, "gf256/divide-and-inverse-work-for-non-zero-inputs", () =>
        {
            for (var value = 1; value <= 255; value++)
            {
                Expect(Gf256.Divide((byte)value, (byte)value)).ToBe((byte)1);
                Expect(Gf256.Divide((byte)value, 1)).ToBe((byte)value);
                Expect(Gf256.Multiply((byte)value, Gf256.Inverse((byte)value))).ToBe((byte)1);
            }

            Expect(Gf256.Divide(0, 1)).ToBe((byte)0);
            Expect(() => Gf256.Divide(1, 0)).ToThrow<InvalidOperationException>();
            Expect(() => Gf256.Inverse(0)).ToThrow<InvalidOperationException>();
        });

        Check(suite, "gf256/power-handles-zero-and-positive-exponents", () =>
        {
            Expect(Gf256.Power(0, 0)).ToBe((byte)1);
            Expect(Gf256.Power(0, 5)).ToBe((byte)0);
            Expect(Gf256.Power(0x53, 0)).ToBe((byte)1);
            Expect(Gf256.Power(0x53, 1)).ToBe((byte)0x53);
            Expect(Gf256.Power(0x53, 2)).ToBe(Gf256.Multiply(0x53, 0x53));
            Expect(() => Gf256.Power(1, -1)).ToThrow<ArgumentOutOfRangeException>();
        });

        Check(suite, "gf256/zero-and-one-helpers-return-field-identities", () =>
        {
            Expect(Gf256.Zero()).ToBe(Gf256.ZERO);
            Expect(Gf256.One()).ToBe(Gf256.ONE);
        });

        Check(suite, "gf256/alternate-field-supports-aes-polynomial", () =>
        {
            var aes = Gf256.CreateField(0x11b);

            Expect(aes.Polynomial).ToBe(0x11b);
            Expect(aes.Multiply(0x53, 0xca)).ToBe((byte)0x01);
            Expect(aes.Multiply(0x57, 0x83)).ToBe((byte)0xc1);
            Expect(aes.Divide(0x53, 1)).ToBe((byte)0x53);
            Expect(aes.Multiply(0x57, aes.Inverse(0x57))).ToBe((byte)1);
            Expect(() => aes.Divide(1, 0)).ToThrow<InvalidOperationException>();
            Expect(() => aes.Inverse(0)).ToThrow<InvalidOperationException>();
        });
    }
}
