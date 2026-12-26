/// CSS parsing over the compiled grammar: the factory and the
/// one-shot entry point. The tree is rooted at `stylesheet`.
library;

import 'package:coding_adventures_css_lexer/css_lexer.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';

import '_grammar.dart';

/// Recursion-depth cap for the CSS [GrammarParser], mirroring the
/// reference's measured `MAX_RULE_DEPTH` of 170 (~31% below the
/// binding floor across the five measured nesting shapes).
///
/// The cap counts rule frames identically in both engines (same
/// grammar cascade, same counting). Three of the five measured
/// boundaries hold here: at-rule 39/40, `calc()` 79/80 and `:not()`
/// 81/82. The other two trip one level earlier than the reference's
/// numbers (#22210): qualified rules at 33 (32/33, reference 33/34)
/// and `@supports` parens at 55 (54/55, reference 55/56).
///
/// The engines answer differently at the cap itself. At those two
/// boundaries the parser makes a speculative probe one rule deeper
/// than the reading that wins: `function_call` at a `;`, and
/// `function_in_prelude` at a `:`, where neither can start.
///
/// - The Rust engine proves that such a probe fails (its FIRST set
///   excludes the current token) and answers "no match" without
///   refusing.
/// - The Dart engine refuses the probe. Its refusal used to fail open
///   (an enclosing rule backtracked past it), which is why the old
///   measurement agreed with the reference. A refusal is now fatal,
///   so the probe fails the whole parse one level earlier.
const int maxRuleDepth = 170;

/// Creates a [GrammarParser] wired to the CSS grammar and the tokens
/// of [source], with the recursion-depth guard enabled so
/// pathologically deep nesting fails cleanly instead of overflowing
/// the stack.
/// Throws [LexerError] when [source] does not lex (the reference
/// factory panics there too).
GrammarParser createCssParser(String source) {
  final tokens = tokenizeCss(source);
  return GrammarParser(
    tokens,
    parserGrammar,
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Parses CSS source text into an [ASTNode] rooted at `stylesheet`.
/// Throws [LexerError] on unrecognized input and [GrammarParseError]
/// on syntax errors (the reference panics on both; Dart lanes
/// propagate the structured errors instead).
///
/// Like the reference, this lane offers no `Result`/nullable twin:
/// use [createCssParser] + `parse()` when the call site needs to
/// handle errors explicitly.
ASTNode parseCss(String source) => createCssParser(source).parse();
