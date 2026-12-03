package com.codingadventures.hamurabi;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

public final class HamurabiTest {

    private HamurabiTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        ConformanceTest.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    public static void register(Suite suite) {
        test(suite, "HamurabiTest/testNewGameInitialState", HamurabiTest::testNewGameInitialState);
        test(suite, "HamurabiTest/testOrderValidationSuccess", HamurabiTest::testOrderValidationSuccess);
        test(suite, "HamurabiTest/testValidateGameAlreadyEnded", HamurabiTest::testValidateGameAlreadyEnded);
        test(suite, "HamurabiTest/testValidateInvalidOrderBoundsOddInc", HamurabiTest::testValidateInvalidOrderBoundsOddInc);
        test(suite, "HamurabiTest/testValidateInvalidOrderBoundsMinInt", HamurabiTest::testValidateInvalidOrderBoundsMinInt);
        test(suite, "HamurabiTest/testValidateInsufficientBushelsForLand", HamurabiTest::testValidateInsufficientBushelsForLand);
        test(suite, "HamurabiTest/testValidateInsufficientAcresToSell", HamurabiTest::testValidateInsufficientAcresToSell);
        test(suite, "HamurabiTest/testValidateInsufficientBushelsToFeed", HamurabiTest::testValidateInsufficientBushelsToFeed);
        test(suite, "HamurabiTest/testValidateInsufficientAcresToPlant", HamurabiTest::testValidateInsufficientAcresToPlant);
        test(suite, "HamurabiTest/testValidateInsufficientPopulationToPlant", HamurabiTest::testValidateInsufficientPopulationToPlant);
        test(suite, "HamurabiTest/testValidateInsufficientGrainForSeed", HamurabiTest::testValidateInsufficientGrainForSeed);
        test(suite, "HamurabiTest/testFormatReportPlaying", HamurabiTest::testFormatReportPlaying);
        test(suite, "HamurabiTest/testFormatReportImpeached", HamurabiTest::testFormatReportImpeached);
        test(suite, "HamurabiTest/testFormatReportExtinct", HamurabiTest::testFormatReportExtinct);
    }

