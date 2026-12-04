/// Shared helpers for the ruby-lexer mirror suite.
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';

/// `(type, value)` pairs, omitting EOF. Mirrors the reference
/// `pairs` helper in `mod tests`.
List<(String, String)> pairs(List<Token> toks) => [
      for (final t in toks)
        if (t.type != TokenType.eof) (t.type, t.value),
    ];

/// Every token value, including EOF's empty value.
List<String> values(List<Token> toks) => [for (final t in toks) t.value];

/// Lex [source] up to the end of the state machine, before any fusion
/// pass. `null` when the engine itself refuses the input.
(List<Token>, List<bool>)? prefusion(String source) {
  final RubyLexer lexer;
  try {
    lexer = RubyLexer('1.8');
  } on String {
    return null;
  }
  try {
    lexer.push(source);
  } on RubyLexError {
    return null;
  }
  try {
    lexer.drainMachine();
  } on String {
    return null;
  }
  final toks = lexer.drainTokens();
  return (toks, List.of(lexer.whitespaceBeforeToken));
}
