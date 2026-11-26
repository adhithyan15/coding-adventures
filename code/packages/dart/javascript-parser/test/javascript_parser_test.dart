/// Mirror of the reference crate's `lib.rs` test module.
library;

import 'package:coding_adventures_correlation_vector/correlation_vector.dart';
import 'package:coding_adventures_javascript_ast/javascript_ast.dart' as jsast;
import 'package:coding_adventures_javascript_lexer/javascript_lexer.dart'
    as jslexer;
import 'package:coding_adventures_javascript_parser/javascript_parser.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:test/test.dart';

/// Every terminal's (type, text), left to right.
List<String> leaves(ASTNode node) {
  final out = <String>[];
  void walk(ASTNode n) {
    for (final child in n.children) {
      if (child is ASTNode) {
        walk(child);
      } else if (child is Token) {
        out.add('${child.type}:${child.value}');
      }
    }
  }

  walk(node);
  return out;
}

/// The CST for [source], from the same typed parse closurec uses.
ASTNode typedCst(String source) =>
    parseJavascriptTyped(source, EsVersion.es2020);

/// The smallest limit [checkChainSpine] accepts [source] under.
int spineHeight(String source) {
  final cst = typedCst(source);
  for (var limit = 1; limit < 100000; limit++) {
    try {
      checkChainSpine(cst, limit);
      return limit;
    } on ChainSpineError {
      continue;
    }
  }
  throw StateError('height over 100k');
}

void assertParses(String src, EsVersion version) {
  final node = parseJavascriptTyped(src, version);
  expect(node.ruleName, 'program', reason: '$version `$src`');
}

String nestedParenSource(int n) => 'var x = ${'(' * n}1${')' * n};';