    static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
                    } catch (RuntimeException | Error e) {
                        throw e;
                    } catch (Throwable t) {
                        throw new AssertionError(t);
                    }
                });
    }

    private static void testNewGameInitialState() {
        HamurabiState state = Hamurabi.newGame(42L);
        expect(state.year()).toBe(1);
        expect(state.population()).toBe(100L);
        expect(state.bushels()).toBe(2800L);
        expect(state.acres()).toBe(1000L);
        expect(state.landPrice() >= 17 && state.landPrice() <= 26).toBeTrue();
        expect(state.harvestPerAcre()).toBe(3L);
        expect(state.ratsEaten()).toBe(200L);
        expect(state.starvedLastYear()).toBe(0L);
        expect(state.starvedTotal()).toBe(0L);
        expect(state.percentStarvedSum()).toBe(0L);
        expect(state.immigrantsLastYear()).toBe(5L);
        expect(state.plagueStruck()).toBeFalse();
        expect(state.status()).toBeInstanceOf(GameStatus.Playing.class);
        expect(state.rngInc()).toBe(109L);
    }

    private static void testOrderValidationSuccess() {
        HamurabiState state = Hamurabi.newGame(42L);
        TurnOrder validOrder = new TurnOrder(0, 2000, 1000);
        Result<Void, HamurabiError> res = Hamurabi.validateOrder(state, validOrder);
        expect(res.isOk()).toBeTrue();
    }

    private static void testValidateGameAlreadyEnded() {
        HamurabiState state = new HamurabiState(
            11, 80, 2000, 1000, 20, 3, 0, 0, 0, 0, 0, false,
            new GameStatus.Won(Rating.CHARLEMAGNE), 12345L, 109L
        );
        TurnOrder order = new TurnOrder(0, 1600, 800);
        Result<Void, HamurabiError> res = Hamurabi.validateOrder(state, order);
        expect(res.isErr()).toBeTrue();
        expect(res.unwrapErr()).toBe(HamurabiError.GAME_ALREADY_ENDED);
    }

    private static void testValidateInvalidOrderBoundsOddInc() {
        HamurabiState state = new HamurabiState(
            1, 100, 2800, 1000, 20, 3, 200, 0, 0, 0, 5, false,
            new GameStatus.Playing(), 12345L, 108L
        );
        TurnOrder order = new TurnOrder(0, 2000, 1000);
        Result<Void, HamurabiError> res = Hamurabi.validateOrder(state, order);
        expect(res.isErr()).toBeTrue();
        expect(res.unwrapErr()).toBe(HamurabiError.INVALID_ORDER_BOUNDS);
    }

    private static void testValidateInvalidOrderBoundsMinInt() {
        HamurabiState state = Hamurabi.newGame(42L);
        TurnOrder order = new TurnOrder(((long) Integer.MIN_VALUE) - 1L, 2000, 1000);
        Result<Void, HamurabiError> res = Hamurabi.validateOrder(state, order);
        expect(res.isErr()).toBeTrue();
        expect(res.unwrapErr()).toBe(HamurabiError.INVALID_ORDER_BOUNDS);
    }

    private static void testValidateInsufficientBushelsForLand() {
        HamurabiState state = Hamurabi.newGame(42L);
        TurnOrder order = new TurnOrder(200, 0, 0);
        Result<Void, HamurabiError> res = Hamurabi.validateOrder(state, order);
        expect(res.isErr()).toBeTrue();
        expect(res.unwrapErr()).toBe(HamurabiError.INSUFFICIENT_BUSHELS_FOR_LAND);
    }

    private static void testValidateInsufficientAcresToSell() {
        HamurabiState state = Hamurabi.newGame(42L);
        TurnOrder order = new TurnOrder(-1001, 0, 0);
        Result<Void, HamurabiError> res = Hamurabi.validateOrder(state, order);
        expect(res.isErr()).toBeTrue();
        expect(res.unwrapErr()).toBe(HamurabiError.INSUFFICIENT_ACRES_TO_SELL);
    }

    private static void testValidateInsufficientBushelsToFeed() {
        HamurabiState state = Hamurabi.newGame(42L);
        TurnOrder order = new TurnOrder(0, 2801, 0);
        Result<Void, HamurabiError> res = Hamurabi.validateOrder(state, order);
        expect(res.isErr()).toBeTrue();
        expect(res.unwrapErr()).toBe(HamurabiError.INSUFFICIENT_BUSHELS_TO_FEED);
    }

    private static void testValidateInsufficientAcresToPlant() {
        HamurabiState state = Hamurabi.newGame(42L);
        TurnOrder order = new TurnOrder(0, 2000, 1001);
        Result<Void, HamurabiError> res = Hamurabi.validateOrder(state, order);
        expect(res.isErr()).toBeTrue();
        expect(res.unwrapErr()).toBe(HamurabiError.INSUFFICIENT_ACRES_TO_PLANT);
    }

    private static void testValidateInsufficientPopulationToPlant() {
        HamurabiState state = Hamurabi.newGame(42L);
        TurnOrder order = new TurnOrder(10, 2000, 1001);
        Result<Void, HamurabiError> res = Hamurabi.validateOrder(state, order);
        expect(res.isErr()).toBeTrue();
        expect(res.unwrapErr()).toBe(HamurabiError.INSUFFICIENT_POPULATION_TO_PLANT);
    }

    private static void testValidateInsufficientGrainForSeed() {
        HamurabiState state = Hamurabi.newGame(42L);
        TurnOrder order = new TurnOrder(0, 2700, 300);
        Result<Void, HamurabiError> res = Hamurabi.validateOrder(state, order);
        expect(res.isErr()).toBeTrue();
        expect(res.unwrapErr()).toBe(HamurabiError.INSUFFICIENT_GRAIN_FOR_SEED);
    }

    private static void testFormatReportPlaying() {
        HamurabiState state = Hamurabi.newGame(42L);
        String report = Hamurabi.formatReport(state);
        expect(report.startsWith("HAMURABI: I BEG TO REPORT TO YOU,\n")).toBeTrue();
        expect(report).toContain("POPULATION IS NOW 100.\n");
        expect(report).toContain("THE CITY NOW OWNS 1000 ACRES.\n");
    }

    private static void testFormatReportImpeached() {
        HamurabiState state = new HamurabiState(
            2, 0, 0, 1000, 22, 3, 2800, 100, 100, 100, 0, false,
            new GameStatus.Impeached(100, 100), 12345L, 109L
        );
        String report = Hamurabi.formatReport(state);
        expect(report).toContain("YOU STARVED 100 PEOPLE IN ONE YEAR!!!\n");
    }

    private static void testFormatReportExtinct() {
        HamurabiState state = new HamurabiState(
            2, 0, 0, 1000, 22, 3, 2800, 100, 100, 100, 0, false,
            new GameStatus.GameOverExtinction(), 12345L, 109L
        );
        String report = Hamurabi.formatReport(state);
        expect(report).toBe("EVERYONE HAS DIED. THE CITY OF LAGASH IS EXTINCT!\n");
    }
}
