using System.Globalization;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.LogicGates.Tests;

/// <summary>LGE-CS-HARDEN: null-safe names and culture-invariant messages.</summary>
public static class HardeningTests
{
    public static void Register(Suite suite)
    {
        suite.Add("HardeningTests/NullParameterNameIsRejected", _ => { NullParameterNameIsRejected(); return Verdict.Pass; });
        suite.Add("HardeningTests/ParameterNameIsNeverNull", _ => { ParameterNameIsNeverNull(); return Verdict.Pass; });
        suite.Add("HardeningTests/AllNaryGatesRejectNullArray", _ => { AllNaryGatesRejectNullArray(); return Verdict.Pass; });
        suite.Add("HardeningTests/BitMessageIgnoresCurrentCulture", _ => { BitMessageIgnoresCurrentCulture(); return Verdict.Pass; });
        suite.Add("HardeningTests/NaryMessagesIgnoreCurrentCulture", _ => { NaryMessagesIgnoreCurrentCulture(); return Verdict.Pass; });
    }

    private static void NullParameterNameIsRejected()
    {
        var ex = TestHelpers.ExpectThrows<ArgumentNullException>(() => _ = new InvalidBitException(null!, 2));
        Expect(ex.ParamName).ToBe("parameterName");
    }

    private static void ParameterNameIsNeverNull()
    {
        var ex = new InvalidBitException("a", 7);
        Expect(ex.ParameterName).ToBe("a");
        Expect(ex.ParamName).ToBe("a");
        Expect(ex.Value).ToBe(7);
    }

    private static void AllNaryGatesRejectNullArray()
    {
        Expect(() => LogicGates.AndN(null!)).ToThrow<ArgumentNullException>();
        Expect(() => LogicGates.OrN(null!)).ToThrow<ArgumentNullException>();
        Expect(() => LogicGates.XorN(null!)).ToThrow<ArgumentNullException>();
    }

    private static void UnderCulture(Action body)
    {
        var saved = CultureInfo.CurrentCulture;
        try
        {
            var culture = (CultureInfo)CultureInfo.InvariantCulture.Clone();
            culture.NumberFormat.NegativeSign = "−NEG−";
            culture.NumberFormat.NumberGroupSeparator = "'";
            CultureInfo.CurrentCulture = culture;
            body();
        }
        finally
        {
            CultureInfo.CurrentCulture = saved;
        }
    }

    private static void BitMessageIgnoresCurrentCulture()
    {
        UnderCulture(() =>
        {
            var ex = TestHelpers.ExpectThrows<InvalidBitException>(() => LogicGates.And(1, -5));
            Expect(ex.Message).ToContain("got -5.");
            Expect(ex.Message).ToContain("Actual value was -5.");
            Expect(ex.Message).Not.ToContain("NEG");
            Expect(ex.Value).ToBe(-5);
        });
    }

    private static void NaryMessagesIgnoreCurrentCulture()
    {
        UnderCulture(() =>
        {
            var bad = TestHelpers.ExpectThrows<InvalidBitException>(() => LogicGates.AndN(1, -9));
            Expect(bad.ParamName).ToBe("inputs[1]");
            Expect(bad.Message).Not.ToContain("NEG");

            var tooMany = TestHelpers.ExpectThrows<ArgumentException>(() => LogicGates.OrN(new int[LogicGates.MaxInputs + 1]));
            Expect(tooMany.Message).ToContain("65536");
            Expect(tooMany.Message).ToContain("65537");

            var few = TestHelpers.ExpectThrows<ArgumentException>(() => LogicGates.AndN(1));
            Expect(few.Message).ToContain("at least 2");
        });
    }
}
