/// Brainfuck tokenization over the compiled grammar: the factory, the
/// one-shot entry point, and the grammar spec accessor. Token types
/// keep their grammar names verbatim; the final token is always `EOF`.
library;

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_lexer/lexer.dart';

import '_token_grammar.dart' as grammar_data;

/// The compiled Brainfuck token grammar, straight from the lexer's own
/// runtime data — a single source of truth, no re-parsing.
TokenGrammar brainfuckTokenGrammarSpec() => grammar_data.tokenGrammar;

/// Creates a [GrammarLexer] for [source] with the Brainfuck grammar.
GrammarLexer createBrainfuckLexer(String source) =>
    GrammarLexer(source, grammar_data.tokenGrammar);

/// Tokenizes [source] in one shot. The returned list always ends with
/// an `EOF` token; comment characters are silently discarded by the
/// grammar's skip patterns.
///
/// Throws [LexerError] on unrecognized input. The reference panics
/// there instead (`"Brainfuck tokenization failed: {e}"`); the panic
/// is unreachable in practice because the skip patterns catch every
/// non-command character, so Dart lanes propagate the structured
/// error instead.
List<Token> tokenizeBrainfuck(String source) =>
    createBrainfuckLexer(source).tokenize();
