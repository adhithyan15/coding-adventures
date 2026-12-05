using System.Text;
using CodingAdventures.Resistor;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Resistor.Tests;

public static class ResistorTests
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
        Register(suite, "version-exists", VersionExists);
        Register(suite, "stores-nominal-properties", StoresNominalProperties);
        Register(suite, "rejects-invalid-construction", RejectsInvalidConstruction);
        Register(suite, "ohms-law-helpers-use-resistance", OhmsLawHelpersUseResistance);
        Register(suite, "power-and-energy-helpers-agree", PowerAndEnergyHelpersAgree);
        Register(suite, "energy-rejects-negative-durations", EnergyRejectsNegativeDurations);
        Register(suite, "tolerance-and-temperature-helpers-work", ToleranceAndTemperatureHelpersWork);
        Register(suite, "power-rating-checks-respect-optional-rating", PowerRatingChecksRespectOptionalRating);
        Register(suite, "network-helpers-compute-equivalent-resistance", NetworkHelpersComputeEquivalentResistance);
        Register(suite, "network-helpers-validate-resistor-lists", NetworkHelpersValidateResistorLists);
        Register(suite, "voltage-divider-uses-bottom-resistance-ratio", VoltageDividerUsesBottomResistanceRatio);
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

    private static void VersionExists()
    {
        Expect(ResistorPackage.Version).ToBe("0.1.0");
    }

    private static void StoresNominalProperties()
    {
        var resistor = new Resistor(1_000.0, tolerance: 0.01, tempcoPpmPerC: 100.0, powerRatingWatts: 0.25);

        Expect(resistor.ResistanceOhms).ToBe(1_000.0);
        Expect(resistor.Tolerance).ToBe(0.01);
        Expect(resistor.TempcoPpmPerC).ToBe(100.0);
        Expect(resistor.PowerRatingWatts).ToBe(0.25);
    }

    private static void RejectsInvalidConstruction()
    {
        Expect(() => new Resistor(0.0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new Resistor(100.0, tolerance: -0.01)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new Resistor(100.0, powerRatingWatts: 0.0)).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void OhmsLawHelpersUseResistance()
    {
        var resistor = new Resistor(1_000.0);

        Expect(resistor.Conductance()).ToBeCloseTo(0.001, 12);
        Expect(resistor.CurrentForVoltage(5.0)).ToBeCloseTo(0.005, 12);
        Expect(resistor.VoltageForCurrent(0.005)).ToBeCloseTo(5.0, 12);
        Expect(resistor.CurrentForVoltage(-2.0)).ToBeCloseTo(-0.002, 12);
    }

    private static void PowerAndEnergyHelpersAgree()
    {
        var resistor = new Resistor(1_000.0);

        Expect(resistor.PowerForVoltage(5.0)).ToBeCloseTo(0.025, 12);
        Expect(resistor.PowerForCurrent(0.005)).ToBeCloseTo(0.025, 12);
        Expect(resistor.EnergyForVoltage(5.0, 2.0)).ToBeCloseTo(0.05, 12);
        Expect(resistor.EnergyForCurrent(0.005, 2.0)).ToBeCloseTo(0.05, 12);
    }

    private static void EnergyRejectsNegativeDurations()
    {
        var resistor = new Resistor(100.0);

        Expect(() => resistor.EnergyForVoltage(10.0, -1.0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => resistor.EnergyForCurrent(0.1, -1.0)).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void ToleranceAndTemperatureHelpersWork()
    {
        var resistor = new Resistor(1_000.0, tolerance: 0.01, tempcoPpmPerC: 100.0);

        Expect(resistor.MinResistance()).ToBeCloseTo(990.0, 12);
        Expect(resistor.MaxResistance()).ToBeCloseTo(1_010.0, 12);
        Expect(resistor.ResistanceAtTemperature(75.0)).ToBeCloseTo(1_005.0, 12);
        Expect(resistor.ResistanceAtTemperature(-25.0)).ToBeCloseTo(995.0, 12);
    }

    private static void PowerRatingChecksRespectOptionalRating()
    {
        var unrated = new Resistor(100.0);
        var rated = new Resistor(100.0, powerRatingWatts: 0.25);

        Expect(unrated.IsWithinPowerRatingForVoltage(1_000.0)).ToBeTrue();
        Expect(unrated.IsWithinPowerRatingForCurrent(100.0)).ToBeTrue();
        Expect(rated.IsWithinPowerRatingForVoltage(5.0)).ToBeTrue();
        Expect(rated.IsWithinPowerRatingForVoltage(10.0)).ToBeFalse();
        Expect(rated.IsWithinPowerRatingForCurrent(0.04)).ToBeTrue();
        Expect(rated.IsWithinPowerRatingForCurrent(0.1)).ToBeFalse();
    }

    private static void NetworkHelpersComputeEquivalentResistance()
    {
        var resistors = new[] { new Resistor(100.0), new Resistor(200.0), new Resistor(300.0) };

        Expect(ResistorNetwork.SeriesEquivalent(resistors)).ToBeCloseTo(600.0, 12);
        Expect(ResistorNetwork.ParallelEquivalent([new Resistor(1_000.0), new Resistor(1_000.0)])).ToBeCloseTo(500.0, 12);
    }

    private static void NetworkHelpersValidateResistorLists()
    {
        Expect(() => ResistorNetwork.SeriesEquivalent(null!)).ToThrow<ArgumentNullException>();
        Expect(() => ResistorNetwork.SeriesEquivalent([])).ToThrow<ArgumentException>();
        Expect(() => ResistorNetwork.SeriesEquivalent([null!])).ToThrow<ArgumentNullException>();
        Expect(() => ResistorNetwork.ParallelEquivalent([])).ToThrow<ArgumentException>();
    }

    private static void VoltageDividerUsesBottomResistanceRatio()
    {
        var top = new Resistor(1_000.0);
        var bottom = new Resistor(1_000.0);

        Expect(ResistorNetwork.VoltageDivider(5.0, top, bottom)).ToBeCloseTo(2.5, 12);
        Expect(() => ResistorNetwork.VoltageDivider(5.0, null!, bottom)).ToThrow<ArgumentNullException>();
        Expect(() => ResistorNetwork.VoltageDivider(5.0, top, null!)).ToThrow<ArgumentNullException>();
    }
}
