/// Port of the reference `rust/dartmouth-basic-parser` unit suite
/// (all 67 tests, with all three recursion-shape boundaries
/// re-measured on this engine: parens 22/23, power 111/112,
/// array-index 18/19 — identical to the reference) plus
/// nullable-twin tests.
library;

import 'package:coding_adventures_dartmouth_basic_parser/dartmouth_basic_parser.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

/// All Dartmouth BASIC programs parse to a root node with rule_name
/// "program", since that is the start symbol of the grammar.
void assertProgramRoot(ASTNode ast) {
  expect(ast.ruleName, equals('program'),
      reason: "Expected root rule 'program', got '${ast.ruleName}'");
}

/// Recursively search the AST for a node with the given rule name.
/// Returns true if found anywhere in the tree.
///
/// This is the primary inspection tool for these tests. Rather than
/// checking the exact tree structure (which may vary with grammar
/// changes), we verify that expected rule nodes are present in the
/// tree.
bool findRule(ASTNode node, String targetRule) {
  if (node.ruleName == targetRule) return true;
  for (final child in node.children) {
    if (child is ASTNode && findRule(child, targetRule)) return true;
  }
  return false;
}

/// Count how many nodes with the given rule name exist in the tree.
int countRule(ASTNode node, String targetRule) {
  var count = node.ruleName == targetRule ? 1 : 0;
  for (final child in node.children) {
    if (child is ASTNode) count += countRule(child, targetRule);
  }
  return count;
}

String nestedParenSource(int n) => '10 LET X = ${'(' * n}1${')' * n}\n';
String nestedPowerSource(int n) => '10 LET X = ${'2^' * n}2\n';
String nestedIndexSource(int n) => '10 LET X = ${'A(' * n}1${')' * n}\n';

