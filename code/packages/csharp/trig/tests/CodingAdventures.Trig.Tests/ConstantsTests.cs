// The bits of every embedded constant are asserted against the fixture
// manifest (PHY00a 6.5 e): the constants are built from bit patterns, and
// the decimal literals the source still writes (PI, the tan and atan
// thresholds) are checked to parse to the pinned bits.

using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Trig.Tests;

public static class ConstantsTests
{
    private static ulong Bits(double v) => BitConverter.DoubleToUInt64Bits(v);

    private static ulong FromManifest(string name)
    {
        using var m = ConformanceTests.Manifest();
        return Convert.ToUInt64(m.RootElement.GetProperty("constants").GetProperty(name).GetString(), 16);
    }

    internal static void Register(Suite suite)
    {
        suite.Add("trig/constants-match-manifest", _ =>
        {
            Expect(Bits(Trig.PI)).ToBe(FromManifest("PI"));
            Expect(Bits(Trig.TwoPi)).ToBe(FromManifest("TWO_PI"));
            Expect(Bits(Trig.HalfPi)).ToBe(FromManifest("HALF_PI"));
            Expect(Bits(Trig.InvPio2)).ToBe(FromManifest("INV_PIO2"));
            for (var i = 0; i < 5; i++)
            {
                Expect(Bits(Trig.Pio2[i])).ToBe(FromManifest("PIO2_" + (i + 1)));
            }

            Expect(Bits(Trig.Magic)).ToBe(FromManifest("MAGIC"));
            Expect(Bits(Trig.Limit)).ToBe(FromManifest("LIMIT"));
            Expect(Bits(Trig.Tiny)).ToBe(FromManifest("TINY"));
            for (var n = 1; n <= 9; n++)
            {
                Expect(Bits(Trig.S[n])).ToBe(FromManifest("S" + n));
            }

            for (var n = 2; n <= 9; n++)
            {
                Expect(Bits(Trig.C[n])).ToBe(FromManifest("C" + n));
            }

            Expect(Bits(Trig.RadPerDeg)).ToBe(FromManifest("RAD_PER_DEG"));
            Expect(Bits(Trig.DegPerRad)).ToBe(FromManifest("DEG_PER_RAD"));
            return Verdict.Pass;
        });

        suite.Add("trig/constants-decimal-literals-pinned-bits", _ =>
        {
            Expect(Bits(1e-15)).ToBe(0x3CD203AF9EE75616UL);
            Expect(Bits(1.0e308)).ToBe(0x7FE1CCF385EBC8A0UL);
            Expect(Bits(1e-17)).ToBe(0x3C670EF54646D497UL);
            Expect(Bits(1e-300)).ToBe(0x01A56E1FC2F8F359UL);
            Expect(Bits(7.450580596923828e-9)).ToBe(0x3E40000000000000UL);
            return Verdict.Pass;
        });

        suite.Add("trig/constants-degree-constants-equal-divisions", _ =>
        {
            Expect(Trig.RadPerDeg).ToBe(Trig.PI / 180.0);
            Expect(Trig.DegPerRad).ToBe(180.0 / Trig.PI);
            return Verdict.Pass;
        });
    }
}
