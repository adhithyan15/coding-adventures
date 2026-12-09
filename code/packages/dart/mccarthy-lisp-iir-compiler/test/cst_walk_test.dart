/// Mirrors of the reference `cst_walk` integration tests: the
/// compiler walks the parse tree (LANG84 decision 6) — a source
/// check, the `compileAst` entry point, and CST edge cases run end
/// to end.
library;

import 'dart:io';

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_mccarthy_lisp_iir_compiler/mccarthy_lisp_iir_compiler.dart';
import 'package:coding_adventures_mccarthy_lisp_parser/mccarthy_lisp_parser.dart';
import 'package:coding_adventures_mccarthy_lisp_vm/mccarthy_lisp_vm.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

// ============================================================
// 1. Source check: no typed lift on the IIR path
// ============================================================

/// The compiler's own source, read off disk. Resolved from the
/// current working directory (`dart test` runs with the package
/// root as CWD), walking up to the nearest `pubspec.yaml`.
String libSource() {
  var dir = Directory.current;
  while (!File('${dir.path}/pubspec.yaml').existsSync()) {
    final parent = dir.parent;
    if (parent.path == dir.path) {
      break;
    }
    dir = parent;
  }
  return File('${dir.path}/lib/src/compiler.dart').readAsStringSync();
}

/// The *code* lines: everything outside `//` comments (doc
/// comments included). Comments may talk about the old typed-AST
/// pipeline; only code matters here.
List<String> codeLines() {
  return libSource()
      .split('\n')
      .map((l) {
        final i = l.indexOf('//');
        return i < 0 ? l : l.substring(0, i);
      })
      .where((l) => l.trim().isNotEmpty)
      .toList();
}

// ============================================================
// 2. compileAst — the CST entry point
// ============================================================

/// Wrap `inner` (a `sexpr`) in `levels` more `quoted` layers by
/// hand, reusing a real `quoted` node's shape as the template — so
/// no token has to be fabricated. Nodes are rebuilt (the tree is
/// immutable) rather than mutated.
ASTNode handBuiltQuoteChain(int levels) {
  final template = parseMcCarthyToCst("'A");
  final outer = template.children[0] as ASTNode;
  final quoted = outer.children[0] as ASTNode;
  final quoteTok = quoted.children[0] as Token;
  ASTNode node = outer;
  for (var i = 0; i < levels; i++) {
    final wrapper = ASTNode(ruleName: 'quoted', children: [quoteTok, node]);
    node = ASTNode(ruleName: 'sexpr', children: [wrapper]);
  }
  return ASTNode(ruleName: 'program', children: [node]);
}

/// Rebuild [node], replacing the text of the first SYMBOL token
/// found depth-first with [text]. Returns null if there is none.
ASTNode? renameFirstSymbol(ASTNode node, String text) {
  var done = false;
  ASTNode rebuild(ASTNode n) {
    final kids = <Object>[];
    for (final child in n.children) {
      if (!done && child is Token && child.type == 'SYMBOL') {
        done = true;
        kids.add(Token(
            type: child.type,
            value: text,
            line: child.line,
            column: child.column));
      } else if (child is ASTNode) {
        kids.add(rebuild(child));
      } else {
        kids.add(child);
      }
    }
    return ASTNode(
        ruleName: n.ruleName,
        children: kids,
        startLine: n.startLine,
        startColumn: n.startColumn,
        endLine: n.endLine,
        endColumn: n.endColumn);
  }

  final out = rebuild(node);
  return done ? out : null;
}

// ============================================================
// 3. CST edge cases, end to end
// ============================================================

LispyValue eval(String src) {
  final module = compileSource(src, 'e2e');
  return run(module);
}

String err(String src) {
  try {
    compileSource(src, 't');
  } on CompileError catch (e) {
    return e.message;
  }
  throw StateError('expected a compile error for $src');
}

String _dumpOperand(Operand op) {
  if (op is OpVar) {
    return 'Var(${op.name})';
  }
  if (op is OpInt) {
    return 'Int(${op.value})';
  }
  if (op is OpBool) {
    return 'Bool(${op.value})';
  }
  if (op is OpFloat) {
    return 'Float(${op.value})';
  }
  if (op is OpStr) {
    return 'Str(${op.value})';
  }
  return 'Bytes(${(op as OpBytes).bytes})';
}

