/// Unit tests for the prolog-parser lane, mirroring the reference suite
/// test-for-test (13 tests).
library;

import 'package:coding_adventures_logic_core/logic_core.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_prolog_parser/prolog_parser.dart';
import 'package:test/test.dart';

List<ProgramItem> parse(String src) =>
    collectClausesAndQueries(parseIsoProlog(src));

String nestedCompoundSource(int n) {
  final buf = StringBuffer('f(');
  for (var i = 0; i < n; i++) {
    buf.write('f(');
  }
  buf.write('1');
  for (var i = 0; i < n; i++) {
    buf.write(')');
  }
  buf.write(').');
  return buf.toString();
}

void main() {
  group('facts and rules', () {
    test('bare atom fact', () {
      final items = parse('homer.');
      expect(items.length, equals(1));
      final first = items[0];
      if (first is! FactItem) fail('expected Fact, got $first');
      expect(first.term, equals(atom('homer')));
    });

    test('compound fact', () {
      final items = parse('father(homer, bart).');
      expect(items.length, equals(1));
      final first = items[0];
      if (first is! FactItem) fail('expected compound fact, got $first');
      final term = first.term;
      if (term is! CompoundTerm) fail('expected Compound, got $term');
      expect(term.functor, equals('father'));
      expect(term.args.length, equals(2));
      expect(term.args[0], equals(atom('homer')));
      expect(term.args[1], equals(atom('bart')));
    });

    test('rule with single body goal', () {
      final items = parse('parent(X, Y) :- father(X, Y).');
      expect(items.length, equals(1));
      final first = items[0];
      if (first is! RuleItem) fail('expected Rule, got $first');
      expect(first.body.length, equals(1));
    });

    test('rule with conjunction body', () {
      final items = parse('gp(X, Z) :- parent(X, Y), parent(Y, Z).');
      final first = items[0];
      if (first is! RuleItem) fail('expected Rule, got $first');
      expect(first.body.length, equals(2));
    });

    test('query with conjunction', () {
      final items = parse('?- a, b, c.');
      final first = items[0];
      if (first is! QueryItem) fail('expected Query, got $first');
      expect(first.goals.length, equals(3));
    });

    test('variable identity shared within clause', () {
      final items = parse('p(X, X).');
      final first = items[0];
      if (first is! FactItem) fail('got $first');
      final term = first.term;
      if (term is! CompoundTerm) fail('got $term');
      expect(term.args.length, equals(2));
      final a0 = term.args[0];
      final a1 = term.args[1];
      if (a0 is! VarTerm || a1 is! VarTerm) {
        fail('expected both args to be vars');
      }
      expect(a0.variable.id, equals(a1.variable.id));
    });

    test('list term lowers to cons cells', () {
      final items = parse('p([a, b, c]).');
      final first = items[0];
      if (first is! FactItem) fail('got $first');
      final term = first.term;
      if (term is! CompoundTerm) fail('got $term');
      expect(term.args.length, equals(1));
      expect(term.args[0].toString(), equals('.(a, .(b, .(c, [])))'));
    });

    test('list with tail variable', () {
      final items = parse('p([H | T]).');
      final first = items[0];
      if (first is! FactItem) fail('got $first');
      final term = first.term;
      if (term is! CompoundTerm) fail('got $term');
      final head = term.args[0];
      if (head is! CompoundTerm) fail('expected cons compound');
      expect(head.functor, equals('.'));
      expect(head.args.length, equals(2));
      expect(head.args[0], isA<VarTerm>());
      expect(head.args[1], isA<VarTerm>());
    });

    test('integer and float lower to their term kinds', () {
      final items = parse('p(42, 2.5).');
      final first = items[0];
      if (first is! FactItem) fail('got $first');
      final term = first.term;
      if (term is! CompoundTerm) fail('got $term');
      expect(term.args[0], equals(intTerm(42)));
      expect(term.args[1], equals(float(2.5)));
    });

    test('full small program returns three items', () {
      const src = 'father(homer, bart).\n'
          'parent(X, Y) :- father(X, Y).\n'
          '?- parent(homer, Who).\n';
      final items = parse(src);
      expect(items.length, equals(3));
      expect(items[0], isA<FactItem>());
      expect(items[1], isA<RuleItem>());
      expect(items[2], isA<QueryItem>());
    });

    test('try parse throws on syntax error', () {
      expect(() => tryParseIsoProlog('father(homer, bart.'),
          throwsA(isA<GrammarParseError>()));
    });
  });

  group('depth guard', () {
    test('deeply nested input fails closed without overflow', () {
      expect(() => tryParseIsoProlog(nestedCompoundSource(5000)),
          throwsA(isA<GrammarParseError>()));
    });

    test('reasonable nesting stays under the cap', () {
      expect(tryParseIsoProlog(nestedCompoundSource(10)), isNotNull);
    });
  });
}
