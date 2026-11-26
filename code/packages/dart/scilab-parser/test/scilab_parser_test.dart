/// Port of the reference `rust/scilab-parser` unit suite (all 55
/// tests, with all seven recursion-shape boundaries re-measured on
/// this engine: parens 7/8, power 53/54, nested `if` 27/28, matrix
/// 6/7, chained assignment 108/109, nested calls 6/7, unary chain
/// 107/108 — identical to the reference) plus nullable-twin tests.
library;

import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_scilab_parser/scilab_parser.dart';
import 'package:test/test.dart';

bool containsRule(ASTNode node, String name) {
  if (node.ruleName == name) return true;
  return node.children.any((c) => c is ASTNode && containsRule(c, name));
}

bool parses(String src) => tryParseScilab(src) != null;

String nestedParenSource(int n) => 'r = ${'(' * n}5${')' * n}\n';
String powerChainSource(int n) => 'r = 1${'^1' * n}\n';

String nestedIfSource(int n) {
  final buf = StringBuffer();
  for (var i = 0; i < n; i++) {
    buf.write('if 1 then ');
  }
  buf.write('5');
  for (var i = 0; i < n; i++) {
    buf.write(' end');
  }
  buf.write('\n');
  return buf.toString();
}

String nestedMatrixSource(int n) => 'r = ${'[' * n}5${']' * n}\n';
String assignmentChainSource(int n) => 'r${'=r' * n}\n';
String nestedCallSource(int n) => 'r = ${'f(' * n}5${')' * n}\n';
String unaryPrefixChainSource(int n) => 'r = ${'-' * n}5\n';

