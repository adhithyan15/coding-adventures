package com.codingadventures.hamurabi

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    HamurabiTest().register(suite)
    ConformanceTest().register(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

internal fun addTest(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

class HamurabiTest {

    fun register(suite: Suite) {
        addTest(suite, "unit/testNewGameInitialState", ::testNewGameInitialState)
        addTest(suite, "unit/testOrderValidationSuccess", ::testOrderValidationSuccess)
        addTest(suite, "unit/testValidateGameAlreadyEnded", ::testValidateGameAlreadyEnded)
        addTest(suite, "unit/testValidateInvalidOrderBoundsOddInc", ::testValidateInvalidOrderBoundsOddInc)
        addTest(suite, "unit/testValidateInvalidOrderBoundsMinInt", ::testValidateInvalidOrderBoundsMinInt)
        addTest(suite, "unit/testValidateInsufficientBushelsForLand", ::testValidateInsufficientBushelsForLand)
        addTest(suite, "unit/testValidateInsufficientAcresToSell", ::testValidateInsufficientAcresToSell)
        addTest(suite, "unit/testValidateInsufficientBushelsToFeed", ::testValidateInsufficientBushelsToFeed)
        addTest(suite, "unit/testValidateInsufficientAcresToPlant", ::testValidateInsufficientAcresToPlant)
        addTest(suite, "unit/testValidateInsufficientPopulationToPlant", ::testValidateInsufficientPopulationToPlant)
        addTest(suite, "unit/testValidateInsufficientGrainForSeed", ::testValidateInsufficientGrainForSeed)
        addTest(suite, "unit/testFormatReportPlaying", ::testFormatReportPlaying)
        addTest(suite, "unit/testFormatReportImpeached", ::testFormatReportImpeached)
        addTest(suite, "unit/testFormatReportExtinct", ::testFormatReportExtinct)
    }

    fun testNewGameInitialState() {
        val state = newGame(42L)
        expect(state.year).toBe(1)
        expect(state.population).toBe(100L)
        expect(state.bushels).toBe(2800L)
        expect(state.acres).toBe(1000L)
        expect(state.landPrice in 17L..26L).toBeTrue()
        expect(state.harvestPerAcre).toBe(3L)
        expect(state.ratsEaten).toBe(200L)
        expect(state.starvedLastYear).toBe(0L)
        expect(state.starvedTotal).toBe(0L)
        expect(state.percentStarvedSum).toBe(0L)
        expect(state.immigrantsLastYear).toBe(5L)
        expect(state.plagueStruck).toBeFalse()
        expect(state.status).toBeInstanceOf<GameStatus.Playing>()
        expect(state.rngInc).toBe(109L)
    }

    fun testOrderValidationSuccess() {
        val state = newGame(42L)
        val validOrder = TurnOrder(0L, 2000L, 1000L)
        val res = validateOrder(state, validOrder)
        expect(res.isOk).toBeTrue()
    }

    fun testValidateGameAlreadyEnded() {
        val state = HamurabiState(
            year = 11, population = 80L, bushels = 2000L, acres = 1000L,
            landPrice = 20L, harvestPerAcre = 3L, ratsEaten = 0L, starvedLastYear = 0L,
            starvedTotal = 0L, percentStarvedSum = 0L, immigrantsLastYear = 0L,
            plagueStruck = false, status = GameStatus.Won(Rating.CHARLEMAGNE),
            rngState = 12345L, rngInc = 109L
        )
        val order = TurnOrder(0L, 1600L, 800L)
        val res = validateOrder(state, order)
        expect(res.isErr).toBeTrue()
        expect(res.unwrapErr()).toBe(HamurabiError.GAME_ALREADY_ENDED)
    }

    fun testValidateInvalidOrderBoundsOddInc() {
        val state = HamurabiState(
            year = 1, population = 100L, bushels = 2800L, acres = 1000L,
            landPrice = 20L, harvestPerAcre = 3L, ratsEaten = 200L, starvedLastYear = 0L,
            starvedTotal = 0L, percentStarvedSum = 0L, immigrantsLastYear = 5L,
            plagueStruck = false, status = GameStatus.Playing,
            rngState = 12345L, rngInc = 108L // even increment
        )
        val order = TurnOrder(0L, 2000L, 1000L)
        val res = validateOrder(state, order)
        expect(res.isErr).toBeTrue()
        expect(res.unwrapErr()).toBe(HamurabiError.INVALID_ORDER_BOUNDS)
    }

    fun testValidateInvalidOrderBoundsMinInt() {
        val state = newGame(42L)
        val order = TurnOrder(Int.MIN_VALUE.toLong() - 1L, 2000L, 1000L)
        val res = validateOrder(state, order)
        expect(res.isErr).toBeTrue()
        expect(res.unwrapErr()).toBe(HamurabiError.INVALID_ORDER_BOUNDS)
    }

    fun testValidateInsufficientBushelsForLand() {
        val state = newGame(42L)
        val order = TurnOrder(200L, 0L, 0L)
        val res = validateOrder(state, order)
        expect(res.isErr).toBeTrue()
        expect(res.unwrapErr()).toBe(HamurabiError.INSUFFICIENT_BUSHELS_FOR_LAND)
    }

    fun testValidateInsufficientAcresToSell() {
        val state = newGame(42L)
        val order = TurnOrder(-1001L, 0L, 0L)
        val res = validateOrder(state, order)
        expect(res.isErr).toBeTrue()
        expect(res.unwrapErr()).toBe(HamurabiError.INSUFFICIENT_ACRES_TO_SELL)
    }

    fun testValidateInsufficientBushelsToFeed() {
        val state = newGame(42L)
        val order = TurnOrder(0L, 2801L, 0L)
        val res = validateOrder(state, order)
        expect(res.isErr).toBeTrue()
        expect(res.unwrapErr()).toBe(HamurabiError.INSUFFICIENT_BUSHELS_TO_FEED)
    }

    fun testValidateInsufficientAcresToPlant() {
        val state = newGame(42L)
        val order = TurnOrder(0L, 2000L, 1001L)
        val res = validateOrder(state, order)
        expect(res.isErr).toBeTrue()
        expect(res.unwrapErr()).toBe(HamurabiError.INSUFFICIENT_ACRES_TO_PLANT)
    }

    fun testValidateInsufficientPopulationToPlant() {
        val state = newGame(42L)
        val order = TurnOrder(10L, 2000L, 1001L)
        val res = validateOrder(state, order)
        expect(res.isErr).toBeTrue()
        expect(res.unwrapErr()).toBe(HamurabiError.INSUFFICIENT_POPULATION_TO_PLANT)
    }

    fun testValidateInsufficientGrainForSeed() {
        val state = newGame(42L)
        val order = TurnOrder(0L, 2700L, 300L)
        val res = validateOrder(state, order)
        expect(res.isErr).toBeTrue()
        expect(res.unwrapErr()).toBe(HamurabiError.INSUFFICIENT_GRAIN_FOR_SEED)
    }

    fun testFormatReportPlaying() {
        val state = newGame(42L)
        val report = formatReport(state)
        expect(report.startsWith("HAMURABI: I BEG TO REPORT TO YOU,\n")).toBeTrue()
        expect(report.contains("POPULATION IS NOW 100.\n")).toBeTrue()
        expect(report.contains("THE CITY NOW OWNS 1000 ACRES.\n")).toBeTrue()
    }

    fun testFormatReportImpeached() {
        val state = HamurabiState(
            year = 2, population = 0L, bushels = 0L, acres = 1000L,
            landPrice = 22L, harvestPerAcre = 3L, ratsEaten = 2800L,
            starvedLastYear = 100L, starvedTotal = 100L, percentStarvedSum = 100L,
            immigrantsLastYear = 0L, plagueStruck = false,
            status = GameStatus.Impeached(100L, 100L), rngState = 12345L, rngInc = 109L
        )
        val report = formatReport(state)
        expect(report.contains("YOU STARVED 100 PEOPLE IN ONE YEAR!!!\n")).toBeTrue()
    }

    fun testFormatReportExtinct() {
        val state = HamurabiState(
            year = 2, population = 0L, bushels = 0L, acres = 1000L,
            landPrice = 22L, harvestPerAcre = 3L, ratsEaten = 2800L,
            starvedLastYear = 100L, starvedTotal = 100L, percentStarvedSum = 100L,
            immigrantsLastYear = 0L, plagueStruck = false,
            status = GameStatus.GameOverExtinction, rngState = 12345L, rngInc = 109L
        )
        val report = formatReport(state)
        expect(report).toBe("EVERYONE HAS DIED. THE CITY OF LAGASH IS EXTINCT!\n")
    }
}
