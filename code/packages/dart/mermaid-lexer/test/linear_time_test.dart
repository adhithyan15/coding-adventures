/// A lexer tries each pattern at each position. A pattern that reads a long run
/// again for every place it could have stopped is quadratic, and a crafted
/// diagram then stalls the lexer. Ten times the input should cost about ten
/// times as long; a quadratic pattern costs about a hundred times.
library;

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_mermaid_lexer/src/_grammar.dart';
import 'package:test/test.dart';

/// The quickest of several timings, which is the least disturbed one.
int bestMicros(RegExp regex, String text) {
  var best = 1 << 62;
  for (var round = 0; round < 3; round++) {
    final watch = Stopwatch()..start();
    for (var i = 0; i < 3; i++) {
      regex.matchAsPrefix(text);
    }
    watch.stop();
    if (watch.elapsedMicroseconds < best) best = watch.elapsedMicroseconds;
  }
  return best;
}

/// The witness is [head] followed by [unit], repeated to the wanted length.
void expectLinear(TokenGrammar grammar, String name, String head, String unit) {
  final definition = grammar.definitions.singleWhere((d) => d.name == name);
  final regex = RegExp(definition.pattern);
  String witness(int length) => head + unit * (length ~/ unit.length);
  final short = bestMicros(regex, witness(2000));
  final long = bestMicros(regex, witness(20000));
  // Below 20 microseconds the clock says more about itself than the pattern.
  expect(long, lessThan(40 * (short < 20 ? 20 : short)),
      reason: '$name: ${short}us then ${long}us');
}

void main() {
  test('requirement RELATIONSHIP', () {
    expectLinear(tokenGrammarRequirement, 'RELATIONSHIP', 'a', ' ');
  });
  test('radar CURVE_STATEMENT', () {
    expectLinear(tokenGrammarRadar, 'CURVE_STATEMENT', 'curve', ' ');
    expectLinear(tokenGrammarRadar, 'CURVE_STATEMENT', 'curve a{1},', ' ');
  });
  test('swimlane DOTTED_LABEL_EDGE_LINE', () {
    expectLinear(tokenGrammarSwimlane, 'DOTTED_LABEL_EDGE_LINE', 'A-.a', '.');
    expectLinear(tokenGrammarSwimlane, 'DOTTED_LABEL_EDGE_LINE', 'A', '-.a');
  });
}
