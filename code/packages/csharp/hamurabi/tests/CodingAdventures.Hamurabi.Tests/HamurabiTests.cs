using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Hamurabi.Tests;

public static class HamurabiTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        ConformanceTests.Register(suite);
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
        Check(suite, "hamurabi/initial-state-invariant", () =>
        {
            var state = Hamurabi.NewGame(1337);
            Expect(state.Year).ToBe((byte)1);
            Expect(state.Population).ToBe(100u);
            Expect(state.Bushels).ToBe(2800u);
            Expect(state.Acres).ToBe(1000u);
            Expect(state.LandPrice).ToBeGreaterThanOrEqual(17u);
            Expect(state.LandPrice).ToBeLessThanOrEqual(26u);
            Expect(state.HarvestPerAcre).ToBe(3u);
            Expect(state.RatsEaten).ToBe(200u);
            Expect(state.StarvedLastYear).ToBe(0u);
            Expect(state.StarvedTotal).ToBe(0u);
            Expect(state.PercentStarvedSum).ToBe(0u);
            Expect(state.ImmigrantsLastYear).ToBe(5u);
            Expect(state.PlagueStruck).ToBeFalse();
            Expect(state.Status).ToBeInstanceOf<GameStatus.Playing>();
            Expect((uint)(state.RngInc & 1UL)).ToBe(1u);
        });

        Check(suite, "hamurabi/all-eight-error-arms", () =>
        {
            var state = Hamurabi.NewGame(1337);
            var normalOrder = new TurnOrder(0, 2000, 100);

            // Arm 1: GameAlreadyEnded
            var wonState = state with { Status = new GameStatus.Won(Rating.Charlemagne) };
            Expect(Hamurabi.ValidateOrder(wonState, normalOrder).Error).ToBe(HamurabiError.GameAlreadyEnded);
            Expect(Hamurabi.StepYear(wonState, normalOrder).Error).ToBe(HamurabiError.GameAlreadyEnded);

            var extinctState = state with { Status = new GameStatus.GameOverExtinction() };
            Expect(Hamurabi.ValidateOrder(extinctState, normalOrder).Error).ToBe(HamurabiError.GameAlreadyEnded);

            var impeachedState = state with { Status = new GameStatus.Impeached(50, 50) };
            Expect(Hamurabi.ValidateOrder(impeachedState, normalOrder).Error).ToBe(HamurabiError.GameAlreadyEnded);

            // Arm 2: InvalidOrderBounds (corrupted land price or arithmetic overflow on trade)
            var badPriceState = state with { LandPrice = 10 };
            Expect(Hamurabi.ValidateOrder(badPriceState, normalOrder).Error).ToBe(HamurabiError.InvalidOrderBounds);

            var badYear0State = state with { Year = 0 };
            Expect(Hamurabi.ValidateOrder(badYear0State, normalOrder).Error).ToBe(HamurabiError.InvalidOrderBounds);

            var badYear11State = state with { Year = 11 };
            Expect(Hamurabi.ValidateOrder(badYear11State, normalOrder).Error).ToBe(HamurabiError.InvalidOrderBounds);

            var badHarvest0State = state with { HarvestPerAcre = 0 };
            Expect(Hamurabi.ValidateOrder(badHarvest0State, normalOrder).Error).ToBe(HamurabiError.InvalidOrderBounds);

            var badHarvest6State = state with { HarvestPerAcre = 6 };
            Expect(Hamurabi.ValidateOrder(badHarvest6State, normalOrder).Error).ToBe(HamurabiError.InvalidOrderBounds);

            var badEvenIncState = state with { RngInc = 0 };
            Expect(Hamurabi.ValidateOrder(badEvenIncState, normalOrder).Error).ToBe(HamurabiError.InvalidOrderBounds);

            var badEvenInc2State = state with { RngInc = 108 };
            Expect(Hamurabi.ValidateOrder(badEvenInc2State, normalOrder).Error).ToBe(HamurabiError.InvalidOrderBounds);

            // Revenue overflow on land sale
            var richLandState = state with { Acres = 2_000_000_000, Bushels = 4_000_000_000 };
            var overflowSell = new TurnOrder(-1_000_000_000, 0, 0);
            Expect(Hamurabi.ValidateOrder(richLandState, overflowSell).Error).ToBe(HamurabiError.InvalidOrderBounds);

            // Acres overflow on land purchase
            var richAcresState = state with { Acres = uint.MaxValue - 10, Bushels = uint.MaxValue };
            var overflowBuy = new TurnOrder(20, 0, 0);
            Expect(Hamurabi.ValidateOrder(richAcresState, overflowBuy).Error).ToBe(HamurabiError.InvalidOrderBounds);

            // Arm 3: InsufficientBushelsForLand
            var buyTooMuch = new TurnOrder(200, 0, 0);
            Expect(Hamurabi.ValidateOrder(state, buyTooMuch).Error).ToBe(HamurabiError.InsufficientBushelsForLand);

            // Arm 4: InsufficientAcresToSell
            var sellTooMuch = new TurnOrder(-1001, 0, 0);
            Expect(Hamurabi.ValidateOrder(state, sellTooMuch).Error).ToBe(HamurabiError.InsufficientAcresToSell);

            // Arm 5: InsufficientBushelsToFeed
            var feedTooMuch = new TurnOrder(0, 2801, 0);
            Expect(Hamurabi.ValidateOrder(state, feedTooMuch).Error).ToBe(HamurabiError.InsufficientBushelsToFeed);

            // Arm 6: InsufficientAcresToPlant
            var plantTooMuchAcres = new TurnOrder(0, 2000, 1001);
            Expect(Hamurabi.ValidateOrder(state, plantTooMuchAcres).Error).ToBe(HamurabiError.InsufficientAcresToPlant);

            // Arm 7: InsufficientPopulationToPlant
            // Population is 100, so max plantable is 1000. If we buy 50 acres, owned acres is 1050, but plant 1001:
            var richState = state with { Bushels = 50000 };
            var overLabor = new TurnOrder(50, 2000, 1001);
            Expect(Hamurabi.ValidateOrder(richState, overLabor).Error).ToBe(HamurabiError.InsufficientPopulationToPlant);

            // Arm 8: InsufficientGrainForSeed
            // Bushels after feed is 100, but planting 300 acres needs 150 bushels
            var seedShort = new TurnOrder(0, 2700, 300);
            Expect(Hamurabi.ValidateOrder(state, seedShort).Error).ToBe(HamurabiError.InsufficientGrainForSeed);
        });

        Check(suite, "hamurabi/int32-min-value-acres-delta-does-not-crash", () =>
        {
            var state = Hamurabi.NewGame(1337);
            var order = new TurnOrder(int.MinValue, 0, 0);

            // Negating int.MinValue without 64-bit widening would throw OverflowException.
            // It should cleanly return InsufficientAcresToSell because 2,147,483,648 > 1000 acres.
            var res = Hamurabi.ValidateOrder(state, order);
            Expect(res.IsOk).ToBeFalse();
            Expect(res.Error).ToBe(HamurabiError.InsufficientAcresToSell);
        });

        Check(suite, "hamurabi/harvest-overflow-refusal", () =>
        {
            var state = Hamurabi.NewGame(1) with
            {
                Population = 500_000_000,
                Acres = 1_000_000_000,
                Bushels = 2_000_000_000
            };
            // 900M acres * 5 bushels/acre = 4.5B > uint.MaxValue
            var order = new TurnOrder(0, 0, 900_000_000);
            Expect(Hamurabi.ValidateOrder(state, order).Error).ToBe(HamurabiError.InvalidOrderBounds);
            Expect(Hamurabi.StepYear(state, order).Error).ToBe(HamurabiError.InvalidOrderBounds);
        });

        Check(suite, "hamurabi/starved-total-saturating-addition", () =>
        {
            var state = Hamurabi.NewGame(1) with
            {
                StarvedTotal = uint.MaxValue,
                PercentStarvedSum = uint.MaxValue - 10
            };
            var order = new TurnOrder(0, 1000, 0); // Feeds 50 people, starves 50
            var res = Hamurabi.StepYear(state, order);
            Expect(res.IsOk).ToBeTrue();
            Expect(res.Value.StarvedTotal).ToBe(uint.MaxValue);
            Expect(res.Value.PercentStarvedSum).ToBe(uint.MaxValue);
        });

        Check(suite, "hamurabi/rate-reign-all-branches", () =>
        {
            Expect(Hamurabi.RateReign(3, 10)).ToBe(Rating.Charlemagne);
            Expect(Hamurabi.RateReign(0, 15)).ToBe(Rating.Charlemagne);
            Expect(Hamurabi.RateReign(3, 9)).ToBe(Rating.Acre);
            Expect(Hamurabi.RateReign(10, 9)).ToBe(Rating.Acre);
            Expect(Hamurabi.RateReign(11, 8)).ToBe(Rating.Nero);
            Expect(Hamurabi.RateReign(33, 7)).ToBe(Rating.Nero);
            Expect(Hamurabi.RateReign(34, 10)).ToBe(Rating.Disaster);
            Expect(Hamurabi.RateReign(10, 6)).ToBe(Rating.Disaster);
        });

        Check(suite, "hamurabi/format-report-all-variants", () =>
        {
            var state = Hamurabi.NewGame(1);

            // Playing without plague
            var rep1 = Hamurabi.FormatReport(state);
            Expect(rep1).ToContain("HAMURABI: I BEG TO REPORT TO YOU");
            Expect(rep1).Not.ToContain("PLAGUE STRUCK");

            // Playing with plague
            var plagueState = state with { PlagueStruck = true };
            var rep2 = Hamurabi.FormatReport(plagueState);
            Expect(rep2).ToContain("A HORRIBLE PLAGUE STRUCK! HALF THE PEOPLE DIED.");

            // Impeached
            var impState = state with { Status = new GameStatus.Impeached(50, 50) };
            var rep3 = Hamurabi.FormatReport(impState);
            Expect(rep3).ToContain("YOU STARVED 50 PEOPLE IN ONE YEAR!!!");
            Expect(rep3).ToContain("IMPEACHED");

            // Extinction
            var extState = state with { Status = new GameStatus.GameOverExtinction() };
            var rep4 = Hamurabi.FormatReport(extState);
            Expect(rep4).ToBe("EVERYONE HAS DIED. THE CITY OF LAGASH IS EXTINCT!\n");

            // Won Charlemagne
            var wonCharState = state with
            {
                Year = 11,
                Population = 100,
                Acres = 1000,
                PercentStarvedSum = 20,
                StarvedTotal = 5,
                Status = new GameStatus.Won(Rating.Charlemagne)
            };
            var rep5 = Hamurabi.FormatReport(wonCharState);
            Expect(rep5).ToContain("CHARLEMAGNE, DISRAELI, AND JEFFERSON");

            // Won Acre
            var wonAcreState = wonCharState with { Status = new GameStatus.Won(Rating.Acre) };
            var rep6 = Hamurabi.FormatReport(wonAcreState);
            Expect(rep6).ToContain("REASONABLE ACREAGE");

            // Won Nero
            var wonNeroState = wonCharState with { Status = new GameStatus.Won(Rating.Nero) };
            var rep7 = Hamurabi.FormatReport(wonNeroState);
            Expect(rep7).ToContain("NERO WOULD HAVE BEEN PROUD");

            // Won Disaster
            var wonDisasterState = wonCharState with { Status = new GameStatus.Won(Rating.Disaster) };
            var rep8 = Hamurabi.FormatReport(wonDisasterState);
            Expect(rep8).ToContain("OFFICIAL NATIONAL DISASTER");
        });

        Check(suite, "hamurabi/extinction-condition-in-step-year", () =>
        {
            // When everyone starves: order gives 0 bushels to feed, population was 100, so starved = 100.
            // Wait, starved 100% > 45% so that's impeached.
            // What about when population is starved to 0 without impeachment?
            // Wait, starved * 100 > population * 45 triggers impeachment whenever > 45%.
            // What if survivors == 0 and not impeached? (e.g. population was 0, or starved * 100 <= population * 45 with survivors == 0)
            // If population is 0, survivors is 0 and 0 * 100 > 0 * 45 is false, leading to GameOverExtinction!
            var state = Hamurabi.NewGame(1) with { Population = 0, Bushels = 1000 };
            var order = new TurnOrder(0, 0, 0);
            var res = Hamurabi.StepYear(state, order);
            Expect(res.IsOk).ToBeTrue();
            Expect(res.Value.Status).ToBeInstanceOf<GameStatus.GameOverExtinction>();
        });

        Check(suite, "hamurabi/aliases", () =>
        {
            var s = Hamurabi.new_game(42);
            var o = new TurnOrder(0, 2000, 1000);
            var v = Hamurabi.validate_order(s, o);
            Expect(v.IsOk).ToBeTrue();
            var step = Hamurabi.step_year(s, o);
            Expect(step.IsOk).ToBeTrue();
            Expect(Hamurabi.rate_reign(0, 12)).ToBe(Rating.Charlemagne);
            var rep = Hamurabi.format_report(step.Value);
            Expect(Hamurabi.report_year(step.Value)).ToBe(rep);
            Expect(Hamurabi.ReportYear(step.Value)).ToBe(rep);

            // HamurabiGame aliases
            var s2 = HamurabiGame.NewGame(42);
            Expect(s2).ToBe(s);
            Expect(HamurabiGame.ValidateOrder(s2, o).IsOk).ToBeTrue();
            Expect(HamurabiGame.StepYear(s2, o).IsOk).ToBeTrue();
            Expect(HamurabiGame.RateReign(5, 9)).ToBe(Rating.Acre);
            Expect(HamurabiGame.FormatReport(step.Value)).ToBe(rep);
        });
    }
}
