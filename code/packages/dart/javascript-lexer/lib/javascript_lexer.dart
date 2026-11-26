/// JavaScript lexer backed by compiled ECMAScript token grammars.
/// The Dart lane of `javascript-lexer`: one language definition per
/// edition (`code/grammars/ecmascript/es*.tokens`, plus the generic
/// `code/grammars/javascript/javascript.tokens`) powers every
/// implementation.
library;

export 'src/tokenizer.dart'
    show
        TokenWithCv,
        UnknownJavascriptVersion,
        createJavascriptLexer,
        createJavascriptLexerTyped,
        defaultEsVersion,
        defaultVersion,
        supportedVersions,
        tokenizeJavascript,
        tokenizeJavascriptTyped,
        tokenizeJavascriptWithCv;
