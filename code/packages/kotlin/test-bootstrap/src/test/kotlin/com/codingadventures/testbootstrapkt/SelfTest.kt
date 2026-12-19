package com.codingadventures.testbootstrapkt

import com.codingadventures.testbootstrapkt.l0.ExpectTest
import com.codingadventures.testbootstrapkt.l0.L0ContractsTest
import com.codingadventures.testbootstrapkt.l0.SelfCorpusTest
import com.codingadventures.testbootstrapkt.tfv.TfvTest
import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.RunOptions
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import java.io.ByteArrayOutputStream
import java.io.OutputStream
import java.io.PrintStream
import java.io.StringWriter
import java.nio.file.Files
import java.nio.file.Path
import java.util.concurrent.atomic.AtomicInteger
import kotlin.io.path.deleteRecursively
import kotlin.system.exitProcess

/*
 * SelfTest: this package's own unit tests, running on its own L0 runner.
 *
 * Before B06a wave (c) these tests ran on JUnit 5 / kotlin.test.  Now the
 * runner under test (`Suite` + `L0Runner`) runs the tests of the package that
 * contains it.  That is "self-hosting", and it has one classic failure mode:
 *
 *     a runner that wrongly reports everything as passing would report
 *     that its own tests pass, and nobody would notice.
 *
 * A thermometer cannot be checked by dipping it in itself.  So this file adds
 * a guard that does NOT trust the runner's verdict.  Before exiting 0,
 * `main` independently verifies two things:
 *
 *   1. COUNT.  Every registered case really executed.  Each registration is
 *      wrapped so a plain counter ([registered]) goes up when the case is
 *      added and another ([executed]) goes up when its body starts running.
 *      Both must equal each other and the number of `ok`/`not ok` TAP lines
 *      the runner printed.  A runner that skips bodies, drops cases or
 *      under-reports fails this check even if it prints "ok" for everything.
 *
 *   2. CANARY.  A nested suite holding one deliberately failing case (plus a
 *      case that throws and a case that passes) is run, and the runner MUST
 *      report exactly the failures we planted: summary.failed == 2, an
 *      exit code of 1, `not ok` lines in the TAP text, and the passing case
 *      still `ok`.  A runner that cannot say "no" is caught right here.
 *
 * Both checks use only plain Kotlin (integers, string search), never the
 * matchers or Verdict logic that they are checking.  They are one layer of
 * defense in depth: the BUILD also runs SelfCorpusRunner,
 * `warrant_negctl.py --sabotage always-pass` (an external process proving the
 * harness can report failure) and bootstrap_harness_conformance.py.
 *
 * Case ids are `<Class>/<method>`, one per former @Test method (116 in all).
 * Each case gets a fresh instance of its test class, like JUnit's
 * per-method lifecycle, and the former @AfterTest / @TempDir hooks are
 * reproduced explicitly below.
 */

private const val EXPECTED_CASES = 116

private val registered = AtomicInteger(0)
private val executed = AtomicInteger(0)

/** Runs [block] with a fresh temporary directory (the old @TempDir), removing it afterwards. */
@OptIn(kotlin.io.path.ExperimentalPathApi::class)
private fun withTempDir(block: (Path) -> Unit) {
    val dir = Files.createTempDirectory("tb-kotlin-selftest")
    try {
        block(dir)
    } finally {
        dir.deleteRecursively()
    }
}

/** Registers a test body that signals failure by throwing (assertion helpers, or any Throwable). */
private fun Suite.add(id: String, counted: Boolean, body: () -> Unit) {
    if (counted) registered.incrementAndGet()
    add(id) {
        if (counted) executed.incrementAndGet()
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message ?: "assertion failed")
        }
        // Any other Throwable escapes to the runner, which reports it as `panic`.
    }
}

