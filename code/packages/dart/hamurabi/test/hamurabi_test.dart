// hamurabi_test.dart — Unit and security tests for Hamurabi
import 'dart:io';

import 'package:coding_adventures_hamurabi/coding_adventures_hamurabi.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('hamurabi/initial-state-invariants', (ctx) {
      final state = newGameFromInt(1337);
      expect(state.year).toBe(1);
      expect(state.population).toBe(100);
      expect(state.bushels).toBe(2800);
      expect(state.acres).toBe(1000);
      expect(state.landPrice).toBeGreaterThanOrEqual(17);
      expect(state.landPrice).toBeLessThanOrEqual(26);
      expect(state.harvestPerAcre).toBe(3);
      expect(state.ratsEaten).toBe(200);
      expect(state.starvedLastYear).toBe(0);
      expect(state.starvedTotal).toBe(0);
      expect(state.percentStarvedSum).toBe(0);
      expect(state.immigrantsLastYear).toBe(5);
      expect(state.plagueStruck).toBeFalsy();
      expect(state.status == const GameStatus.playing()).toBeTruthy();
      expect(state.rngInc & BigInt.one).toBe(BigInt.one);
      return const Pass();
    })
    ..add('hamurabi/all-eight-error-arms', (ctx) {
      final state = newGameFromInt(1337);
      const normalOrder =
          TurnOrder(acresDelta: 0, bushelsToFeed: 2000, acresToPlant: 100);

      // 1. GameAlreadyEnded
      final wonState = HamurabiState(
        year: 11,
        population: state.population,
        bushels: state.bushels,
        acres: state.acres,
        landPrice: state.landPrice,
        harvestPerAcre: state.harvestPerAcre,
        ratsEaten: state.ratsEaten,
        starvedLastYear: state.starvedLastYear,
        starvedTotal: state.starvedTotal,
        percentStarvedSum: state.percentStarvedSum,
        immigrantsLastYear: state.immigrantsLastYear,
        plagueStruck: state.plagueStruck,
        status: const GameStatus.won(Rating.charlemagne),
        rngState: state.rngState,
        rngInc: state.rngInc,
      );
      expect(validateOrder(wonState, normalOrder))
          .toBe(HamurabiError.gameAlreadyEnded);
      expect(stepYear(wonState, normalOrder).unwrapErr)
          .toBe(HamurabiError.gameAlreadyEnded);

      // 2. InvalidOrderBounds (corrupted land price or overflow)
      final badPriceState = HamurabiState(
        year: state.year,
        population: state.population,
        bushels: state.bushels,
        acres: state.acres,
        landPrice: 10, // valid is 17..=26
        harvestPerAcre: state.harvestPerAcre,
        ratsEaten: state.ratsEaten,
        starvedLastYear: state.starvedLastYear,
        starvedTotal: state.starvedTotal,
        percentStarvedSum: state.percentStarvedSum,
        immigrantsLastYear: state.immigrantsLastYear,
        plagueStruck: state.plagueStruck,
        status: state.status,
        rngState: state.rngState,
        rngInc: state.rngInc,
      );
      expect(validateOrder(badPriceState, normalOrder))
          .toBe(HamurabiError.invalidOrderBounds);

      // 3. InsufficientBushelsForLand
      const buyTooMuch =
          TurnOrder(acresDelta: 200, bushelsToFeed: 0, acresToPlant: 0);
      expect(validateOrder(state, buyTooMuch))
          .toBe(HamurabiError.insufficientBushelsForLand);

      // 4. InsufficientAcresToSell
      const sellTooMuch =
          TurnOrder(acresDelta: -1001, bushelsToFeed: 0, acresToPlant: 0);
      expect(validateOrder(state, sellTooMuch))
          .toBe(HamurabiError.insufficientAcresToSell);

      // 5. InsufficientBushelsToFeed
      const feedTooMuch =
          TurnOrder(acresDelta: 0, bushelsToFeed: 2801, acresToPlant: 0);
      expect(validateOrder(state, feedTooMuch))
          .toBe(HamurabiError.insufficientBushelsToFeed);

      // 6. InsufficientAcresToPlant
      const plantTooMuchAcres =
          TurnOrder(acresDelta: 0, bushelsToFeed: 1000, acresToPlant: 1001);
      expect(validateOrder(state, plantTooMuchAcres))
          .toBe(HamurabiError.insufficientAcresToPlant);

      // 7. InsufficientPopulationToPlant (1 person tends 10 acres)
      final smallPopState = HamurabiState(
        year: state.year,
        population: 50, // can only tend 500
        bushels: state.bushels,
        acres: state.acres,
        landPrice: state.landPrice,
        harvestPerAcre: state.harvestPerAcre,
        ratsEaten: state.ratsEaten,
        starvedLastYear: state.starvedLastYear,
        starvedTotal: state.starvedTotal,
        percentStarvedSum: state.percentStarvedSum,
        immigrantsLastYear: state.immigrantsLastYear,
        plagueStruck: state.plagueStruck,
        status: state.status,
        rngState: state.rngState,
        rngInc: state.rngInc,
      );
      const plantTooMuchPop =
          TurnOrder(acresDelta: 0, bushelsToFeed: 1000, acresToPlant: 501);
      expect(validateOrder(smallPopState, plantTooMuchPop))
          .toBe(HamurabiError.insufficientPopulationToPlant);

      // 8. InsufficientGrainForSeed (1 bushel seeds 2 acres)
      // 800 acres needs 400 bushels seed. Bushels left after feed: 2800 - 2500 = 300.
      const seedStarvedOrder =
          TurnOrder(acresDelta: 0, bushelsToFeed: 2500, acresToPlant: 800);
      expect(validateOrder(state, seedStarvedOrder))
          .toBe(HamurabiError.insufficientGrainForSeed);
      return const Pass();
    })
    ..add('hamurabi/cwe190-overflow-guards-and-bounds', (ctx) {
      final state = newGameFromInt(42);

      // Huge buy
      const hugeBuy =
          TurnOrder(acresDelta: 2147483647, bushelsToFeed: 0, acresToPlant: 0);
      expect(validateOrder(state, hugeBuy))
          .toBe(HamurabiError.insufficientBushelsForLand);

      // Int32.min negation guard: acresDelta = -2147483648
      const int32MinSell =
          TurnOrder(acresDelta: -2147483648, bushelsToFeed: 0, acresToPlant: 0);
      expect(validateOrder(state, int32MinSell))
          .toBe(HamurabiError.insufficientAcresToSell);

      // Huge plant
      const hugePlant =
          TurnOrder(acresDelta: 0, bushelsToFeed: 0, acresToPlant: 4294967295);
      expect(validateOrder(state, hugePlant))
          .toBe(HamurabiError.insufficientAcresToPlant);

      // Max harvest overflow guard (900M acres * 5 > 4.29B)
      final bigState = HamurabiState(
        year: 1,
        population: 500000000,
        bushels: 2000000000,
        acres: 1000000000,
        landPrice: 20,
        harvestPerAcre: 3,
        ratsEaten: 0,
        starvedLastYear: 0,
        starvedTotal: 0,
        percentStarvedSum: 0,
        immigrantsLastYear: 0,
        plagueStruck: false,
        status: const GameStatus.playing(),
        rngState: state.rngState,
        rngInc: state.rngInc,
      );
      const harvestOverflowOrder =
          TurnOrder(acresDelta: 0, bushelsToFeed: 0, acresToPlant: 900000000);
      expect(validateOrder(bigState, harvestOverflowOrder))
          .toBe(HamurabiError.invalidOrderBounds);
      return const Pass();
    })
    ..add('hamurabi/adversarial-state-invariants-refusal', (ctx) {
      const validOrder =
          TurnOrder(acresDelta: 0, bushelsToFeed: 2000, acresToPlant: 1000);

      // Even rng_inc
      final evenIncState = HamurabiState(
        year: 1,
        population: 100,
        bushels: 2800,
        acres: 1000,
        landPrice: 20,
        harvestPerAcre: 3,
        ratsEaten: 0,
        starvedLastYear: 0,
        starvedTotal: 0,
        percentStarvedSum: 0,
        immigrantsLastYear: 0,
        plagueStruck: false,
        status: const GameStatus.playing(),
        rngState: BigInt.one,
        rngInc: BigInt.from(2), // even!
      );
      expect(validateOrder(evenIncState, validOrder))
          .toBe(HamurabiError.invalidOrderBounds);

      // Year bounds [1, 10]
      final year0 = HamurabiState(
        year: 0,
        population: 100,
        bushels: 2800,
        acres: 1000,
        landPrice: 20,
        harvestPerAcre: 3,
        ratsEaten: 0,
        starvedLastYear: 0,
        starvedTotal: 0,
        percentStarvedSum: 0,
        immigrantsLastYear: 0,
        plagueStruck: false,
        status: const GameStatus.playing(),
        rngState: BigInt.one,
        rngInc: BigInt.from(109),
      );
      expect(validateOrder(year0, validOrder))
          .toBe(HamurabiError.invalidOrderBounds);
      return const Pass();
    })
    ..add('hamurabi/impeachment-and-teletype-report-format', (ctx) {
      final state = newGameFromInt(100);
      const starveOrder =
          TurnOrder(acresDelta: 0, bushelsToFeed: 0, acresToPlant: 0);
      final nextState = stepYear(state, starveOrder).unwrap;

      expect(nextState.status).toBeInstanceOf<Impeached>();
      final imp = nextState.status as Impeached;
      expect(imp.starvedThisTurn).toBe(100);
      expect(imp.percent).toBe(100);

      final report = formatReport(nextState);
      expect(report).toContain('YOU STARVED 100 PEOPLE IN ONE YEAR!!!');
      expect(report).toContain('IMPEACHED AND THROWN OUT OF OFFICE');
      return const Pass();
    })
    ..add('hamurabi/terminal-evaluation-ratings-year-11', (ctx) {
      // Charlemagne: avg starved <= 3% AND acres per person >= 10
      final wonCharlemagne = HamurabiState(
        year: 11,
        population: 100,
        bushels: 3000,
        acres: 1000,
        landPrice: 20,
        harvestPerAcre: 3,
        ratsEaten: 0,
        starvedLastYear: 0,
        starvedTotal: 0,
        percentStarvedSum: 20,
        immigrantsLastYear: 0,
        plagueStruck: false,
        status: const GameStatus.won(Rating.charlemagne),
        rngState: BigInt.one,
        rngInc: BigInt.from(109),
      );
      final report = formatReport(wonCharlemagne);
      expect(report).toContain(
        'CHARLEMAGNE, DISRAELI, AND JEFFERSON COMBINED COULD NOT HAVE DONE BETTER!',
      );
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