void main() {
  test('bounded_cst_keeps_asi_and_lexes_division_with_the_mode_table', () {
    // ASI ran: two statements without a semicolon between them, each a
    // left-folded division chain.
    final cst = parseJavascriptCstBounded(
        'console.log(8 / 2 / 2)\nconsole.log(6 / 3 / 2)', EsVersion.es2020);
    expect(cst.ruleName, 'program');
    expect(cst.children.length, 2);
    // A slash with no operand on one side is still a syntax error.
    for (final source in ['console.log(8 /);', 'console.log(8 / / 2);']) {
      expect(() => parseJavascriptCstBounded(source, EsVersion.es2020),
          throwsA(anything),
          reason: source);
    }
    // Grouping depth still goes through the guarded parser path.
    final deep = '${'(' * 200}1${')' * 200};';
    expect(() => parseJavascriptCstBounded(deep, EsVersion.es2020),
        throwsA(anything));
  });

  test('a_regex_in_expression_position_is_one_token_not_a_division_chain', () {
    final cst =
        parseJavascriptCstBounded('console.log(/1/);', EsVersion.es2020);
    final out = leaves(cst);
    expect(out.any((leaf) => leaf == 'REGEX:/1/'), isTrue, reason: '$out');
    // And in operand position the same characters are two divisions.
    final cst2 =
        parseJavascriptCstBounded('console.log(x /1/ 2);', EsVersion.es2020);
    final out2 = leaves(cst2);
    expect(out2.any((leaf) => leaf.startsWith('REGEX')), isFalse,
        reason: '$out2');
  });

  test('bounded_cst_division_chains_lex_as_division_in_every_moded_edition',
      () {
    for (final version in EsVersion.values) {
      if (version == EsVersion.es1 ||
          version == EsVersion.es3 ||
          version == EsVersion.es5) {
        continue;
      }
      final cst = parseJavascriptCstBounded('console.log(8 / 2 / 2);', version);
      final out = leaves(cst);
      expect(out.any((leaf) => leaf.startsWith('REGEX')), isFalse,
          reason: '$version: $out');
    }
  });

  test('bounded_cst_rejects_flat_spines', () {
    for (final length in [5000, 20000]) {
      for (final source in [
        'console.log(${List.filled(length, '1').join('/')});',
        'x${'.x' * length};',
        'x${'()' * length};',
      ]) {
        try {
          parseJavascriptCstBounded(source, EsVersion.es2020);
          fail('must reject spine: length $length');
        } catch (e) {
          expect('$e', contains('spine limit'), reason: '$e');
        }
      }
    }
    // List breadth must not be confused with recursively dropped depth.
    final source = 'console.log(1);' * 1000;
    final cst = parseJavascriptCstBounded(source, EsVersion.es2020);
    expect(cst.children.length, 1000);
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('chain_spine_charges_each_link_by_its_cst_children', () {
    // Each extra `+ x` adds exactly one level, whatever the CST overhead.
    // A binary link is two CST children (the operator token and the
    // operand), so each extra `+ x` costs two units of height.
    final base = spineHeight('x+x;');
    for (final extra in [1, 10, 100]) {
      final source = 'x${'+x' * (1 + extra)};';
      expect(spineHeight(source), base + 2 * extra, reason: source);
    }
    // A call link is one child (its argument list), so it costs one.
    final base2 = spineHeight('f();');
    expect(spineHeight('f${'()' * 101};'), base2 + 100);
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('chain_spine_accepts_at_the_limit_and_rejects_one_past', () {
    final source = 'x${'&&x' * 300};';
    final height = spineHeight(source);
    final cst = typedCst(source);
    checkChainSpine(cst, height);
    try {
      checkChainSpine(cst, height - 1);
      fail('must reject one past');
    } on ChainSpineError catch (e) {
      expect(e.maxSpine, height - 1);
    }
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('chain_spine_error_points_at_the_chain', () {
    // The chain starts on line 2, column 13.
    final source = 'var x = 1;\nconsole.log(x${'+x' * 600});';
    try {
      checkChainSpine(typedCst(source), 512);
      fail('must reject');
    } on ChainSpineError catch (e) {
      expect((e.line, e.column), (2, 13));
      expect('$e',
          'JavaScript expression chain at 2:13 is nested too deeply to compile (spine limit 512)');
    }
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('chain_spine_charges_every_chain_rule', () {
    // Binary, logical, nullish, member, optional, call and `new` chains all
    // fold into nested nodes, so 2,000 links of any of them exceed 1,000.
    for (final source in [
      'x${'*x' * 2000};',
      'x${'||x' * 2000};',
      'x${'??x' * 2000};',
      'x${'<<x' * 2000};',
      'x${'.a' * 2000};',
      'x${'?.a' * 2000};',
      'x${'()' * 2000};',
      'x${'[0]' * 2000};',
    ]) {
      expect(() => checkChainSpine(typedCst(source), 1000),
          throwsA(isA<ChainSpineError>()),
          reason: source.substring(0, 20));
    }
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('chain_spine_counts_nested_chains_together', () {
    // `(x+…+x) + (x+…+x)`: the outer chain sits on top of an inner one, so
    // its height includes the inner chain's height.
    final inner = 'x${'+x' * 400}';
    final flat = spineHeight('$inner;');
    final nested = spineHeight('($inner)+x;');
    expect(nested > flat, isTrue, reason: 'nested $nested vs flat $flat');
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('chain_spine_ignores_statement_list_breadth', () {
    // 5,000 sibling statements are a wide list, not a deep chain.
    final source = 'f(x+x);' * 5000;
    checkChainSpine(typedCst(source), 64);
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('bounded_cst_rejects_exponent_tokens_before_recursive_parsing', () {
    for (final source in [
      '1 ** 2;',
      'x **= 2;',
      'console.log(${List.filled(200, '1').join('**')});',
      'console.log(${List.filled(5000, '1').join('**')});',
    ]) {
      try {
        parseJavascriptCstBounded(source, EsVersion.es2020);
        fail('must reject: $source');
      } catch (e) {
        expect('$e', contains('exponentiation is unsupported'), reason: '$e');
      }
    }
    for (final source in ["'**';", 'console.log(1 /* ** */ / 2 / 2);']) {
      parseJavascriptCstBounded(source, EsVersion.es2020);
    }
    // The unbounded typed-program pipeline accepts exponentiation: the
    // bridge lowers `**` to a BinaryExpression.
    expect(
      () => parseJavascriptProgram('1 ** 2;', EsVersion.es2020),
      returnsNormally,
    );
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('parses_es5_javascript', () {
    final ast = parseJavascript('var x = 1;', 'es5');
    expect(ast.ruleName, 'program');
  });

  test('parses_versioned_ecmascript', () {
    final ast = parseJavascript('let x = 1;', 'es2015');
    expect(ast.ruleName, 'program');
  });

  test('all_supported_versions_load', () {
    for (final version in supportedVersions) {
      final ast = parseJavascript('', version);
      expect(ast.ruleName, 'program', reason: 'version $version');
    }
  });

  test('parse_typed_es2015', () {
    final ast = parseJavascriptTyped('let x = 1;', EsVersion.es2015);
    expect(ast.ruleName, 'program');
  });

  test('default_es_version_constant_is_es2025', () {
    expect(defaultEsVersion, EsVersion.es2025);
  });

  test('all_typed_versions_load', () {
    for (final version in EsVersion.values) {
      final ast = parseJavascriptTyped('', version);
      expect(ast.ruleName, 'program', reason: 'version $version');
    }
  });

  test('create_parser_typed', () {
    // Constructor returns (it does no parsing yet).
    createJavascriptParserTyped('var x = 1;', EsVersion.es5);
  });

  test(
      'checked_cv_root_allocation_and_contribution_failures_return_parser_errors',
      () {
    // (Token count first, as in the reference.)
    final tokens = jslexer.tokenizeJavascriptTyped('1;', EsVersion.es5).length;
    final capped = CVLog.newCheckedCompact(GraphLimits(maxNodes: tokens));
    try {
      parseJavascriptWithCv('1;', 'input.js', EsVersion.es5, capped);
      fail('must fail on nodes limit');
    } catch (e) {
      expect('$e', contains('nodes limit'), reason: '$e');
    }
    final capped2 = CVLog.newCheckedCompact(const GraphLimits(maxEvents: 0));
    try {
      parseJavascriptWithCv('1;', 'input.js', EsVersion.es5, capped2);
      fail('must fail on events limit');
    } catch (e) {
      expect('$e', contains('events limit'), reason: '$e');
    }
  });

  test('parse_with_cv_assigns_a_program_id', () {
    final cv = CVLog(enabled: true);
    final pwc =
        parseJavascriptWithCv('var x = 1;', 'src/test.js', EsVersion.es5, cv);
    expect(pwc.ast.ruleName, 'program');
    expect(pwc.cv.isNotEmpty, isTrue,
        reason: 'expected a non-empty program CV id');
  });

  test('parse_with_cv_program_id_resolves_in_log', () {
    final cv = CVLog(enabled: true);
    final pwc =
        parseJavascriptWithCv('var x = 1;', 'lookup.js', EsVersion.es5, cv);
    final entry = cv.get(pwc.cv);
    expect(entry, isNotNull, reason: 'program CV ${pwc.cv} not found in log');
    final origin = entry!.origin;
    expect(origin, isNotNull, reason: 'program CV must have an Origin');
    expect(origin!.source, 'lookup.js');
    expect(origin.location, '0:0');
  });

  test('parse_with_cv_appends_constructed_contribution', () {
    final cv = CVLog(enabled: true);
    final pwc =
        parseJavascriptWithCv('var x = 1;', 'src.js', EsVersion.es5, cv);
    final history = cv.history(pwc.cv);
    final constructed = history.firstWhere(
        (c) => c.source == 'parser' && c.tag == 'constructed',
        orElse: () =>
            throw StateError('expected one parser/constructed contribution'));
    expect(constructed.meta['rule'], 'program');
    expect(constructed.meta['version'], 'es5');
  });

  test('parse_with_cv_program_has_token_ancestors', () {
    final cv = CVLog(enabled: true);
    final pwc =
        parseJavascriptWithCv('var x = 1;', 'anc.js', EsVersion.es5, cv);
    // The program CV was minted via cv.merge(token_ids, ...) so it
    // should have at least one ancestor.
    final ancestors = cv.ancestors(pwc.cv);
    expect(ancestors.isNotEmpty, isTrue,
        reason: 'expected program CV to have token ancestors');
  });

  test('parse_with_cv_disabled_log_still_returns_ast', () {
    // Disabled log keeps API shape but skips storage. The parser must
    // not fail and must still return a valid AST.
    final cv = CVLog(enabled: false);
    final pwc =
        parseJavascriptWithCv('var x = 1;', 'off.js', EsVersion.es5, cv);
    expect(pwc.ast.ruleName, 'program');
    expect(pwc.cv.isNotEmpty, isTrue);
  });

  test('cloc17_assignment_statements_parse_every_version', () {
    for (final version in EsVersion.values) {
      assertParses('a = 1;', version);
      assertParses('a += 1;', version);
      assertParses('a.b = 1;', version);
      assertParses('a = b = c;', version);
      assertParses('a = b ? c : d;', version);
    }
  });

  test('cloc17_compound_assignment_operators_parse', () {
    for (final src in [
      'a += 1;',
      'a -= 1;',
      'a *= 1;',
      'a /= 1;',
      'a %= 1;',
      'a <<= 1;',
      'a >>= 1;',
      'a >>>= 1;',
      'a &= 1;',
      'a |= 1;',
      'a ^= 1;',
    ]) {
      assertParses(src, EsVersion.es2025);
    }
  });

  test('cloc17_non_assignment_forms_still_parse_every_version', () {
    for (final version in EsVersion.values) {
      assertParses('a;', version);
      assertParses('a.b;', version);
      assertParses('f();', version);
      assertParses('a + b;', version);
      assertParses('a ? b : c;', version);
      assertParses('var x = 1;', version);
    }
  });

  test('cloc17_arrow_and_yield_unaffected_on_modern_versions', () {
    for (final version in [EsVersion.es2015, EsVersion.es2025]) {
      assertParses('var f = x => x;', version);
    }
    // `yield` is only meaningful inside a generator body.
    assertParses('function* g() { yield 1; }', EsVersion.es2025);
  });

  test('cloc17_assignment_bridges_to_assignment_expression', () {
    // End-to-end through the bridge: the parsed assignment must produce an
    // `AssignmentExpression` typed node (not a parse error / fallback),
    // proving the fix unblocks the downstream optimization pipeline and
    // not merely the parser.
    final program = parseJavascriptProgram('a = 1;', EsVersion.es2025);
    expect(program.body, hasLength(1));
    final item = program.body.first;
    expect(
      item is jsast.StatementItem &&
          (item).statement is jsast.Tagged &&
          ((item).statement as jsast.Tagged).statement
              is jsast.TaggedStatementExpression,
      isTrue,
      reason: 'expected an expression statement, got $item',
    );
    final e = (((item as jsast.StatementItem).statement as jsast.Tagged)
            .statement as jsast.TaggedStatementExpression)
        .statement
        .expression;
    expect(
      e,
      isA<jsast.AssignmentExpression>(),
      reason: 'expected AssignmentExpression, got $e',
    );
  });

  test('deeply_nested_input_returns_error_not_overflow', () {
    // No threads in Dart; the entry-checked guard bounds recursion
    // to 128 frames, so this runs safely in-process.
    expect(() => parseJavascript(nestedParenSource(5000), 'es2020'),
        throwsA(anything),
        reason:
            'deeply-nested input must fail with an error, not parse or crash');
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('nesting_up_to_cap_still_parses', () {
    // Boundary measured on this engine by direct probe: 17/18,
    // exactly matching the reference.
    expect(
        () => parseJavascript(nestedParenSource(17), 'es2020'), returnsNormally,
        reason: '17 levels must stay under the cap');
    expect(() => parseJavascript(nestedParenSource(18), 'es2020'),
        throwsA(anything),
        reason: 'one nesting level past the cap must fail');
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('typed_entry_point_also_rejects_deep_nesting', () {
    // Constructing the parser always succeeds (it does no parsing
    // yet), but parsing deeply-nested input must fail cleanly.
    final parser =
        createJavascriptParserTyped(nestedParenSource(5000), EsVersion.es2020);
    expect(() => parser.parse(), throwsA(anything),
        reason: 'deeply-nested input must fail to parse');
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('cv_entry_point_also_rejects_deep_nesting', () {
    final cv = CVLog(enabled: false);
    expect(
        () => parseJavascriptWithCv(
            nestedParenSource(5000), 'test.js', EsVersion.es2020, cv),
        throwsA(anything));
  }, timeout: const Timeout(Duration(minutes: 5)));
}
