/// Coverage-closing extras beyond the reference mirrors: every lowering
/// shape, synthetic-AST defensive arms, value semantics, and error paths.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_logic_core/logic_core.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_prolog_parser/prolog_parser.dart';
import 'package:test/test.dart';

Token tok(String type, String value) =>
    Token(type: type, value: value, line: 1, column: 1);

ASTNode node(String rule, List<Object> children) =>
    ASTNode(ruleName: rule, children: children);

void main() {
  group('lowering shapes', () {
    test('anonymous variables are always fresh', () {
      final items = collectClausesAndQueries(parseIsoProlog('p(_, _).'));
      final first = items[0];
      if (first is! FactItem) fail('got $first');
      final term = first.term;
      if (term is! CompoundTerm) fail('got $term');
      final a0 = term.args[0];
      final a1 = term.args[1];
      if (a0 is! VarTerm || a1 is! VarTerm) fail('expected vars');
      expect(a0.variable.id == a1.variable.id, isFalse);
    });

    test('strings strip quotes', () {
      final items = collectClausesAndQueries(parseIsoProlog('p("hi").'));
      final first = items[0];
      if (first is! FactItem) fail('got $first');
      final term = first.term;
      if (term is! CompoundTerm) fail('got $term');
      expect(term.args[0], equals(string('hi')));
    });

    test('empty list lowers to nil', () {
      final items = collectClausesAndQueries(parseIsoProlog('p([]).'));
      final first = items[0];
      if (first is! FactItem) fail('got $first');
      final term = first.term;
      if (term is! CompoundTerm) fail('got $term');
      expect(term.args[0], equals(atom('[]')));
    });

    test('equality goals keep their operator', () {
      final eq = collectClausesAndQueries(parseIsoProlog('p(X) :- X = 1.'))[0];
      if (eq is! RuleItem) fail('got $eq');
      expect(eq.body.length, equals(1));
      expect(eq.body[0].toString(), equals('=(X, 1)'));
      final ne =
          collectClausesAndQueries(parseIsoProlog(r'p(X) :- X \= 1.'))[0];
      if (ne is! RuleItem) fail('got $ne');
      expect(ne.body[0].toString(), equals(r'\=(X, 1)'));
    });

    test('grouped goals unwrap parentheses', () {
      final items = collectClausesAndQueries(parseIsoProlog('?- (a).'));
      final first = items[0];
      if (first is! QueryItem) fail('got $first');
      expect(first.goals, equals([atom('a')]));
    });

    test('naf goals lower to backslash-plus compounds', () {
      // Rust-verified: ?- \+ p. => Query([\+(p)]).
      final items = collectClausesAndQueries(parseIsoProlog(r'?- \+ p.'));
      final first = items[0];
      if (first is! QueryItem) fail('got $first');
      expect(first.goals.length, equals(1));
      expect(first.goals[0].toString(), equals(r'\+(p)'));
      final rule = collectClausesAndQueries(parseIsoProlog(r'p :- \+ q.'))[0];
      if (rule is! RuleItem) fail('got $rule');
      expect(rule.body[0].toString(), equals(r'\+(q)'));
    });

    test('cut lowers to bang', () {
      final items = collectClausesAndQueries(parseIsoProlog('p :- !.'));
      final first = items[0];
      if (first is! RuleItem) fail('got $first');
      expect(first.body, equals([atom('!')]));
    });

    test('probabilistic fact and rule', () {
      final fact = collectClausesAndQueries(parseIsoProlog('0.5 :: p.'))[0];
      if (fact is! ProbabilisticFactItem) fail('got $fact');
      expect(fact.probability, equals(0.5));
      expect(fact.term, equals(atom('p')));
      final rule =
          collectClausesAndQueries(parseIsoProlog('0.5 :: p :- q.'))[0];
      if (rule is! ProbabilisticRuleItem) fail('got $rule');
      expect(rule.probability, equals(0.5));
      expect(rule.head, equals(atom('p')));
      expect(rule.body, equals([atom('q')]));
    });

    test('dcg statements lower as their head term', () {
      final items = collectClausesAndQueries(parseIsoProlog('p --> q.'));
      final first = items[0];
      if (first is! FactItem) fail('got $first');
      expect(first.term, equals(atom('p')));
    });

    test('disjunction branches lower sequentially', () {
      // Rust-verified: top-level branches each become a body goal; a grouped
      // disjunction keeps only its first branch (same quirk as reference).
      final top = collectClausesAndQueries(parseIsoProlog('p :- a ; b.'))[0];
      if (top is! RuleItem) fail('got $top');
      expect(top.body, equals([atom('a'), atom('b')]));
      final grouped =
          collectClausesAndQueries(parseIsoProlog('p :- (a ; b), c.'))[0];
      if (grouped is! RuleItem) fail('got $grouped');
      expect(grouped.body, equals([atom('a'), atom('c')]));
    });

    test('lowerTerm aliases astToTerm', () {
      final varMap = <String, LogicVar>{};
      final n = node('atom_term', [
        node('atom_token', [tok('ATOM', 'a')])
      ]);
      expect(lowerTerm(n, varMap), equals(astToTerm(n, varMap)));
    });
  });

  group('synthetic defensive arms', () {
    test('fallback lowers first node child', () {
      final inner = node('atom_token', [tok('ATOM', 'a')]);
      final outer = node('mystery_rule', [inner]);
      expect(astToTerm(outer, {}), equals(atom('a')));
    });

    test('fallback decodes first token by type', () {
      Map<String, LogicVar> fresh() => <String, LogicVar>{};
      expect(astToTerm(node('mystery', [tok('ATOM', 'a')]), fresh()),
          equals(atom('a')));
      final v = astToTerm(node('mystery', [tok('VARIABLE', 'X')]), fresh());
      expect(v, isA<VarTerm>());
      expect(astToTerm(node('mystery', [tok('ANON_VAR', '_')]), fresh()),
          isA<VarTerm>());
      expect(astToTerm(node('mystery', [tok('INTEGER', '42')]), fresh()),
          equals(intTerm(42)));
      expect(astToTerm(node('mystery', [tok('INTEGER', 'xx')]), fresh()),
          equals(intTerm(0)));
      expect(astToTerm(node('mystery', [tok('FLOAT', '2.5')]), fresh()),
          equals(float(2.5)));
      expect(astToTerm(node('mystery', [tok('FLOAT', 'xx')]), fresh()),
          equals(float(0.0)));
      expect(astToTerm(node('mystery', [tok('STRING', '"hi"')]), fresh()),
          equals(string('hi')));
      expect(astToTerm(node('mystery', [tok('STRING', 'bare')]), fresh()),
          equals(string('bare')));
      expect(astToTerm(node('mystery', [tok('WEIRD', 'q')]), fresh()),
          equals(atom('q')));
    });

    test('fallback with no children yields placeholder', () {
      expect(astToTerm(node('mystery', []), {}), equals(atom('?')));
    });

    test('equality with missing parts yields placeholders', () {
      expect(astToTerm(node('equality_goal', []), {}).toString(),
          equals('=(?, ?)'));
      final one = node('equality_goal', [
        node('term', [
          node('atom_term', [tok('ATOM', 'a')])
        ]),
      ]);
      expect(astToTerm(one, {}).toString(), equals('=(a, ?)'));
    });

    test('compound without functor yields placeholder', () {
      final n = node('compound_term', [tok('LPAREN', '(')]);
      expect(astToTerm(n, {}).toString(), equals('?()'));
    });

    test('functor search recurses and skips empty wrappers', () {
      final nested = node('compound_term', [
        node('atom_token', [
          node('wrapper', [tok('ATOM', 'f')]),
        ]),
      ]);
      expect(astToTerm(nested, {}).toString(), equals('f()'));
      final skipped = node('compound_term', [
        node('atom_token', [
          node('wrapper', []),
          tok('ATOM', 'g'),
        ]),
      ]);
      expect(astToTerm(skipped, {}).toString(), equals('g()'));
    });

    test('conjunction fallback recurses and honors cut', () {
      final recurse = node('program', [
        node('statement', [
          node('rule_statement', [
            node('callable_term', [
              node('atom_term', [tok('ATOM', 'p')]),
            ]),
            node('goal', [
              node('mystery_goal', [
                node('atom_term', [tok('ATOM', 'a')]),
              ]),
            ]),
          ]),
        ]),
      ]);
      final items = collectClausesAndQueries(recurse);
      expect(items.length, equals(1));
      final first = items[0];
      if (first is! RuleItem) fail('got $first');
      expect(first.body, equals([atom('a')]));
      final cut = node('program', [
        node('statement', [
          node('rule_statement', [
            node('callable_term', [
              node('atom_term', [tok('ATOM', 'p')]),
            ]),
            node('goal', [
              node('mystery_goal', [tok('CUT', '!')]),
            ]),
          ]),
        ]),
      ]);
      final cutItems = collectClausesAndQueries(cut);
      final cutFirst = cutItems[0];
      if (cutFirst is! RuleItem) fail('got $cutFirst');
      expect(cutFirst.body, equals([atom('!')]));
    });

    test('variable term without token yields empty name var', () {
      final v = astToTerm(node('variable_term', []), {});
      expect(v, isA<VarTerm>());
    });

    test('program skips non-statements and empty statements', () {
      final program = node('program', [
        tok('DOT', '.'),
        node('not_a_statement', [tok('ATOM', 'a')]),
        node('statement', [tok('DOT', '.')]),
        node('statement', [
          node('fact_statement', [
            node('term', [
              node('atom_term', [tok('ATOM', 'ok')]),
            ]),
          ]),
        ]),
      ]);
      final items = collectClausesAndQueries(program);
      expect(items.length, equals(1));
      expect(items[0], equals(FactItem(atom('ok'))));
    });

    test('rule without body and malformed probabilities', () {
      final headOnly = node('program', [
        node('statement', [
          node('rule_statement', [
            node('callable_term', [
              node('atom_term', [tok('ATOM', 'p')]),
            ]),
          ]),
        ]),
      ]);
      final items = collectClausesAndQueries(headOnly);
      expect(items.length, equals(1));
      final first = items[0];
      if (first is! RuleItem) fail('got $first');
      expect(first.body, isEmpty);
      final noGoal = node('program', [
        node('statement', [
          node('query_statement', [tok('QUERY', '?-')])
        ]),
      ]);
      expect(collectClausesAndQueries(noGoal), equals([QueryItem([])]));
      final badProb = node('program', [
        node('statement', [
          node('probabilistic_fact_statement', [
            node('probability', [tok('FLOAT', 'xx')]),
          ]),
        ]),
      ]);
      final probItems = collectClausesAndQueries(badProb);
      expect(probItems, equals([ProbabilisticFactItem(atom('?'), 0.0)]));
      final badRule = node('program', [
        node('statement', [
          node('probabilistic_rule_statement', [
            node('probability', [tok('FLOAT', 'xx')]),
          ]),
        ]),
      ]);
      expect(collectClausesAndQueries(badRule),
          equals([ProbabilisticRuleItem(atom('?'), [], 0.0)]));
    });
  });

  group('item values', () {
    test('items compare and hash by value', () {
      final items = <ProgramItem>[
        FactItem(atom('a')),
        FactItem(atom('b')),
        RuleItem(atom('p'), [atom('a')]),
        RuleItem(atom('p'), [atom('a'), atom('b')]),
        QueryItem([atom('a')]),
        QueryItem([atom('b')]),
        const ProbabilisticFactItem(AtomTerm('p'), 0.5),
        const ProbabilisticFactItem(AtomTerm('p'), 0.7),
        const ProbabilisticRuleItem(AtomTerm('p'), [AtomTerm('q')], 0.5),
      ];
      for (var i = 0; i < items.length; i++) {
        for (var j = 0; j < items.length; j++) {
          expect(items[i] == items[j], equals(i == j), reason: '$i vs $j');
        }
      }
      expect(FactItem(atom('a')) == atom('a'), isFalse);
      final set = <ProgramItem>{};
      for (final item in items) {
        set.add(item);
      }
      expect(set.length, equals(items.length));
    });
  });

  group('errors', () {
    test('parseIsoProlog wraps failures as StateError', () {
      expect(
          () => parseIsoProlog('father(homer, bart.'),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              contains('ISO Prolog parse failed'))));
      expect(
          () => parseIsoProlog('\x00'),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              contains('ISO Prolog tokenization failed'))));
    });

    test('deep nesting reports the depth limit', () {
      final deep = StringBuffer('f(');
      for (var i = 0; i < 5000; i++) {
        deep.write('f(');
      }
      deep.write('1');
      for (var i = 0; i < 5000; i++) {
        deep.write(')');
      }
      deep.write(').');
      // The engine surfaces the refusal through the furthest-failure
      // message naming the nesting limit (fails closed, no overflow).
      expect(
          () => tryParseIsoProlog(deep.toString()),
          throwsA(isA<GrammarParseError>().having((e) => e.message, 'message',
              contains('supported nesting limit'))));
    });
  });
}
