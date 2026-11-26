/// Port of the reference `rust/flow-matic-parser` unit suite (all
/// 11 tests; this grammar has no recursive shape, so there is no
/// depth boundary to re-measure — breadth costs no rule-frame depth)
/// plus nullable-twin tests.
library;

import 'package:coding_adventures_flow_matic_parser/flow_matic_parser.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

/// Does the tree contain a node with this `rule_name` anywhere?
bool hasRule(ASTNode node, String target) {
  if (node.ruleName == target) return true;
  return node.children.any((c) => c is ASTNode && hasRule(c, target));
}

/// How many nodes with this `rule_name` does the tree contain?
int countRule(ASTNode node, String target) {
  var here = node.ruleName == target ? 1 : 0;
  for (final c in node.children) {
    if (c is ASTNode) here += countRule(c, target);
  }
  return here;
}

void main() {
  group('reference suite', () {
    test('single statement program', () {
      final ast = parseFlowMatic('(2) TRANSFER A TO D .');
      expect(ast.ruleName, equals('program'));
      expect(countRule(ast, 'statement'), equals(1));
      expect(hasRule(ast, 'transfer_clause'), isTrue);
    });

    test('file description operation', () {
      // The full operation (0): INPUT/OUTPUT file pairs plus HSP,
      // three clauses separated by `;` under one statement.
      final ast = parseFlowMatic('(0) INPUT INVENTORY FILE-A PRICE FILE-B ; '
          'OUTPUT PRICED-INV FILE-C UNPRICED-INV FILE-D ; HSP D .');
      expect(hasRule(ast, 'input_clause'), isTrue);
      expect(hasRule(ast, 'output_clause'), isTrue);
      expect(hasRule(ast, 'hsp_clause'), isTrue);
      // Two file pairs on INPUT, two on OUTPUT.
      expect(countRule(ast, 'file_pair'), equals(4));
    });

    test('compare and three way branch', () {
      // COMPARE with qualified fields, then three branch clauses
      // (`IF GREATER`, `IF EQUAL`, `OTHERWISE`) — all one statement,
      // `;`-separated.
      final ast =
          parseFlowMatic('(1) COMPARE PRODUCT-NO (A) WITH PRODUCT-NO (B) ; '
              'IF GREATER GO TO OPERATION 10 ; '
              'IF EQUAL GO TO OPERATION 5 ; '
              'OTHERWISE GO TO OPERATION 2 .');
      expect(countRule(ast, 'statement'), equals(1),
          reason: 'all one operation');
      expect(hasRule(ast, 'compare_clause'), isTrue);
      // Two qualified fields in the COMPARE.
      expect(countRule(ast, 'field'), equals(2));
      // Two IF clauses + one OTHERWISE.
      expect(countRule(ast, 'if_clause'), equals(2));
      expect(countRule(ast, 'otherwise_clause'), equals(1));
    });

    test('read item then end of data branch', () {
      // The `END OF DATA` condition (operation 8's end-of-file test)
      // parses as a sibling clause after `READ-ITEM A ;`.
      final ast = parseFlowMatic(
          '(8) READ-ITEM A ; IF END OF DATA GO TO OPERATION 14 .');
      expect(hasRule(ast, 'read_item_clause'), isTrue);
      expect(hasRule(ast, 'if_clause'), isTrue);
      expect(hasRule(ast, 'condition'), isTrue);
    });

    test('move and jump', () {
      // MOVE operates on qualified fields; JUMP takes an OPERATION
      // target.
      final ast = parseFlowMatic(
          '(6) MOVE UNIT-PRICE (B) TO UNIT-PRICE (C) . (4) JUMP TO OPERATION 8 .');
      expect(hasRule(ast, 'move_clause'), isTrue);
      expect(hasRule(ast, 'jump_clause'), isTrue);
      expect(countRule(ast, 'target'), equals(1));
    });

    test('closeout semicolon separates file names', () {
      // `CLOSE-OUT FILES C ; D` — the `;` separates file names
      // *inside* the clause. PEG greediness keeps both names under
      // one `closeout_clause`, so the statement has exactly one
      // clause, not two.
      final ast = parseFlowMatic('(16) CLOSE-OUT FILES C ; D .');
      expect(countRule(ast, 'statement'), equals(1));
      expect(countRule(ast, 'closeout_clause'), equals(1));
      // Crucially, the inner `; D` did NOT spawn a second clause of
      // some other kind — no stray if/transfer/etc. Only the one
      // closeout clause exists.
      expect(hasRule(ast, 'if_clause'), isFalse);
    });

    test('test against sentinel', () {
      // `TEST … AGAINST ZZZ…` against the all-Z high-values
      // sentinel (a NAME).
      final ast =
          parseFlowMatic('(14) TEST PRODUCT-NO (B) AGAINST ZZZZZZZZZZZZ .');
      expect(hasRule(ast, 'test_clause'), isTrue);
    });

    test('full canonical program', () {
      // The complete canonical inventory-pricing program — every
      // operation `(0)`–`(17)` plus the trailing `(END)` marker —
      // parses end to end.
      const src =
          '(0)  INPUT INVENTORY FILE-A PRICE FILE-B ; OUTPUT PRICED-INV FILE-C\n'
          '       UNPRICED-INV FILE-D ; HSP D .\n'
          '(1)  COMPARE PRODUCT-NO (A) WITH PRODUCT-NO (B) ;\n'
          '       IF GREATER GO TO OPERATION 10 ;\n'
          '       IF EQUAL GO TO OPERATION 5 ;\n'
          '       OTHERWISE GO TO OPERATION 2 .\n'
          '(2)  TRANSFER A TO D .\n'
          '(3)  WRITE-ITEM D .\n'
          '(4)  JUMP TO OPERATION 8 .\n'
          '(5)  TRANSFER A TO C .\n'
          '(6)  MOVE UNIT-PRICE (B) TO UNIT-PRICE (C) .\n'
          '(7)  WRITE-ITEM C .\n'
          '(8)  READ-ITEM A ; IF END OF DATA GO TO OPERATION 14 .\n'
          '(9)  JUMP TO OPERATION 1 .\n'
          '(10) TRANSFER B TO D .\n'
          '(11) WRITE-ITEM D .\n'
          '(12) READ-ITEM B ; IF END OF DATA GO TO OPERATION 12 .\n'
          '(13) JUMP TO OPERATION 1 .\n'
          '(14) TEST PRODUCT-NO (B) AGAINST ZZZZZZZZZZZZ ;\n'
          '       IF EQUAL GO TO OPERATION 16 ; OTHERWISE GO TO OPERATION 15 .\n'
          '(15) REWIND B .\n'
          '(16) CLOSE-OUT FILES C ; D .\n'
          '(17) STOP . (END)';
      final ast = parseFlowMatic(src);
      expect(ast.ruleName, equals('program'));
      // 18 operations, (0) through (17).
      expect(countRule(ast, 'statement'), equals(18));
      // The trailing (END) marker parsed.
      expect(hasRule(ast, 'program_end'), isTrue);
      // Spot-check a representative clause of each major kind is present.
      for (final rule in [
        'input_clause',
        'output_clause',
        'hsp_clause',
        'compare_clause',
        'if_clause',
        'otherwise_clause',
        'transfer_clause',
        'move_clause',
        'jump_clause',
        'read_item_clause',
        'write_item_clause',
        'test_clause',
        'rewind_clause',
        'closeout_clause',
        'stop_clause',
      ]) {
        expect(hasRule(ast, rule), isTrue,
            reason: 'missing $rule in full program');
      }
    });

    test('missing period is parse error', () {
      // A missing terminating period is a parse error (not a panic
      // via `try_`).
      expect(tryParseFlowMatic('(2) TRANSFER A TO D'), isNull);
      expect(() => parseFlowMatic('(2) TRANSFER A TO D'),
          throwsA(isA<GrammarParseError>()));
    });

    test('lexical error is reported', () {
      // A lexical error (stray `@`) surfaces as a failure through
      // the fully-fallible path, not a panic.
      expect(tryParseFlowMatic('(0) @ .'), isNull);
      try {
        parseFlowMatic('(0) @ .');
        fail('must not parse');
      } on LexerError catch (e) {
        expect(e.errorId, equals('lexical-error'));
      }
    });

    test('many flat statements still parse under the default cap', () {
      // `MAX_RULE_DEPTH` (the generic default, kept for
      // defense-in-depth — this grammar has no real recursive shape
      // to calibrate against) must not reject a legitimate program
      // with many flat, non-nested numbered statements.
      // `{statement}` loops rather than recurses, so breadth costs
      // no extra rule-frame depth regardless of count.
      final buf = StringBuffer();
      for (var i = 0; i < 200; i++) {
        buf.write('($i) STOP .\n');
      }
      final ast = parseFlowMatic(buf.toString());
      expect(countRule(ast, 'statement'), equals(200));
      expect(hasRule(ast, 'stop_clause'), isTrue);
    });
  });

  group('twins', () {
    test('empty program parses to zero statements', () {
      final ast = parseFlowMatic('');
      expect(ast.ruleName, equals('program'));
      expect(countRule(ast, 'statement'), equals(0));
    });

    test('factory returns a wired parser', () {
      expect(
        createFlowMaticParser('(2) TRANSFER A TO D .').parse().ruleName,
        equals('program'),
      );
    });
  });
}
