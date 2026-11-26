/// Grammar-driven Perl-language parser.
///
/// Like `perl-lexer`, this package owns compiled grammars, not parsing
/// code: the generic [GrammarParser] runs over a [ParserGrammar]
/// generated from `code/grammars/perl/`. [releaseParserGrammar]
/// returns the grammar of exactly one inventory release (LANG84);
/// [parsePerl] keeps using the unversioned LANG81 execution grammar
/// (`perl.grammar`).
library;

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:coding_adventures_perl_lexer/perl_lexer.dart';

import '_grammar.dart' as grammar_data;

export '_grammar.dart'
    show
        grammarClass,
        perlInventory,
        releaseParserGrammar,
        supportedReleases,
        unversionedParserGrammar;

/// The parser's rule-depth cap. [GrammarParser]'s default is unbounded,
/// so every Perl parse sets this explicitly (LANG84 C5). The bounded
/// grammar nests one `unary` per `-`, so a deep `- - - … 1` reaches
/// this cap and is refused with an error rather than overflowing the
/// stack.
const int maxRuleDepth = 96;

/// Parse the accepted Perl subset with the unversioned LANG81 grammar,
/// rejecting trailing or malformed syntax.
///
/// Throws [LexerError] when [source] does not lex and
/// [GrammarParseError] on syntax errors or depth-cap trips (the
/// reference wraps both in a `'Perl parse failed: …'` string; Dart
/// lanes propagate the structured errors instead).
ASTNode parsePerl(String source) {
  final tokens = tokenizePerl(source);
  return GrammarParser(
    tokens,
    grammar_data.unversionedParserGrammar(),
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  ).parse();
}
