/// Brainfuck parsing over the compiled grammar: the factory and the
/// one-shot entry point. The tree is rooted at `program`.
library;

import 'package:coding_adventures_parser/parser.dart';

import '_parser_grammar.dart' as grammar_data;
import 'lexer.dart';

/// Recursion-depth cap for the Brainfuck [GrammarParser], mirroring the
/// reference's measured `MAX_RULE_DEPTH` of 170: nested loops parse
/// cleanly to at least 80 levels while a 5000-level adversarial input
/// fails cleanly instead of overflowing the stack.
///
/// The cap counts rule frames identically in both engines (same
/// grammar cascade, same counting), so both boundaries hold here too.
const int maxRuleDepth = 170;

/// Creates a [GrammarParser] wired to the Brainfuck grammar and the
/// tokens of [source], with the recursion-depth guard enabled so
/// pathologically deep nesting fails cleanly instead of overflowing
/// the stack.
/// Throws [LexerError] when [source] does not lex (unreachable in
/// practice: the grammar skips every non-command character).
GrammarParser createBrainfuckParser(String source) {
  final tokens = tokenizeBrainfuck(source);
  return GrammarParser(
    tokens,
    grammar_data.parserGrammar,
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Parses Brainfuck source text into an [ASTNode] rooted at `program`.
/// Throws [LexerError] on unrecognized input and [GrammarParseError]
/// on syntax errors. The reference returns `Err("Brainfuck parse
/// failed: {e}")`; Dart lanes propagate the structured errors
/// instead.
ASTNode parseBrainfuck(String source) => createBrainfuckParser(source).parse();