void main() {
  group('reference suite', () {
    test('let scalar', () {
      final ast = parseDartmouthBasic('10 LET X = 5\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'let_stmt'), isTrue,
          reason: 'Expected let_stmt node');
      expect(findRule(ast, 'variable'), isTrue,
          reason: 'Expected variable node');
      expect(findRule(ast, 'expr'), isTrue, reason: 'Expected expr node');
    });

    test('let array element', () {
      // Assigning to an array element: LET A(3) = X + 1
      // The variable rule handles both scalar (NAME) and array
      // (NAME(expr)) forms.
      final ast = parseDartmouthBasic('10 LET A(3) = X + 1\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'let_stmt'), isTrue,
          reason: 'Expected let_stmt node');
      expect(findRule(ast, 'variable'), isTrue,
          reason: 'Expected variable node');
    });

    test('let string variable', () {
      final ast = parseDartmouthBasic('10 LET A\$ = "HI"\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'let_stmt'), isTrue,
          reason: 'Expected let_stmt node');
      expect(findRule(ast, 'variable'), isTrue,
          reason: 'Expected variable node');
      expect(findRule(ast, 'primary'), isTrue,
          reason: 'Expected string primary node');
    });

    test('print bare', () {
      // "10 PRINT\n" — just a blank line output
      final ast = parseDartmouthBasic('10 PRINT\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'print_stmt'), isTrue,
          reason: 'Expected print_stmt node');
    });

    test('print expression', () {
      // "10 PRINT X + 1\n" — print an arithmetic expression
      final ast = parseDartmouthBasic('10 PRINT X + 1\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'print_stmt'), isTrue,
          reason: 'Expected print_stmt node');
      expect(findRule(ast, 'print_list'), isTrue,
          reason: 'Expected print_list node');
    });

    test('print string', () {
      // "10 PRINT \"HELLO\"\n" — print a string literal
      final ast = parseDartmouthBasic('10 PRINT "HELLO"\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'print_stmt'), isTrue,
          reason: 'Expected print_stmt node');
      expect(findRule(ast, 'print_list'), isTrue,
          reason: 'Expected print_list node');
    });

    test('print string variable', () {
      final ast = parseDartmouthBasic('10 PRINT A\$\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'print_stmt'), isTrue,
          reason: 'Expected print_stmt node');
      expect(findRule(ast, 'variable'), isTrue,
          reason: 'Expected variable node');
    });

    test('print comma separator', () {
      // "10 PRINT X, Y\n" — comma advances to the next print zone
      // (every 15 chars)
      final ast = parseDartmouthBasic('10 PRINT X, Y\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'print_stmt'), isTrue,
          reason: 'Expected print_stmt node');
      expect(findRule(ast, 'print_sep'), isTrue,
          reason: 'Expected print_sep node');
    });

    test('print semicolon separator', () {
      // "10 PRINT X; Y\n" — semicolon: print items immediately
      // adjacent
      final ast = parseDartmouthBasic('10 PRINT X; Y\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'print_stmt'), isTrue,
          reason: 'Expected print_stmt node');
      expect(findRule(ast, 'print_sep'), isTrue,
          reason: 'Expected print_sep node');
    });

    test('input single', () {
      // "10 INPUT X\n" — read a single value
      final ast = parseDartmouthBasic('10 INPUT X\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'input_stmt'), isTrue,
          reason: 'Expected input_stmt node');
      expect(findRule(ast, 'variable'), isTrue,
          reason: 'Expected variable node');
    });

    test('input multiple', () {
      // "10 INPUT A, B, C\n" — read three values in one INPUT
      // statement
      final ast = parseDartmouthBasic('10 INPUT A, B, C\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'input_stmt'), isTrue,
          reason: 'Expected input_stmt node');
    });

    test('if eq', () {
      final ast = parseDartmouthBasic('10 IF X = 5 THEN 100\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'if_stmt'), isTrue, reason: 'Expected if_stmt node');
      expect(findRule(ast, 'relop'), isTrue, reason: 'Expected relop node');
    });

    test('if lt', () {
      final ast = parseDartmouthBasic('10 IF X < 5 THEN 100\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'if_stmt'), isTrue, reason: 'Expected if_stmt node');
      expect(findRule(ast, 'relop'), isTrue, reason: 'Expected relop node');
    });

    test('if gt', () {
      final ast = parseDartmouthBasic('10 IF X > 5 THEN 100\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'if_stmt'), isTrue, reason: 'Expected if_stmt node');
    });

    test('if le', () {
      final ast = parseDartmouthBasic('10 IF X <= 5 THEN 100\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'if_stmt'), isTrue, reason: 'Expected if_stmt node');
    });

    test('if ge', () {
      final ast = parseDartmouthBasic('10 IF X >= 5 THEN 100\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'if_stmt'), isTrue, reason: 'Expected if_stmt node');
    });

    test('if ne', () {
      // <> is the "not equal" operator in BASIC (unlike C's !=)
      final ast = parseDartmouthBasic('10 IF X <> 5 THEN 100\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'if_stmt'), isTrue, reason: 'Expected if_stmt node');
    });

    test('goto', () {
      final ast = parseDartmouthBasic('10 GOTO 50\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'goto_stmt'), isTrue,
          reason: 'Expected goto_stmt node');
    });

    test('gosub', () {
      final ast = parseDartmouthBasic('10 GOSUB 200\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'gosub_stmt'), isTrue,
          reason: 'Expected gosub_stmt node');
    });

    test('return', () {
      final ast = parseDartmouthBasic('200 RETURN\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'return_stmt'), isTrue,
          reason: 'Expected return_stmt node');
    });

    test('for without step', () {
      final ast = parseDartmouthBasic('10 FOR I = 1 TO 10\n20 NEXT I\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'for_stmt'), isTrue,
          reason: 'Expected for_stmt node');
      expect(findRule(ast, 'next_stmt'), isTrue,
          reason: 'Expected next_stmt node');
    });

    test('for with step', () {
      // STEP -1 is the classic countdown loop. The STEP value can be
      // any expression, including negative numbers.
      final ast =
          parseDartmouthBasic('10 FOR I = 10 TO 1 STEP -1\n20 NEXT I\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'for_stmt'), isTrue,
          reason: 'Expected for_stmt node');
      expect(findRule(ast, 'next_stmt'), isTrue,
          reason: 'Expected next_stmt node');
    });

    test('end', () {
      final ast = parseDartmouthBasic('999 END\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'end_stmt'), isTrue,
          reason: 'Expected end_stmt node');
    });

    test('stop', () {
      final ast = parseDartmouthBasic('500 STOP\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'stop_stmt'), isTrue,
          reason: 'Expected stop_stmt node');
    });

    test('rem', () {
      final ast = parseDartmouthBasic('10 REM THIS IS A COMMENT\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'rem_stmt'), isTrue,
          reason: 'Expected rem_stmt node');
    });

    test('read single', () {
      final ast = parseDartmouthBasic('10 READ X\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'read_stmt'), isTrue,
          reason: 'Expected read_stmt node');
    });

    test('read multiple', () {
      final ast = parseDartmouthBasic('10 READ A, B, C\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'read_stmt'), isTrue,
          reason: 'Expected read_stmt node');
    });

    test('data', () {
      final ast = parseDartmouthBasic('10 DATA 1, 2, 3\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'data_stmt'), isTrue,
          reason: 'Expected data_stmt node');
    });

    test('mixed numeric and string data', () {
      final ast = parseDartmouthBasic('10 DATA 1, "HELLO", 2, "WORLD"\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'data_stmt'), isTrue,
          reason: 'Expected data_stmt node');
    });

    test('restore', () {
      final ast = parseDartmouthBasic('10 RESTORE\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'restore_stmt'), isTrue,
          reason: 'Expected restore_stmt node');
    });

    test('dim single', () {
      final ast = parseDartmouthBasic('10 DIM A(100)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'dim_stmt'), isTrue,
          reason: 'Expected dim_stmt node');
      expect(findRule(ast, 'dim_decl'), isTrue,
          reason: 'Expected dim_decl node');
    });

    test('dim multiple', () {
      final ast = parseDartmouthBasic('10 DIM A(10), B(20), C(5)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'dim_stmt'), isTrue,
          reason: 'Expected dim_stmt node');
      // Three dim_decls: A(10), B(20), C(5)
      final count = countRule(ast, 'dim_decl');
      expect(count, greaterThanOrEqualTo(3),
          reason: 'Expected at least 3 dim_decl nodes, got $count');
    });

    test('def', () {
      final ast = parseDartmouthBasic('10 DEF FNA(X) = X * X\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'def_stmt'), isTrue,
          reason: 'Expected def_stmt node');
      expect(findRule(ast, 'expr'), isTrue, reason: 'Expected expr node');
    });

    test('expr addition', () {
      final ast = parseDartmouthBasic('10 LET X = A + B\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'expr'), isTrue, reason: 'Expected expr node');
    });

    test('expr subtraction', () {
      final ast = parseDartmouthBasic('10 LET X = A - B\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'expr'), isTrue, reason: 'Expected expr node');
    });

    test('expr multiplication', () {
      final ast = parseDartmouthBasic('10 LET X = A * B\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'term'), isTrue, reason: 'Expected term node');
    });

    test('expr division', () {
      final ast = parseDartmouthBasic('10 LET X = A / B\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'term'), isTrue, reason: 'Expected term node');
    });

    test('expr exponentiation', () {
      // ^ is right-associative: 2^3^2 = 2^(3^2) = 512
      final ast = parseDartmouthBasic('10 LET X = 2 ^ 3 ^ 2\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'power'), isTrue, reason: 'Expected power node');
    });

    test('expr unary minus', () {
      // Unary minus: -X, -3.14, -(X + 1)
      final ast = parseDartmouthBasic('10 LET X = -Y\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'unary'), isTrue, reason: 'Expected unary node');
    });

    test('expr parentheses', () {
      // Parentheses override precedence. (A + B) * C is different
      // from A + B * C.
      final ast = parseDartmouthBasic('10 LET X = (A + B) * C\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('expr string literal primary', () {
      final ast = parseDartmouthBasic('10 LET A\$ = "HI"\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('builtin sin', () {
      final ast = parseDartmouthBasic('10 LET X = SIN(3.14159)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('builtin cos', () {
      final ast = parseDartmouthBasic('10 LET X = COS(0)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('builtin tan', () {
      final ast = parseDartmouthBasic('10 LET X = TAN(X)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('builtin atn', () {
      // ATN is arctangent. ATN(1)*4 ≈ π
      final ast = parseDartmouthBasic('10 LET X = ATN(1)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('builtin exp', () {
      // EXP(X) = e^X. EXP(1) ≈ 2.71828
      final ast = parseDartmouthBasic('10 LET X = EXP(1)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('builtin log', () {
      // LOG is natural logarithm (base e), not base 10.
      final ast = parseDartmouthBasic('10 LET X = LOG(2.71828)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('builtin abs', () {
      final ast = parseDartmouthBasic('10 LET X = ABS(Y - 5)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('builtin sqr', () {
      // SQR (square root) — equivalent to X^0.5
      final ast = parseDartmouthBasic('10 LET X = SQR(2)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('builtin int', () {
      // INT truncates toward negative infinity (not toward zero).
      final ast = parseDartmouthBasic('10 LET X = INT(Y)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('builtin rnd', () {
      // RND(X) returns a random number between 0 and 1.
      final ast = parseDartmouthBasic('10 LET X = RND(1)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('builtin sgn', () {
      // SGN returns -1, 0, or +1 depending on the sign of its
      // argument.
      final ast = parseDartmouthBasic('10 LET X = SGN(Y)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('user fn fna', () {
      final ast =
          parseDartmouthBasic('10 DEF FNA(X) = X * X\n20 LET Y = FNA(5)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'def_stmt'), isTrue,
          reason: 'Expected def_stmt node');
      expect(findRule(ast, 'primary'), isTrue, reason: 'Expected primary node');
    });

    test('user fn fnz', () {
      final ast = parseDartmouthBasic(
          '10 DEF FNZ(T) = SIN(T) / COS(T)\n20 LET X = FNZ(1)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'def_stmt'), isTrue,
          reason: 'Expected def_stmt node');
    });

    test('array subscript expr', () {
      final ast = parseDartmouthBasic('10 LET X = A(I)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'variable'), isTrue,
          reason: 'Expected variable node');
    });

    test('array subscript expr complex', () {
      // Array indices can be expressions: A(I+1)
      final ast = parseDartmouthBasic('10 LET X = A(I + 1)\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'variable'), isTrue,
          reason: 'Expected variable node');
    });

    test('hello world', () {
      // The quintessential first BASIC program.
      final ast = parseDartmouthBasic('10 PRINT "HELLO, WORLD"\n20 END\n');
      assertProgramRoot(ast);
      final lineCount = countRule(ast, 'line');
      expect(lineCount, greaterThanOrEqualTo(2),
          reason: 'Expected at least 2 line nodes, got $lineCount');
    });

    test('counting loop', () {
      // A simple counting loop: print numbers 1 through 10.
      final ast = parseDartmouthBasic(
          '10 FOR I = 1 TO 10\n20 PRINT I\n30 NEXT I\n40 END\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'for_stmt'), isTrue, reason: 'Expected for_stmt');
      expect(findRule(ast, 'next_stmt'), isTrue, reason: 'Expected next_stmt');
      expect(findRule(ast, 'print_stmt'), isTrue,
          reason: 'Expected print_stmt');
      expect(findRule(ast, 'end_stmt'), isTrue, reason: 'Expected end_stmt');
    });

    test('conditional program', () {
      // A program that uses IF-THEN and GOTO to implement a bounded
      // loop.
      final ast = parseDartmouthBasic(
          '10 LET I = 1\n20 IF I > 10 THEN 60\n30 PRINT I\n40 LET I = I + 1\n50 GOTO 20\n60 END\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'if_stmt'), isTrue, reason: 'Expected if_stmt');
      expect(findRule(ast, 'goto_stmt'), isTrue, reason: 'Expected goto_stmt');
    });

    test('subroutine program', () {
      // A program that uses GOSUB/RETURN to implement a subroutine.
      final ast = parseDartmouthBasic(
          '10 GOSUB 100\n20 GOSUB 100\n30 END\n100 PRINT "SUBROUTINE"\n110 RETURN\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'gosub_stmt'), isTrue,
          reason: 'Expected gosub_stmt');
      expect(findRule(ast, 'return_stmt'), isTrue,
          reason: 'Expected return_stmt');
    });

    test('bare line number', () {
      // A bare line number with no statement is valid BASIC.
      final ast = parseDartmouthBasic('10\n');
      assertProgramRoot(ast);
      final lineCount = countRule(ast, 'line');
      expect(lineCount, equals(1), reason: 'Expected exactly 1 line node');
    });

    test('create parser', () {
      // The `createDartmouthBasicParser` factory returns a working
      // GrammarParser that can successfully parse BASIC programs.
      final ast = createDartmouthBasicParser('10 LET X = 5\n').parse();
      expect(ast.ruleName, equals('program'));
    });

    test('read data program', () {
      // A program that reads from a DATA pool.
      final ast =
          parseDartmouthBasic('10 READ X\n20 PRINT X\n30 DATA 42\n40 END\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'read_stmt'), isTrue, reason: 'Expected read_stmt');
      expect(findRule(ast, 'data_stmt'), isTrue, reason: 'Expected data_stmt');
    });

    test('complex expression', () {
      // Test that operator precedence cascading works correctly:
      // 2 + 3 * 4 ^ 2 should parse as 2 + (3 * (4 ^ 2)) = 50
      final ast = parseDartmouthBasic('10 LET X = 2 + 3 * 4 ^ 2\n');
      assertProgramRoot(ast);
      expect(findRule(ast, 'expr'), isTrue, reason: 'Expected expr');
      expect(findRule(ast, 'term'), isTrue, reason: 'Expected term');
      expect(findRule(ast, 'power'), isTrue, reason: 'Expected power');
    });
  });

  group('depth guard (mirrors the reference suite)', () {
    test('deeply nested parens return error not overflow', () {
      expect(() => parseDartmouthBasic(nestedParenSource(5000)),
          throwsA(isA<GrammarParseError>()));
      expect(tryParseDartmouthBasic(nestedParenSource(5000)), isNull);
    });

    test('huge power chain returns error not overflow', () {
      expect(() => parseDartmouthBasic(nestedPowerSource(5000)),
          throwsA(isA<GrammarParseError>()));
      expect(tryParseDartmouthBasic(nestedPowerSource(5000)), isNull);
    });

    test('huge index nesting returns error not overflow', () {
      expect(() => parseDartmouthBasic(nestedIndexSource(5000)),
          throwsA(isA<GrammarParseError>()));
      expect(tryParseDartmouthBasic(nestedIndexSource(5000)), isNull);
    });

    test('paren nesting up to cap still parses', () {
      expect(tryParseDartmouthBasic(nestedParenSource(22)) != null, isTrue,
          reason: '22 levels must stay under the cap');
      expect(tryParseDartmouthBasic(nestedParenSource(23)), isNull,
          reason: 'one nesting level past the cap\'s measured limit must fail');
    });

    test('power chain up to cap still parses', () {
      expect(tryParseDartmouthBasic(nestedPowerSource(111)) != null, isTrue,
          reason: '111 links must stay under the cap');
      expect(tryParseDartmouthBasic(nestedPowerSource(112)), isNull,
          reason: 'one link past the cap\'s measured limit must fail');
    });

    test('index nesting up to cap still parses', () {
      expect(tryParseDartmouthBasic(nestedIndexSource(18)) != null, isTrue,
          reason: '18 levels must stay under the cap');
      expect(tryParseDartmouthBasic(nestedIndexSource(19)), isNull,
          reason: 'one nesting level past the cap\'s measured limit must fail');
    });

    test('paren cap trips before overflow on the isolate', () {
      // The Dart equivalent of the reference's default-stack-thread
      // test: far-too-deep input surfaces a catchable engine error
      // with no stack exhaustion on the ordinary event loop, and the
      // isolate stays healthy afterwards.
      try {
        parseDartmouthBasic(nestedParenSource(5000));
        fail('must not parse');
      } on GrammarParseError catch (e) {
        expect(e.message, isNotEmpty);
      }
      expect(parseDartmouthBasic('10 LET X = 5\n').ruleName, equals('program'));
    });

    test('power cap trips before overflow on the isolate', () {
      try {
        parseDartmouthBasic(nestedPowerSource(5000));
        fail('must not parse');
      } on GrammarParseError catch (e) {
        expect(e.message, isNotEmpty);
      }
    });

    test('index cap trips before overflow on the isolate', () {
      try {
        parseDartmouthBasic(nestedIndexSource(5000));
        fail('must not parse');
      } on GrammarParseError catch (e) {
        expect(e.message, isNotEmpty);
      }
    });
  });

  group('twins', () {
    test('nullable twin null-agrees with the throwing API', () {
      expect(tryParseDartmouthBasic('10 LET X = 5\n') != null, isTrue);
      expect(tryParseDartmouthBasic('10 LET X = \n'), isNull);
    });
  });
}