fun buildSelfSuite(): Suite {
    val suite = Suite()
    fun case(id: String, body: () -> Unit) = suite.add(id, true, body)

    // ---- ApiTest (18 cases)
    case("ApiTest/u64GeneratorIsTheEngineWordAsULong") { ApiTest().u64GeneratorIsTheEngineWordAsULong() }
    case("ApiTest/u8GeneratorIsUByteAndShrinksToItsFailureBoundary") { ApiTest().u8GeneratorIsUByteAndShrinksToItsFailureBoundary() }
    case("ApiTest/u64ShrinkRoundTripsThroughTheBijection") { ApiTest().u64ShrinkRoundTripsThroughTheBijection() }
    case("ApiTest/otherSamplersMatchTheirGenerators") { ApiTest().otherSamplersMatchTheirGenerators() }
    case("ApiTest/mapFilterBindAndListBuilders") { ApiTest().mapFilterBindAndListBuilders() }
    case("ApiTest/oneOfAndFrequencyChooseAmongArms") { ApiTest().oneOfAndFrequencyChooseAmongArms() }
    case("ApiTest/tuplesShrinkOneCoordinateAtATime") { ApiTest().tuplesShrinkOneCoordinateAtATime() }
    case("ApiTest/bytesInt64AndI128Generators") { ApiTest().bytesInt64AndI128Generators() }
    case("ApiTest/customGeneratorWithAndWithoutShrinker") { ApiTest().customGeneratorWithAndWithoutShrinker() }
    case("ApiTest/explicitShrinkerOverridesTheGenerator") { ApiTest().explicitShrinkerOverridesTheGenerator() }
    case("ApiTest/passedVerdict") { ApiTest().passedVerdict() }
    case("ApiTest/failedVerdictCarriesSeedAndWitnessesWhenNotRedacted") { ApiTest().failedVerdictCarriesSeedAndWitnessesWhenNotRedacted() }
    case("ApiTest/defaultOptionsRedactTheSeedAndWitness") { ApiTest().defaultOptionsRedactTheSeedAndWitness() }
    case("ApiTest/honestFailures") { ApiTest().honestFailures() }
    case("ApiTest/shrinkFunctions") { ApiTest().shrinkFunctions() }
    case("ApiTest/failureIdVocabularyAndSubSeed") { ApiTest().failureIdVocabularyAndSubSeed() }
    case("ApiTest/ciModeFromAnEnvironmentLookup") { ApiTest().ciModeFromAnEnvironmentLookup() }
    case("ApiTest/seamsStartAtProductionValues") { ApiTest().seamsStartAtProductionValues() }

    // ---- CorpusConformanceTest (13 cases)
    case("CorpusConformanceTest/corpusConformsToAllTwentyFiveCasesThroughKotlin") { CorpusConformanceTest().let { t -> try { t.corpusConformsToAllTwentyFiveCasesThroughKotlin() } finally { t.resetSeams() } } }
    case("CorpusConformanceTest/everyOpIsPresentInTheFixture") { CorpusConformanceTest().let { t -> try { t.everyOpIsPresentInTheFixture() } finally { t.resetSeams() } } }
    case("CorpusConformanceTest/corruptingAnyCaseMakesTheRunFailAndNamesThatCase") { CorpusConformanceTest().let { t -> try { t.corruptingAnyCaseMakesTheRunFailAndNamesThatCase() } finally { t.resetSeams() } } }
    case("CorpusConformanceTest/droppingAnyCaseIsAProblem") { CorpusConformanceTest().let { t -> try { t.droppingAnyCaseIsAProblem() } finally { t.resetSeams() } } }
    case("CorpusConformanceTest/aTruncatedDocumentFailsToParse") { CorpusConformanceTest().let { t -> try { t.aTruncatedDocumentFailsToParse() } finally { t.resetSeams() } } }
    case("CorpusConformanceTest/duplicatedIdsUnknownOpsAndBadFieldSetsAreProblems") { CorpusConformanceTest().let { t -> try { t.duplicatedIdsUnknownOpsAndBadFieldSetsAreProblems() } finally { t.resetSeams() } } }
    case("CorpusConformanceTest/nonObjectCasesAndNonStringIdsAreProblemsNotCrashes") { CorpusConformanceTest().let { t -> try { t.nonObjectCasesAndNonStringIdsAreProblemsNotCrashes() } finally { t.resetSeams() } } }
    case("CorpusConformanceTest/malformedCaseValuesAreProblemsNotCrashes") { CorpusConformanceTest().let { t -> try { t.malformedCaseValuesAreProblemsNotCrashes() } finally { t.resetSeams() } } }
    case("CorpusConformanceTest/coverageGatesNeedEveryOpAndEveryFailureId") { CorpusConformanceTest().let { t -> try { t.coverageGatesNeedEveryOpAndEveryFailureId() } finally { t.resetSeams() } } }
    case("CorpusConformanceTest/aWrapperThatShiftsTheSeedIsCaught") { CorpusConformanceTest().let { t -> try { t.aWrapperThatShiftsTheSeedIsCaught() } finally { t.resetSeams() } } }
    case("CorpusConformanceTest/aWrapperThatDropsAShrinkStepIsCaught") { CorpusConformanceTest().let { t -> try { t.aWrapperThatDropsAShrinkStepIsCaught() } finally { t.resetSeams() } } }
    case("CorpusConformanceTest/aWrapperThatSwapsBoundsIsCaught") { CorpusConformanceTest().let { t -> try { t.aWrapperThatSwapsBoundsIsCaught() } finally { t.resetSeams() } } }
    case("CorpusConformanceTest/seamsResetToProduction") { CorpusConformanceTest().let { t -> try { t.seamsResetToProduction() } finally { t.resetSeams() } } }

    // ---- FuzzApiTest (19 cases)
    case("FuzzApiTest/theDslRunsACampaignAndFindsADeduplicatedMinimisedCrash") { FuzzApiTest().theDslRunsACampaignAndFindsADeduplicatedMinimisedCrash() }
    case("FuzzApiTest/theExplicitFormIsDeterministicAndSeedSensitive") { FuzzApiTest().theExplicitFormIsDeterministicAndSeedSensitive() }
    case("FuzzApiTest/aCleanCampaignIsHonestlyCleanAndBlackBoxWithoutEdges") { FuzzApiTest().aCleanCampaignIsHonestlyCleanAndBlackBoxWithoutEdges() }
    case("FuzzApiTest/theDslNeedsATargetAndTheEngineValidatesOptions") { FuzzApiTest().theDslNeedsATargetAndTheEngineValidatesOptions() }
    case("FuzzApiTest/everyDslKnobReachesTheEngine") { FuzzApiTest().everyDslKnobReachesTheEngine() }
    case("FuzzApiTest/todoIsACrashLikeAnyOtherErrorAndDeduplicates") { FuzzApiTest().todoIsACrashLikeAnyOtherErrorAndDeduplicates() }
    case("FuzzApiTest/differentThrowSitesAreDifferentSignaturesAndTheSameSiteIsOne") { FuzzApiTest().differentThrowSitesAreDifferentSignaturesAndTheSameSiteIsOne() }
    case("FuzzApiTest/aStepBudgetBreachIsATimeoutNotACrash") { FuzzApiTest().aStepBudgetBreachIsATimeoutNotACrash() }
    case("FuzzApiTest/aTargetThatSwallowsTheBudgetSentinelIsStillATimeout") { FuzzApiTest().aTargetThatSwallowsTheBudgetSentinelIsStillATimeout() }
    case("FuzzApiTest/aMemoryBudgetBreachIsAnOomAndSharesStickyExhaustionWithTick") { FuzzApiTest().aMemoryBudgetBreachIsAnOomAndSharesStickyExhaustionWithTick() }
    case("FuzzApiTest/anExecutionThatReservesWithinItsBudgetPasses") { FuzzApiTest().anExecutionThatReservesWithinItsBudgetPasses() }
    case("FuzzApiTest/functionReferencesAddASyntheticFramePerCallSiteButLambdasDoNot") { FuzzApiTest().functionReferencesAddASyntheticFramePerCallSiteButLambdasDoNot() }
    case("FuzzApiTest/renderingsNeverShowInputBytesOrTheSeed") { FuzzApiTest().renderingsNeverShowInputBytesOrTheSeed() }
    case("FuzzApiTest/privateAccessorsReturnCopies") { FuzzApiTest().privateAccessorsReturnCopies() }
    case("FuzzApiTest/theTargetGetsItsOwnCopyOfTheInput") { FuzzApiTest().theTargetGetsItsOwnCopyOfTheInput() }
    case("FuzzApiTest/edgeIdsAreStableFnvHashesAndReportedEdgesAreCounted") { FuzzApiTest().edgeIdsAreStableFnvHashesAndReportedEdgesAreCounted() }
    case("FuzzApiTest/longAndBigIntegerOverloadsAgree") { FuzzApiTest().longAndBigIntegerOverloadsAgree() }
    case("FuzzApiTest/mutateSequenceIsSeededAndCapped") { FuzzApiTest().mutateSequenceIsSeededAndCapped() }
    case("FuzzApiTest/supportWrappersDelegateToTheEngine") { FuzzApiTest().supportWrappersDelegateToTheEngine() }

    // ---- FuzzCorpusConformanceTest (25 cases)
    case("FuzzCorpusConformanceTest/corpusConformsToAllTwentyFiveCasesThroughKotlin") { FuzzCorpusConformanceTest().let { t -> try { t.corpusConformsToAllTwentyFiveCasesThroughKotlin() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/everyOpIsPresentInTheFixtureAndHasACorruption") { FuzzCorpusConformanceTest().let { t -> try { t.everyOpIsPresentInTheFixtureAndHasACorruption() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/corruptingAnyCaseMakesTheRunFailAndNamesThatCase") { FuzzCorpusConformanceTest().let { t -> try { t.corruptingAnyCaseMakesTheRunFailAndNamesThatCase() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/droppingAnyCaseIsAProblem") { FuzzCorpusConformanceTest().let { t -> try { t.droppingAnyCaseIsAProblem() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/droppingEveryCaseOfAnOpIsAProblemEvenWithTheCountDisabled") { FuzzCorpusConformanceTest().let { t -> try { t.droppingEveryCaseOfAnOpIsAProblemEvenWithTheCountDisabled() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/aTruncatedDocumentFailsToParse") { FuzzCorpusConformanceTest().let { t -> try { t.aTruncatedDocumentFailsToParse() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/duplicatedCaseIdsAreAProblem") { FuzzCorpusConformanceTest().let { t -> try { t.duplicatedCaseIdsAreAProblem() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/anUnknownOpAMissingAndAnExtraFieldAreProblems") { FuzzCorpusConformanceTest().let { t -> try { t.anUnknownOpAMissingAndAnExtraFieldAreProblems() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/aNonObjectCaseAndANonStringIdAreProblemsNotCrashes") { FuzzCorpusConformanceTest().let { t -> try { t.aNonObjectCaseAndANonStringIdAreProblemsNotCrashes() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/nonCanonicalAndWronglyTypedFieldsAreProblemsNamingTheCase") { FuzzCorpusConformanceTest().let { t -> try { t.nonCanonicalAndWronglyTypedFieldsAreProblemsNamingTheCase() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/anUnsupportedWidthLeavesTheInputUnchangedNotAProblem") { FuzzCorpusConformanceTest().let { t -> try { t.anUnsupportedWidthLeavesTheInputUnchangedNotAProblem() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/coverageGatesNeedAnAcceptedAndARejectedFailureId") { FuzzCorpusConformanceTest().let { t -> try { t.coverageGatesNeedAnAcceptedAndARejectedFailureId() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/theSequenceWorkBudgetIsAggregateAndFixtureSizesAreProblemsNotHangs") { FuzzCorpusConformanceTest().let { t -> try { t.theSequenceWorkBudgetIsAggregateAndFixtureSizesAreProblemsNotHangs() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/problemTextIsClippedAndAnOutputThatIsNotBytesIsAProblem") { FuzzCorpusConformanceTest().let { t -> try { t.problemTextIsClippedAndAnOutputThatIsNotBytesIsAProblem() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/aHandBuiltTooDeepValueIsAProblemNotAStackOverflow") { FuzzCorpusConformanceTest().let { t -> try { t.aHandBuiltTooDeepValueIsAProblemNotAStackOverflow() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/theEnvelopeIsParsedStrictly") { FuzzCorpusConformanceTest().let { t -> try { t.theEnvelopeIsParsedStrictly() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/aWrapperThatShiftsMutatorOffsetsIsCaught") { FuzzCorpusConformanceTest().let { t -> try { t.aWrapperThatShiftsMutatorOffsetsIsCaught() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/aWrapperThatSwapsByteOrderIsCaught") { FuzzCorpusConformanceTest().let { t -> try { t.aWrapperThatSwapsByteOrderIsCaught() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/aWrapperThatShiftsTheSequenceSeedIsCaught") { FuzzCorpusConformanceTest().let { t -> try { t.aWrapperThatShiftsTheSequenceSeedIsCaught() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/aWrapperThatInvertsDedupIsCaught") { FuzzCorpusConformanceTest().let { t -> try { t.aWrapperThatInvertsDedupIsCaught() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/aWrapperThatLeaksTheTargetIsCaught") { FuzzCorpusConformanceTest().let { t -> try { t.aWrapperThatLeaksTheTargetIsCaught() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/aWrapperThatAdmitsEverythingIsCaught") { FuzzCorpusConformanceTest().let { t -> try { t.aWrapperThatAdmitsEverythingIsCaught() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/aWrapperThatAcceptsAnyFailureIdIsCaught") { FuzzCorpusConformanceTest().let { t -> try { t.aWrapperThatAcceptsAnyFailureIdIsCaught() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/seamsResetToProduction") { FuzzCorpusConformanceTest().let { t -> try { t.seamsResetToProduction() } finally { t.resetSeams() } } }
    case("FuzzCorpusConformanceTest/theKotlinFailureVocabularyMatchesTheEngine") { FuzzCorpusConformanceTest().let { t -> try { t.theKotlinFailureVocabularyMatchesTheEngine() } finally { t.resetSeams() } } }

    // ---- FuzzWrapperPinTest (17 cases)
    case("FuzzWrapperPinTest/signaturesArePinnedAgainstTheReference") { FuzzWrapperPinTest().signaturesArePinnedAgainstTheReference() }
    case("FuzzWrapperPinTest/dedupSeparatesKindsFramesAndDepth") { FuzzWrapperPinTest().dedupSeparatesKindsFramesAndDepth() }
    case("FuzzWrapperPinTest/energyScheduleIsPinned") { FuzzWrapperPinTest().energyScheduleIsPinned() }
    case("FuzzWrapperPinTest/admissionCountsUniqueNovelEdgesOverFull64BitIds") { FuzzWrapperPinTest().admissionCountsUniqueNovelEdgesOverFull64BitIds() }
    case("FuzzWrapperPinTest/tapLinesAreExactAndSanitised") { FuzzWrapperPinTest().tapLinesAreExactAndSanitised() }
    case("FuzzWrapperPinTest/strictCorpusTextIsPinned") { FuzzWrapperPinTest().strictCorpusTextIsPinned() }
    case("FuzzWrapperPinTest/failureVocabularyIsPinnedAndClosed") { FuzzWrapperPinTest().failureVocabularyIsPinnedAndClosed() }
    case("FuzzWrapperPinTest/handComputedMutatorValues") { FuzzWrapperPinTest().handComputedMutatorValues() }
    case("FuzzWrapperPinTest/bitAndByteFlipsMatchTheEngineForEveryArgument") { FuzzWrapperPinTest().bitAndByteFlipsMatchTheEngineForEveryArgument() }
    case("FuzzWrapperPinTest/arithmeticAndBoundaryMatchTheEngineForEveryArgument") { FuzzWrapperPinTest().arithmeticAndBoundaryMatchTheEngineForEveryArgument() }
    case("FuzzWrapperPinTest/blockOperationsAndSpliceMatchTheEngineForEveryArgument") { FuzzWrapperPinTest().blockOperationsAndSpliceMatchTheEngineForEveryArgument() }
    case("FuzzWrapperPinTest/mutateSequenceMatchesTheEngineForSeedStepsAndMaxLen") { FuzzWrapperPinTest().mutateSequenceMatchesTheEngineForSeedStepsAndMaxLen() }
    case("FuzzWrapperPinTest/noMutatorChangesItsReceiverOrItsArguments") { FuzzWrapperPinTest().noMutatorChangesItsReceiverOrItsArguments() }
    case("FuzzWrapperPinTest/everyOptionReachesTheEngineExactlyAsADirectEngineRunWould") { FuzzWrapperPinTest().everyOptionReachesTheEngineExactlyAsADirectEngineRunWould() }
    case("FuzzWrapperPinTest/theDslFeedsTheSameOptionsAsTheExplicitForm") { FuzzWrapperPinTest().theDslFeedsTheSameOptionsAsTheExplicitForm() }
    case("FuzzWrapperPinTest/theKotlinHandleReportsTheSameEdgesAndBudgetsAsTheEngineHandle") { FuzzWrapperPinTest().theKotlinHandleReportsTheSameEdgesAndBudgetsAsTheEngineHandle() }
    case("FuzzWrapperPinTest/reportAndCrashViewsMirrorTheEngineFieldForField") { FuzzWrapperPinTest().reportAndCrashViewsMirrorTheEngineFieldForField() }

    // ---- ExpectTest (4 cases)
    case("ExpectTest/identityAndDeepEqualityMatchers") { ExpectTest().identityAndDeepEqualityMatchers() }
    case("ExpectTest/booleanNullAndTruthinessMatchers") { ExpectTest().booleanNullAndTruthinessMatchers() }
    case("ExpectTest/numericOrderingAndCloseToMatchers") { ExpectTest().numericOrderingAndCloseToMatchers() }
    case("ExpectTest/collectionLengthInstanceAndThrowMatchers") { ExpectTest().collectionLengthInstanceAndThrowMatchers() }

    // ---- L0ContractsTest (12 cases)
    case("L0ContractsTest/prngPrimitivesAndUtf8ShuffleOrder") { L0ContractsTest().prngPrimitivesAndUtf8ShuffleOrder() }
    case("L0ContractsTest/closed15IdVocabulary") { L0ContractsTest().closed15IdVocabulary() }
    case("L0ContractsTest/verdictCoreMessagesUseTfvNotation") { L0ContractsTest().verdictCoreMessagesUseTfvNotation() }
    case("L0ContractsTest/cliArgumentParsing") { L0ContractsTest().cliArgumentParsing() }
    case("L0ContractsTest/emptySuitePassesWithKotlinLaneAndPlanZero") { L0ContractsTest().emptySuitePassesWithKotlinLaneAndPlanZero() }
    case("L0ContractsTest/planIsWrittenAndFlushedBeforeFirstTestExecutes") { L0ContractsTest().planIsWrittenAndFlushedBeforeFirstTestExecutes() }
    case("L0ContractsTest/invalidAndDuplicateIdsBailOutBeforeAnyTestRuns") { L0ContractsTest().invalidAndDuplicateIdsBailOutBeforeAnyTestRuns() }
    case("L0ContractsTest/panicContainmentDoesNotLeakExceptionMessageIntoTap") { L0ContractsTest().panicContainmentDoesNotLeakExceptionMessageIntoTap() }
    case("L0ContractsTest/unregisteredFailureIdBailsOutAtSerializationBoundary") { L0ContractsTest().unregisteredFailureIdBailsOutAtSerializationBoundary() }
    case("L0ContractsTest/yamlQuotingNeutralisesControlAndLineBreakingChars") { L0ContractsTest().yamlQuotingNeutralisesControlAndLineBreakingChars() }
    case("L0ContractsTest/subSeedIsolationAndSabotageSuppression") { L0ContractsTest().subSeedIsolationAndSabotageSuppression() }
    case("L0ContractsTest/runnerExitCodesAndStreamFailures") { L0ContractsTest().runnerExitCodesAndStreamFailures() }

    // ---- SelfCorpusTest (4 cases)
    case("SelfCorpusTest/replaysAll85CasesAndPasses") { SelfCorpusTest().replaysAll85CasesAndPasses() }
    case("SelfCorpusTest/sabotageAlwaysPassFailsExactlyExpectedFailCoreCases") { SelfCorpusTest().sabotageAlwaysPassFailsExactlyExpectedFailCoreCases() }
    case("SelfCorpusTest/malformedAndMismatchedCorpusRecordsReportExpectedFailureIds") { SelfCorpusTest().malformedAndMismatchedCorpusRecordsReportExpectedFailureIds() }
    case("SelfCorpusTest/selfCorpusRunnerCliWorksNormalSabotageAndErrors") { withTempDir { dir -> SelfCorpusTest().selfCorpusRunnerCliWorksNormalSabotageAndErrors(dir) } }

    // ---- TfvTest (4 cases)
    case("TfvTest/typedAstAccessorsRoundTripAndBounds") { TfvTest().typedAstAccessorsRoundTripAndBounds() }
    case("TfvTest/parseValidateEncodeAndRejections") { TfvTest().parseValidateEncodeAndRejections() }
    case("TfvTest/canonicalF64BitsAndDeepEquality") { TfvTest().canonicalF64BitsAndDeepEquality() }
    case("TfvTest/fromKotlinConvertsKotlinTypesAndEnforcesDepth") { TfvTest().fromKotlinConvertsKotlinTypesAndEnforcesDepth() }
    return suite
}

/** The planted failures: a runner that cannot report these cannot be trusted. */
internal fun buildCanarySuite(): Suite {
    val suite = Suite()
    suite.add("canary/passes", false) { }
    suite.add("canary/deliberate-failure", false) { throw BootstrapAssertionError("planted failure") }
    suite.add("canary/deliberate-panic", false) { throw IllegalStateException("planted panic") }
    return suite
}

/**
 * Returns a description of what is wrong with the runner's handling of the
 * canary suite, or null when it behaved correctly.  Plain-Kotlin checks only.
 */
internal fun checkCanary(): String? {
    val tap = StringWriter()
    val result = buildCanarySuite().run(RunOptions.defaults(), tap)
    val text = tap.toString()
    if (result.summary.failed != 2) return "canary: expected 2 failures, runner reported ${result.summary.failed}"
    if (result.summary.passed != 1) return "canary: expected 1 pass, runner reported ${result.summary.passed}"
    if (result.summary.bailed) return "canary: runner bailed out"
    if (result.summary.exitCode != 1) return "canary: expected exit code 1 for a failing suite"
    val lines = text.lines()
    if (lines.count { it.startsWith("not ok ") } != 2) return "canary: TAP lacks the two `not ok` lines"
    if (lines.count { it.startsWith("ok ") } != 1) return "canary: TAP lacks the one `ok` line"
    if (!text.contains("canary/deliberate-failure")) return "canary: failing case id missing from TAP"
    // And through the process-level entry point used by consumers.
    val sink = ByteArrayOutputStream()
    val code = L0Runner.runMain(buildCanarySuite(), emptyArray(), sink, PrintStream(ByteArrayOutputStream()))
    if (code != 1) return "canary: L0Runner.runMain returned $code for a failing suite, expected 1"
    return null
}

/** Copies everything written to [primary] into [copy] as well, so TAP can be both shown and counted. */
private class Tee(private val primary: OutputStream, private val copy: ByteArrayOutputStream) : OutputStream() {
    override fun write(b: Int) { primary.write(b); copy.write(b) }
    override fun write(b: ByteArray, off: Int, len: Int) { primary.write(b, off, len); copy.write(b, off, len) }
    override fun flush() = primary.flush()
}

fun main(args: Array<String>) {
    val suite = buildSelfSuite()
    val tapCopy = ByteArrayOutputStream()
    val code = L0Runner.runMain(suite, args, Tee(System.out, tapCopy), System.err)
    System.out.flush()

    // Guard: only a "success" needs corroborating; a non-zero code already fails the build.
    var problem: String? = null
    if (code == 0) {
        val tapLines = tapCopy.toString(Charsets.UTF_8).lines()
        val reported = tapLines.count { it.startsWith("ok ") || it.startsWith("not ok ") }
        problem =
            when {
                registered.get() != EXPECTED_CASES ->
                    "registered ${registered.get()} cases, expected $EXPECTED_CASES"
                executed.get() != registered.get() ->
                    "executed ${executed.get()} of ${registered.get()} registered cases"
                reported != registered.get() ->
                    "runner reported $reported results for ${registered.get()} registered cases"
                else -> checkCanary()
            }
    }
    if (problem != null) {
        System.err.println("SELF-TEST GUARD FAILED: $problem")
        exitProcess(3)
    }
    exitProcess(code)
}
