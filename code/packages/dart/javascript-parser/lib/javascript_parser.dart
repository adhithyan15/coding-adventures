/// JavaScript parser backed by compiled ECMAScript parser
/// grammars. The Dart lane of `javascript-parser`: one language
/// definition per edition (`code/grammars/ecmascript/es*.grammar`)
/// powers every implementation.
library;

export 'src/asi.dart'
    show
        asiInsertionPoints,
        maxRuleDepth,
        parseWithAsi,
        restrictedInsertionPoints;
export 'src/bridge.dart' show BridgeError, grammarToProgram;
export 'src/early_errors.dart' show EarlyError, checkEarlyErrors;
export 'src/function_errors.dart' show checkFunctionErrors;
export 'src/parser.dart'
    show
        ChainSpineError,
        ProgramWithCv,
        UnknownJavascriptVersion,
        checkChainSpine,
        createJavascriptParser,
        createJavascriptParserTyped,
        defaultEsVersion,
        maxSpine,
        parseJavascript,
        parseJavascriptCstBounded,
        parseJavascriptProgram,
        parseJavascriptTyped,
        parseJavascriptTypedWithCv,
        parseJavascriptWithCv,
        supportedVersions;
