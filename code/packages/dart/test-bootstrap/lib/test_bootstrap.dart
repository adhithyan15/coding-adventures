/// Level 0 bootstrap test harness, TFV v1 parser/encoder, deterministic run
/// protocol, TAP v14 reporter, and Level 1 matchers (Dart lane of TF01e).
library coding_adventures_test_bootstrap;

export 'src/corpus.dart' show buildSelfCorpusSuite, checkCorpusRecord;
export 'src/matchers.dart'
    show BootstrapAssertionError, Expectation, MatcherResult, expect;
export 'src/prng.dart'
    show SplitMix64, boundedStrict, fnv1a64, shuffleOrder, subSeed;
export 'src/runner.dart'
    show
        Ctx,
        Options,
        Outcome,
        Suite,
        Summary,
        TestBody,
        UsageException,
        parseArgs,
        runMain,
        tfLane,
        usageExit,
        yamlQuote;
export 'src/tfv.dart'
    show
        TfvError,
        encodeTfvFile,
        encodeTfvRecord,
        parseTfvFile,
        tfvHeader,
        tfvMaxDepth,
        tfvMaxIntDigits;
export 'src/types.dart'
    show
        Fail,
        Pass,
        TfvBool,
        TfvBytes,
        TfvF64,
        TfvInt,
        TfvList,
        TfvMap,
        TfvNull,
        TfvRecord,
        TfvText,
        TfvValue,
        Verdict,
        allRegisteredFailureIds,
        fidCorpusMalformed,
        fidCorpusMismatch,
        fidFuzzCrash,
        fidFuzzLeak,
        fidFuzzOom,
        fidFuzzPanic,
        fidFuzzTimeout,
        fidNoError,
        fidNotDeepEqual,
        fidPanic,
        fidPropertyCounterexample,
        fidPropertyExhausted,
        fidPropertyPanic,
        fidPropertyTimeout,
        fidWrongError,
        isRegisteredFailureId;
export 'src/verdict.dart'
    show
        canonicalF64,
        canonicalNanBits,
        deepEqual,
        doubleToF64Bits,
        encodeValue,
        errorIs,
        f64BitsToDouble,
        toValue,
        valuesEqual;
