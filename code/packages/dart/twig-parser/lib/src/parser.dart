/// The public entry points: source text → token stream → generic
/// tree → typed Twig AST.
///
/// The reference keeps three passes before the grammar parser (token
/// budget, name budget, paren scan); [tokenizeTwigChecked] documents
/// the one deliberate merge. These paths:
///
/// * `(a b c)` — ordinary call.
/// * `(quote x)` / `'x` — both reach [SymLit].
/// * `(define f (lambda (x) x))` — plain value binding.
/// * `(define (f x) x)` — function sugar, lowered to the lambda shape.
/// * `(record Point (x : int) (y : int))` — invents a predicate and
///   accessors downstream, hence the generated-name budget.
/// * `(union Shape (Circle (r : int)))` — same, per variant.
/// * deep `(f (f (f …)))` — refused past [maxParenDepth], before the
///   recursive parser runs.
/// * annotations — `: int`, `(Int 0 128)`, `(Member int (1 2))`,
///   `(fn (int) int)`, `->` return types; see `type_decls.dart` for
///   how they lower to kinds.
///
/// | Symbol | Meaning |
/// |--------|---------|
/// | [maxParenDepth] | source parens: refused past 64 levels |
/// | [maxRuleDepth] | grammar rules: the engine refuses past 120 |
library;

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:coding_adventures_twig_lexer/twig_lexer.dart' as twig_lexer;

import '_grammar.dart' as grammar_data;
import 'ast.dart';
import 'budgets.dart';
import 'errors.dart';
import 'extractor.dart';

/// The source may nest `(...)` at most this deep. Checked in one
/// pass over the token stream, before the recursive grammar parser
/// sees the input, so a hostile nesting cannot exhaust the stack.
const int maxParenDepth = 64;

/// The grammar parser refuses derivations nesting one rule inside
/// another deeper than this (grammar rule depth, not source parens).
const int maxRuleDepth = 120;

/// The Twig grammar: the shared memoizing engine plus these rules.
ParserGrammar twigGrammar() => grammar_data.parserGrammar;

/// Tokenize `source`, then refuse streams over [maxTokens] and names
/// over [maxNameBytes].
///
/// The reference keeps the token and name budgets as two passes over
/// the lexer's output. This port runs the same two checks in one
/// pass ([checkTokens]); the budgets differ only in which trips
/// first on an input that breaks both.
///
/// Public-in-src for white-box tests; the barrel re-exports only the
/// reference's root surface.
List<Token> tokenizeTwigChecked(String source) {
  List<Token> tokens;
  try {
    tokens = twig_lexer.tokenizeTwig(source);
  } on LexerError catch (e) {
    throw TwigParseError(
        message: 'lexer error: ${e.message}', line: e.line, column: e.column);
  }
  checkTokens(tokens);
  return tokens;
}

/// Refuse a stream nesting `(...)` deeper than [maxParenDepth]. One
/// pass over the token types; unpaired `)` floors at zero (it is a
/// syntax error later, not a budget question now).
///
/// Public-in-src for white-box tests (the reference keeps it private
/// but tests it in-crate); not re-exported from the barrel.
void checkParenDepth(Iterable<Token> tokens) {
  var depth = 0;
  for (final t in tokens) {
    if (t.type == 'LPAREN') {
      depth += 1;
      if (depth > maxParenDepth) {
        throw TwigParseError(
            message: 'source LPAREN nesting exceeds MAX_PAREN_DEPTH '
                '($maxParenDepth) — refusing to invoke parser to avoid '
                'stack overflow',
            line: t.line,
            column: t.column);
      }
    } else if (t.type == 'RPAREN' && depth > 0) {
      depth -= 1;
    }
  }
}

/// A grammar parser over `source`, budgets enforced. The reference
/// does NOT run the paren scan here (that is only
/// [parseToAst]'s); mirrored.
GrammarParser createTwigParser(String source) =>
    GrammarParser(tokenizeTwigChecked(source), twigGrammar(),
        options: const GrammarParserOptions(maxDepth: maxRuleDepth));

/// A grammar parser over a pre-lexed stream, as parsed by
/// [createTwigParser]. No budgets: the caller lexed outside this
/// module, so it owns the budget decision.
GrammarParser createTwigParserFromTokens(List<Token> tokens) =>
    GrammarParser(tokens, twigGrammar(),
        options: const GrammarParserOptions(maxDepth: maxRuleDepth));

/// Source text → generic grammar tree. Runs every budget the
/// reference runs, in the same order: token/name, parens, depth.
ASTNode parseToAst(String source) {
  final tokens = tokenizeTwigChecked(source);
  checkParenDepth(tokens);
  try {
    return createTwigParserFromTokens(tokens).parse();
  } on GrammarParseError catch (e) {
    // The engine only throws null-token errors for an empty grammar;
    // this grammar has 31 rules, so the token is always present.
    final token = e.token!;
    throw TwigParseError(
        message: e.message, line: token.line, column: token.column);
  }
}

/// Source text → typed Twig AST. Everything above, plus the
/// extractor (which re-checks the name token that carries each
/// symbol and the generated-name total).
Program parseTwig(String source) => extractProgram(parseToAst(source));

/// [parseTwig], returning `null` instead of throwing.
Program? tryParseTwig(String source) {
  try {
    return parseTwig(source);
  } on TwigParseError {
    return null;
  }
}