void main() {
  group('reference suite', () {
    test('program is the root', () {
      expect(parseScilab('x = 5\n').ruleName, equals('program'));
    });

    test('assignment with semicolon suppresses nothing structurally', () {
      // The grammar keeps whichever terminator was used (`;` vs
      // newline/comma) in the tree; a future runtime decides display
      // suppression.
      expect(parses('x = 5;\n'), isTrue);
      expect(parses('x = 5\n'), isTrue);
      expect(parses('x = 5,\n'), isTrue);
    });

    test('bare trailing statement with no terminator parses', () {
      expect(parses('x = 5'), isTrue);
    });

    test('if end with newline separator no then', () {
      final ast = parseScilab('if x\n y = 1\nend\n');
      expect(containsRule(ast, 'if_stmt'), isTrue);
    });

    test('if end with comma separator no then', () {
      final ast = parseScilab('if x, y = 1, end\n');
      expect(containsRule(ast, 'if_stmt'), isTrue);
    });

    test('if end with then linker', () {
      final ast = parseScilab('if x then y = 1, end\n');
      expect(containsRule(ast, 'if_stmt'), isTrue);
    });

    test('if then with no trailing separator before body', () {
      // MA10's own reading: `then` REPLACES the comma/newline, it
      // does not require one in addition — `then y = 1` with nothing
      // at all between the keyword and the first body statement must
      // parse.
      expect(parses('if x then y = 1\nend\n'), isTrue);
    });

    test('elseif and else with and without then', () {
      final ast =
          parseScilab('if x then y = 1\nelseif z, y = 2\nelse y = 3\nend\n');
      expect(containsRule(ast, 'elseif_clause'), isTrue);
      expect(containsRule(ast, 'else_clause'), isTrue);
    });

    test('bare end does not close a function', () {
      // `endfunction` is required to close a function — a generic
      // `end` must NOT close it (MA10 §1 finding 7 / §3). Here a
      // bare `end` closes the `if`, leaving the function itself
      // unclosed, so the whole thing must fail to parse.
      expect(tryParseScilab('function y = f(x)\n if x then y = 1\n end\nend\n'),
          isNull);
    });

    test('select case else end with then', () {
      final ast = parseScilab(
          'select x\n case 1 then y = 1\n case 2 then y = 2\n else y = 0\n end\n');
      expect(containsRule(ast, 'select_stmt'), isTrue);
      expect(containsRule(ast, 'case_clause'), isTrue);
      expect(containsRule(ast, 'else_clause'), isTrue);
    });

    test('select case else end with comma no then', () {
      final ast = parseScilab(
          'select x, case 1, y = 1, case 2, y = 2, else y = 0, end\n');
      expect(containsRule(ast, 'select_stmt'), isTrue);
      expect(containsRule(ast, 'case_clause'), isTrue);
    });

    test('select header itself accepts bare newline separator', () {
      expect(parses('select x\ncase 1 then y = 1\nend\n'), isTrue);
    });

    test('switch and otherwise are not valid scilab constructs', () {
      // Scilab has neither spelling (MA10 §1 finding 4) — `switch`/
      // `otherwise` are ordinary NAMEs to the lexer, so this is just
      // two bare names juxtaposed with no operator, a syntax error.
      expect(tryParseScilab('switch x\n otherwise y = 1\n end\n'), isNull);
    });

    test('while end with do linker', () {
      final ast = parseScilab('while x do y = 1, end\n');
      expect(containsRule(ast, 'while_stmt'), isTrue);
    });

    test('while end with comma no do', () {
      expect(parses('while x, y = 1, end\n'), isTrue);
    });

    test('while end with newline no do', () {
      expect(parses('while x\n y = 1\nend\n'), isTrue);
    });

    test('for end with do linker', () {
      final ast = parseScilab('for i = 1:10 do y = i, end\n');
      expect(containsRule(ast, 'for_stmt'), isTrue);
    });

    test('for end with newline no do', () {
      expect(parses('for i = 1:10\n y = i\nend\n'), isTrue);
    });

    test('break and continue parse inside loops', () {
      expect(parses('while x do break, end\n'), isTrue);
      expect(parses('for i = 1:10 do continue, end\n'), isTrue);
    });

    test('function with single return and params', () {
      final ast = parseScilab('function y = f(x)\n y = x * 2\nendfunction\n');
      expect(containsRule(ast, 'func_def'), isTrue);
      expect(containsRule(ast, 'func_returns'), isTrue);
    });

    test('function with multiple returns', () {
      final ast =
          parseScilab('function [a, b] = f(x)\n a = x\n b = x\nendfunction\n');
      expect(containsRule(ast, 'func_def'), isTrue);
    });

    test('function with no return value', () {
      expect(parses('function f(x)\n disp(x)\nendfunction\n'), isTrue);
    });

    test('function with no parameters at all', () {
      // Parens themselves are optional in this grammar — unchanged
      // inheritance from matlab.grammar's own `func_def` shape.
      expect(parses('function y = f()\n y = 1\nendfunction\n'), isTrue);
    });

    test('endfunction is required not generic end', () {
      expect(tryParseScilab('function y = f(x)\n y = x\nend\n'), isNull);
      expect(parses('function y = f(x)\n y = x\nendfunction\n'), isTrue);
    });

    test('additive and multiplicative precedence', () {
      // a + b * c -> a + (b*c)
      final ast = parseScilab('r = a + b * c\n');
      expect(containsRule(ast, 'additive'), isTrue);
      expect(containsRule(ast, 'multiplicative'), isTrue);
    });

    test('colon binds looser than additive', () {
      // a:b+1 -> a:(b+1)
      final ast = parseScilab('r = a:b+1\n');
      expect(containsRule(ast, 'colon_expr'), isTrue);
      expect(containsRule(ast, 'additive'), isTrue);
    });

    test('comparison binds looser than colon', () {
      final ast = parseScilab('r = a:b == c:d\n');
      expect(containsRule(ast, 'comparison'), isTrue);
      expect(containsRule(ast, 'colon_expr'), isTrue);
    });

    test('bit and binds looser than comparison', () {
      final ast = parseScilab('r = a == b & c == d\n');
      expect(containsRule(ast, 'bit_and'), isTrue);
      expect(containsRule(ast, 'comparison'), isTrue);
    });

    test('bit or binds looser than bit and', () {
      final ast = parseScilab('r = a & b | c & d\n');
      expect(containsRule(ast, 'bit_or'), isTrue);
      expect(containsRule(ast, 'bit_and'), isTrue);
    });

    test('logical and binds looser than bit or', () {
      final ast = parseScilab('r = a | b && c | d\n');
      expect(containsRule(ast, 'logical_and'), isTrue);
      expect(containsRule(ast, 'bit_or'), isTrue);
    });

    test('logical or is loosest of all', () {
      final ast = parseScilab('r = a && b || c && d\n');
      expect(containsRule(ast, 'logical_or'), isTrue);
      expect(containsRule(ast, 'logical_and'), isTrue);
    });

    test('unary binds looser than power', () {
      // -x^2 -> -(x^2)
      final ast = parseScilab('r = -x^2\n');
      expect(containsRule(ast, 'unary'), isTrue);
      expect(containsRule(ast, 'power'), isTrue);
    });

    test('power is right associative by shape', () {
      expect(parses('r = 2^3^2\n'), isTrue);
      final ast = parseScilab('r = 2^3^2\n');
      expect(containsRule(ast, 'power'), isTrue);
    });

    test('postfix transpose binds tightest of the operators', () {
      final ast = parseScilab("r = A' * B\n");
      expect(containsRule(ast, 'postfix'), isTrue);
      expect(containsRule(ast, 'transpose_suffix'), isTrue);
    });

    test('grouping parens parse', () {
      expect(parses('r = (1 + 2) * 3\n'), isTrue);
      expect(
        containsRule(parseScilab('r = (1 + 2) * 3\n'), 'group'),
        isTrue,
      );
    });

    test('assignment is right associative and loosest', () {
      // `=` binds looser than everything in the expression cascade.
      final ast = parseScilab('x = a + b\n');
      expect(containsRule(ast, 'assignment'), isTrue);
      expect(containsRule(ast, 'additive'), isTrue);
    });

    test('dollar bare index', () {
      final ast = parseScilab('r = A(\$)\n');
      expect(containsRule(ast, 'primary'), isTrue);
    });

    test('dollar minus one composes with arithmetic', () {
      // A($-1) — $ must behave as an ordinary primary/atom so it can
      // be the left operand of `additive`'s MINUS.
      final ast = parseScilab('r = A(\$-1)\n');
      expect(containsRule(ast, 'additive'), isTrue);
    });

    test('bare dollar is a legal expression on its own', () {
      // Not just reachable inside an index — `$` is an ordinary
      // primary, so a bare `$` statement parses too.
      expect(parses('\$\n'), isTrue);
    });

    test('dollar composes with transpose', () {
      // Mirrors scilab-lexer's own
      // `last_index_dollar_is_a_value_before_transpose` lexer test —
      // `A($)'` must parse as an index followed by a transpose.
      expect(parses("r = A(\$)'\n"), isTrue);
    });

    test('percent const used as a primary', () {
      final ast = parseScilab('r = %pi * 2\n');
      expect(containsRule(ast, 'primary'), isTrue);
      expect(containsRule(ast, 'multiplicative'), isTrue);
    });

    test('every percent constant parses as a bare expression', () {
      for (final name in [
        '%pi',
        '%e',
        '%i',
        '%inf',
        '%nan',
        '%eps',
        '%t',
        '%f'
      ]) {
        expect(parses('$name\n'), isTrue, reason: '$name should parse');
      }
    });

    test('both not equal spellings reach the comparison tier', () {
      final tildeEq = parseScilab('r = a ~= b\n');
      final angleEq = parseScilab('r = a <> b\n');
      expect(containsRule(tildeEq, 'comparison'), isTrue);
      expect(containsRule(angleEq, 'comparison'), isTrue);
    });

    test('all comparison operators parse', () {
      for (final op in ['==', '~=', '<>', '<', '>', '<=', '>=']) {
        final src = 'r = a $op b\n';
        expect(parses(src), isTrue, reason: '`$src` should parse');
      }
    });

    test('matrix literal rows and columns', () {
      final ast = parseScilab('A = [1 2; 3 4]\n');
      expect(containsRule(ast, 'matrix_literal'), isTrue);
      expect(containsRule(ast, 'matrix_rows'), isTrue);
    });

    test('matrix literal with explicit commas', () {
      expect(parses('A = [1, 2, 3]\n'), isTrue);
    });

    test('cell literal parses', () {
      final ast = parseScilab('c = {1, 2, 3}\n');
      expect(containsRule(ast, 'cell_literal'), isTrue);
    });

    test('range two and three argument forms', () {
      expect(parses('r = 1:10\n'), isTrue);
      expect(parses('r = 1:2:10\n'), isTrue);
    });

    test('whole dimension colon in index', () {
      expect(parses('r = A(:, 2)\n'), isTrue);
    });

    test('elementwise operators parse', () {
      expect(parses('r = A .* B ./ C .^ D .\\ E\n'), isTrue);
      expect(parses("r = A.'\n"), isTrue);
    });

    test('syntax error is reported', () {
      expect(tryParseScilab('r = 1 +\n'), isNull);
      expect(tryParseScilab('r = (1 + 2\n'), isNull);
      expect(() => parseScilab('r = 1 +\n'), throwsA(isA<GrammarParseError>()));
    });
  });

  group('depth guard (mirrors the reference suite)', () {
    test('deeply nested input errors for every shape', () {
      // 5000 levels (2000 for the verbose `if` shape) — far past
      // maxRuleDepth — must produce a recoverable error, not
      // overflow the stack, for all seven shapes.
      for (final src in [
        nestedParenSource(5000),
        powerChainSource(5000),
        nestedIfSource(2000),
        nestedMatrixSource(5000),
        assignmentChainSource(5000),
        nestedCallSource(5000),
        unaryPrefixChainSource(5000),
      ]) {
        expect(() => parseScilab(src), throwsA(isA<GrammarParseError>()));
        expect(tryParseScilab(src), isNull);
      }
    });

    test('cap trips before overflow for every shape', () {
      // The Dart equivalent of the reference's default-stack-thread
      // test: far-too-deep input surfaces a catchable engine error
      // with no stack exhaustion on the ordinary event loop, and the
      // isolate stays healthy afterwards.
      for (final src in [
        nestedParenSource(5000),
        powerChainSource(5000),
        nestedIfSource(2000),
        nestedMatrixSource(5000),
        assignmentChainSource(5000),
        nestedCallSource(5000),
        unaryPrefixChainSource(5000),
      ]) {
        try {
          parseScilab(src);
          fail('must not parse');
        } on GrammarParseError catch (e) {
          expect(e.message, isNotEmpty);
        }
      }
      expect(parseScilab('x = 5\n').ruleName, equals('program'));
    });

    test('reasonable nesting stays under the cap for every shape', () {
      expect(tryParseScilab(nestedParenSource(3)) != null, isTrue);
      expect(tryParseScilab(powerChainSource(5)) != null, isTrue);
      expect(tryParseScilab(nestedIfSource(3)) != null, isTrue);
      expect(tryParseScilab(nestedMatrixSource(3)) != null, isTrue);
      expect(tryParseScilab(assignmentChainSource(5)) != null, isTrue);
      expect(tryParseScilab(nestedCallSource(3)) != null, isTrue);
      expect(tryParseScilab(unaryPrefixChainSource(5)) != null, isTrue);
    });

    test('headroom boundary for every shape', () {
      // Re-measured on this engine via scratch binary-search
      // probes, all identical to the reference: parens 7/8, power
      // 53/54, nested `if` 27/28, matrix 6/7, chained assignment
      // 108/109, nested calls 6/7, unary chain 107/108.
      expect(tryParseScilab(nestedParenSource(7)) != null, isTrue);
      expect(tryParseScilab(nestedParenSource(8)), isNull);

      expect(tryParseScilab(powerChainSource(53)) != null, isTrue);
      expect(tryParseScilab(powerChainSource(54)), isNull);

      expect(tryParseScilab(nestedIfSource(27)) != null, isTrue);
      expect(tryParseScilab(nestedIfSource(28)), isNull);

      expect(tryParseScilab(nestedMatrixSource(6)) != null, isTrue);
      expect(tryParseScilab(nestedMatrixSource(7)), isNull);

      expect(tryParseScilab(assignmentChainSource(108)) != null, isTrue);
      expect(tryParseScilab(assignmentChainSource(109)), isNull);

      expect(tryParseScilab(nestedCallSource(6)) != null, isTrue);
      expect(tryParseScilab(nestedCallSource(7)), isNull);

      expect(tryParseScilab(unaryPrefixChainSource(107)) != null, isTrue);
      expect(tryParseScilab(unaryPrefixChainSource(108)), isNull);
    });
  });

  group('twins and extras', () {
    test('factory returns a wired parser', () {
      expect(
        createScilabParser('x = 5\n').parse().ruleName,
        equals('program'),
      );
    });

    test('generic begin end block as a statement', () {
      // Lane extra (no reference counterpart): a bare BEGIN/END
      // block outside any loop or conditional.
      expect(parses('BEGIN\n x = 1\n y = 2\nEND\n'), isTrue);
    });
  });
}