String _dumpInstr(IIRInstr i) =>
    '${i.op}|${i.dest}|${i.srcs.map(_dumpOperand).join(',')}|'
    '${i.typeHint}|${i.mayAlloc}';

String _dumpModule(IIRModule m) {
  final buf = StringBuffer('${m.name}|${m.language}|${m.entryPoint};');
  for (final f in m.functions) {
    buf.write('${f.name}(${f.params.map((p) => '${p.$1}:${p.$2}').join(',')})'
        '[${f.instructions.map(_dumpInstr).join(';')}];');
  }
  return buf.toString();
}

String iir(String src) => _dumpModule(compileSource(src, 't'));

LispyValue car(LispyValue v) => builtins.car([v]);
LispyValue cdr(LispyValue v) => builtins.cdr([v]);

/// Render a value as McCarthy dotted-pair text: `(A . (B . NIL))`.
String show(LispyValue v) {
  if (v.isNil()) {
    return 'NIL';
  }
  final s = v.asSymbol();
  if (s != null) {
    return nameOf(s)!;
  }
  final n = v.asInt();
  if (n != null) {
    return n.toString();
  }
  return '(${show(car(v))} . ${show(cdr(v))})';
}

void main() {
  group('cst walk', () {
    test('compiler source never names the typed ast', () {
      // Built from fragments so this test's own source does not
      // contain the forbidden words as plain literals.
      final forbidden = ['extract' '_' 'Program', 'Lisp' 'Expr'];
      for (final line in codeLines()) {
        for (final word in forbidden) {
          expect(line.contains(word), isFalse,
              reason: 'lib/src/compiler.dart code mentions `$word` — the IIR '
                  'compiler must walk the ASTNode, not the typed AST:\n$line');
        }
      }
    });

    test('compiler source imports only cst entry points from the parser crate',
        () {
      // Every item the compiler names from the parser lane must be
      // on this list. `parseMcCarthy` (CST → typed AST) is
      // deliberately absent — matched with a word boundary so the
      // `parseMcCarthyToCst` prefix does not trip it.
      final allowed = {
        'parseMcCarthyToCst',
        'McCarthyParseError',
        'maxAstDepth'
      };
      final uses = RegExp(
          r'\b(parseMcCarthyToCst|parseMcCarthy|McCarthyParseError|maxAstDepth|extractProgram|LispExpr)\b');
      var seen = 0;
      for (final line in codeLines()) {
        for (final m in uses.allMatches(line)) {
          // `parseMcCarthyToCst` also matches the shorter
          // alternative; only count the longest match at each spot.
          if (m.group(0) == 'parseMcCarthy' &&
              line.substring(m.end).startsWith('ToCst')) {
            continue;
          }
          seen += 1;
          expect(allowed.contains(m.group(0)), isTrue,
              reason: 'lib/src/compiler.dart uses `${m.group(0)}`; only '
                  '$allowed are allowed on the IIR path (LANG84: the '
                  "compiler's only input is the parse tree)");
        }
      }
      expect(seen, greaterThan(0),
          reason: 'expected the compiler to name parseMcCarthyToCst');
    });

    test('compile ast agrees with compile source', () {
      for (final src in [
        "(CAR '(A B C))",
        "((LABEL FF (LAMBDA (X) (COND ((ATOM X) X) ('T (FF (CAR X)))))) '((A B) C))",
        "(((LAMBDA (X) (LAMBDA (Y) (CONS X Y))) 'A) 'B)",
        '',
      ]) {
        final cst = parseMcCarthyToCst(src);
        final a = compileAst(cst, 'm');
        final b = compileSource(src, 'm');
        expect(_dumpModule(a), equals(_dumpModule(b)),
            reason: 'IIR differs for $src');
      }
    });

    test('compile ast rejects a non program root', () {
      // Hand the compiler a `sexpr` node instead of the `program`
      // root.
      final cst = parseMcCarthyToCst("'A");
      final sexpr = cst.children[0] as ASTNode;
      try {
        compileAst(sexpr, 'm');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.startsWith('parse: '), isTrue, reason: e.message);
        expect(e.message.contains('expected \'program\' root, got "sexpr"'),
            isTrue,
            reason: e.message);
      }
    });

    test('integer overflow is still a parse error', () {
      // The CST keeps literals as text, so this tree builds fine;
      // the compiler's validation pass must reject it exactly as
      // the old extractor did (same `parse:` prefix, same position,
      // same words).
      final cst = parseMcCarthyToCst("(CONS 'A 99999999999999999999)");
      try {
        compileAst(cst, 'm');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(
            e.message,
            equals('parse: parse error at 1:10: integer literal '
                '"99999999999999999999" does not fit in i64'));
      }
    });

    test('integer overflow is reported before any lowering error', () {
      // `X` is unbound (a lowering error) but the bad literal comes
      // later in the source: validation runs first, so the literal
      // wins — as before.
      final e = err('X 99999999999999999999');
      expect(e.contains('does not fit in i64'), isTrue, reason: e);
    });

    test('hand built over deep tree is rejected', () {
      // `parseMcCarthyToCst` would never produce this (its nesting
      // caps are far lower), but `compileAst` is public, so it
      // guards itself too. Dart stacks grow, so no big-stack
      // thread is needed: the point is the clean error.
      final deep = handBuiltQuoteChain(maxAstDepth);
      try {
        compileAst(deep, 'm');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('MAX_AST_DEPTH'), isTrue, reason: e.message);
      }
      // A shallow hand-built chain is fine: ''''A.
      final ok = handBuiltQuoteChain(3);
      compileAst(ok, 'm');
    });

    test('hand built symbols outside the lexer alphabet are rejected', () {
      // `'(*CLOSURE* LAMBDA-0)` would forge a closure value if
      // `compileAst` trusted SYMBOL token text. Source text cannot
      // spell `*CLOSURE*` (the lexer's SYMBOL is
      // /[A-Z][A-Z0-9-]*/), so validation holds a hand-built tree
      // to the same alphabet.
      for (final bad in ['*CLOSURE*', 'v0', '', '1X', 'A B']) {
        final cst =
            renameFirstSymbol(parseMcCarthyToCst("'(X LAMBDA-0)"), bad)!;
        try {
          compileAst(cst, 'm');
          fail('expected rejection for $bad');
        } on CompileError catch (e) {
          expect(e.message.startsWith('parse: '), isTrue,
              reason: '$bad: ${e.message}');
          expect(e.message.contains('is not a McCarthy Lisp symbol'), isTrue,
              reason: '$bad: ${e.message}');
        }
      }
      // Symbols the lexer could have produced still compile.
      for (final good in ['X', 'X1-Y', 'CAR']) {
        final cst =
            renameFirstSymbol(parseMcCarthyToCst("'(X LAMBDA-0)"), good)!;
        compileAst(cst, 'm');
      }
    });

    // ---- quote ----

    test('quote sugar and spelled out quote emit identical iir', () {
      // `'X` has no `QUOTE` token in the tree — the compiler
      // supplies it.
      expect(iir("'A"), equals(iir('(QUOTE A)')));
      expect(iir("'(A B)"), equals(iir('(QUOTE (A B))')));
      expect(iir("(CAR '(A B))"), equals(iir('(CAR (QUOTE (A B)))')));
    });

    test('nested quotes are data', () {
      // ''A is (QUOTE (QUOTE A)): its value is the two-element list
      // (QUOTE A).
      expect(show(eval("''A")), equals('(QUOTE . (A . NIL))'));
      expect(
          show(eval("'''A")), equals('(QUOTE . ((QUOTE . (A . NIL)) . NIL))'));
      expect(show(eval("(CAR ''A)")), equals('QUOTE'));
      expect(show(eval('(CAR (CDR \'\'A))')), equals('A'));
    });

    test('quote inside a quoted list is data', () {
      // '(A 'B) is (A (QUOTE B)).
      expect(
          show(eval("'(A 'B)")), equals('(A . ((QUOTE . (B . NIL)) . NIL))'));
      // A quote as a dotted tail: '(A . 'B) is (A . (QUOTE B)) = (A
      // QUOTE B).
      expect(show(eval("'(A . 'B)")), equals('(A . (QUOTE . (B . NIL)))'));
    });

    test('quote arity is checked like any form', () {
      expect(
          err('(QUOTE A B)'), contains('`QUOTE` expects 1 argument(s), got 2'));
      expect(err('(QUOTE)'), contains('`QUOTE` expects 1 argument(s), got 0'));
    });

    test('quote shadowed by a parameter is still an application', () {
      // `'A` *means* `(QUOTE A)`; if `QUOTE` is a parameter, that is
      // a dynamic application of the parameter to the (unbound)
      // variable `A`.
      expect(err("((LAMBDA (QUOTE) 'A) 'B)"), contains('unbound variable `A`'));
    });

    test('a quote inside a lambda body captures nothing', () {
      // Quoted data has no variable references, so the inner
      // lambda's reference to X inside '(X Y) is not a capture.
      final m = compileSource("((LAMBDA (X) (LAMBDA (Y) '(X Y))) 'A)", 't');
      final inner = m.getFunction('lambda_1')!;
      expect(inner.paramNames(), equals(['Y']));
    });

    // ---- empty list ----

    test('empty list is nil quoted or not', () {
      // `()` has an empty `list_body` node in the tree.
      expect(eval('()').isNil(), isTrue);
      expect(eval("'()").isNil(), isTrue);
      expect(iir('()'), equals(iir("'()")));
      expect(show(eval("'(())")), equals('(NIL . NIL)'));
      expect(eval("(ATOM '())").isTrue(), isTrue);
    });

    test('empty list cannot be applied', () {
      expect(err("(() 'A)"), contains('cannot apply a empty list'));
    });

    // ---- dotted pairs ----

    test('dotted pairs are data', () {
      expect(show(eval("'(A . B)")), equals('(A . B)'));
      expect(show(eval("'(A B . C)")), equals('(A . (B . C))'));
      expect(show(eval("'((A . B) . (C . D))")), equals('((A . B) . (C . D))'));
      expect(show(eval("'(1 . -2)")), equals('(1 . -2)'));
    });

    test('a dotted list tail is the same list', () {
      // (A . (B C)) and (A B C) are the same S-expression.
      expect(iir("'(A . (B C))"), equals(iir("'(A B C)")));
      expect(iir("'(A B . ())"), equals(iir("'(A B)")));
    });

    test('dotted spellings of calls are the same calls', () {
      // McCarthy reads code as cons structure, so these are
      // ordinary calls.
      expect(iir("(CAR . ('(A B)))"), equals(iir("(CAR '(A B))")));
      expect(iir("(CONS 'A . ('B))"), equals(iir("(CONS 'A 'B)")));
      expect(
          iir("((LAMBDA . ((X) X)) 'A)"), equals(iir("((LAMBDA (X) X) 'A)")));
      expect(show(eval("(CAR . ('(A B)))")), equals('A'));
      // A quote as the tail of a call: (CAR . 'X) is (CAR QUOTE X).
      expect(err("(CAR . 'X)"), contains('`CAR` expects 1 argument(s), got 2'));
    });

    test('improper forms are not callable', () {
      expect(err('(A . B)'), contains('improper list in call position'));
      expect(err("(CONS 'A . 'B)"),
          contains('`CONS` expects 2 argument(s), got 3'));
      expect(
          err("(COND ('T 'A) . 'B)"), contains('a COND clause must be a list'));
      expect(err("((LAMBDA (X . Y) X) 'A)"),
          contains('parameter list must be a proper list'));
    });

    // ---- comments ----

    test('comments never reach the tree', () {
      // COMMENT is a skip pattern: the tree (and so the IIR) is the
      // same with or without comments, wherever they sit.
      const commented = '; leading comment\n'
          '(CAR ; after the head\n'
          "  '(A ; inside a quoted list\n"
          '    B)) ; trailing\n'
          '; final comment';
      expect(iir(commented), equals(iir("(CAR '(A B))")));
      expect(show(eval(commented)), equals('A'));
      // A program that is only comments is the empty program → nil.
      expect(eval('; nothing here\n; at all').isNil(), isTrue);
    });
  });
}
