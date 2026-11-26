/// Twig parser: source in, typed [Program] out, driven by the
/// compiled `twig.grammar` grammar.
///
/// The surface mirrors the reference crate's root re-exports:
/// everything from `ast.dart`, the parser entry points, the error
/// type, the budgets, `emitTypeDeclarations`, and the extractor's
/// `extractProgram` plus its limits. Helpers that the reference
/// keeps crate-internal (the extractor's per-node functions, the
/// kind converters, the lexer+budget pre-passes) stay public-in-src
/// for white-box tests but are not re-exported here.
library;

export 'src/ast.dart';
export 'src/budgets.dart'
    show
        GeneratedNameBudget,
        checkGeneratedNames,
        checkNameToken,
        checkTokens,
        generatedNameBytes,
        maxGeneratedNameBytes,
        maxNameBytes,
        maxTokens;
export 'src/errors.dart';
export 'src/extractor.dart'
    show
        checkMembershipIntCount,
        extractProgram,
        maxAstDepth,
        maxMembershipIntValues;
export 'src/parser.dart'
    show
        createTwigParser,
        createTwigParserFromTokens,
        maxParenDepth,
        parseToAst,
        parseTwig,
        tryParseTwig,
        twigGrammar;
export 'src/type_decls.dart' show emitTypeDeclarations;
