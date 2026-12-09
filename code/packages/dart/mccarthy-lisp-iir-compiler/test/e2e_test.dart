/// Mirrors of the reference `run_e2e` integration tests:
/// McCarthy source → IIR → run on `mccarthy-lisp-vm`, proving
/// the emitted IIR actually runs and produces the right Lisp
/// value.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_mccarthy_lisp_iir_compiler/mccarthy_lisp_iir_compiler.dart';
import 'package:coding_adventures_mccarthy_lisp_vm/mccarthy_lisp_vm.dart';
import 'package:test/test.dart';

/// Compile + run a McCarthy program, returning the result value.
LispyValue eval(String src) {
  final module = compileSource(src, 'e2e');
  return run(module);
}

/// The human-readable name of a symbol value.
String symName(LispyValue v) => nameOf(v.asSymbol()!)!;

/// car / cdr via the runtime builtins.
LispyValue car(LispyValue v) => builtins.car([v]);
LispyValue cdr(LispyValue v) => builtins.cdr([v]);

void main() {
  group('e2e', () {
    // ---- Literals ----

    test('integer literal', () {
      expect(eval('42').asInt(), equals(42));
      expect(eval('-7').asInt(), equals(-7));
      expect(eval('0').asInt(), equals(0));
    });

    test('empty list is nil', () {
      expect(eval("'()").isNil(), isTrue);
    });

    test('quoted symbol', () {
      expect(symName(eval("'FOO")), equals('FOO'));
    });

    // ---- The canonical McCarthy examples ----

    test('car of a literal list', () {
      // (CAR '(A B C)) → A
      expect(symName(eval("(CAR '(A B C))")), equals('A'));
    });

    test('cdr of a literal list', () {
      // (CDR '(A B C)) → (B C)
      final rest = eval("(CDR '(A B C))");
      expect(symName(car(rest)), equals('B'));
      expect(symName(car(cdr(rest))), equals('C'));
      expect(cdr(cdr(rest)).isNil(), isTrue);
    });

    test('cadr composition', () {
      // (CAR (CDR '(A B C))) → B
      expect(symName(eval("(CAR (CDR '(A B C)))")), equals('B'));
    });

    test('cons builds a pair', () {
      // (CONS 'A 'B) → (A . B)
      final p = eval("(CONS 'A 'B)");
      expect(symName(car(p)), equals('A'));
      expect(symName(cdr(p)), equals('B'));
    });

    test('cons onto a list', () {
      // (CONS 'A '(B C)) → (A B C)
      final p = eval("(CONS 'A '(B C))");
      expect(symName(car(p)), equals('A'));
      expect(symName(car(cdr(p))), equals('B'));
      expect(symName(car(cdr(cdr(p)))), equals('C'));
    });

    // ---- Predicates ----

    test('atom of a symbol is true', () {
      expect(eval("(ATOM 'X)").isTrue(), isTrue);
    });

    test('atom of a list is false', () {
      expect(eval("(ATOM '(A))").isFalse(), isTrue);
    });

    test('atom of nil is true', () {
      // NIL is an atom in McCarthy's algebra.
      expect(eval("(ATOM '())").isTrue(), isTrue);
    });

    test('eq of equal symbols is true', () {
      expect(eval("(EQ 'A 'A)").isTrue(), isTrue);
    });

    test('eq of different symbols is false', () {
      expect(eval("(EQ 'A 'B)").isFalse(), isTrue);
    });

    // ---- Nesting + sequencing ----

    test('nested quote builds nested structure', () {
      // (CAR '((A B) C)) → (A B)
      final head = eval("(CAR '((A B) C))");
      expect(symName(car(head)), equals('A'));
      expect(symName(car(cdr(head))), equals('B'));
    });

    test('last form is the program value', () {
      // A sequence of forms returns the value of the last.
      expect(symName(eval("'A 'B 'C")), equals('C'));
    });

    test('dotted pair literal', () {
      // (CDR '(A . B)) → B
      expect(symName(eval("(CDR '(A . B))")), equals('B'));
    });

    // ---- COND (L2b) ----

    test('cond first true clause wins', () {
      // 'X is an atom → first clause fires → 'A.
      expect(symName(eval("(COND ((ATOM 'X) 'A) ('T 'B))")), equals('A'));
    });

    test('cond falls through to later clause', () {
      // '(X) is a cons (not an atom) → first clause false →
      // catch-all → 'B.
      expect(symName(eval("(COND ((ATOM '(X)) 'A) ('T 'B))")), equals('B'));
    });

    test('cond uses eq predicate', () {
      expect(symName(eval("(COND ((EQ 'A 'A) 'YES) ('T 'NO))")), equals('YES'));
      expect(symName(eval("(COND ((EQ 'A 'B) 'YES) ('T 'NO))")), equals('NO'));
    });

    test('cond with no matching clause is nil', () {
      // No clause's predicate is true → the total extension
      // returns nil.
      expect(eval("(COND ((EQ 'A 'B) 'YES))").isNil(), isTrue);
    });

    test('cond value feeds an enclosing form', () {
      // (CAR (COND ('T '(A B C)))) → A
      expect(symName(eval("(CAR (COND ('T '(A B C))))")), equals('A'));
    });

    test('nested cond', () {
      // Inner COND yields 'B (since '(X) is not an atom), outer
      // matches on EQ.
      const src =
          "(COND ((EQ (COND ((ATOM '(X)) 'A) ('T 'B)) 'B) 'MATCHED) ('T 'NOPE))";
      expect(symName(eval(src)), equals('MATCHED'));
    });

    test('cond returns a list value', () {
      // A clause expression can be any expression, including one
      // that builds a cons structure.
      final v = eval("(COND ('T (CONS 'A 'B)))");
      expect(symName(car(v)), equals('A'));
      expect(symName(cdr(v)), equals('B'));
    });

    // ---- LAMBDA application (L2c-1) ----

    test('identity lambda on a symbol', () {
      expect(symName(eval("((LAMBDA (X) X) 'A)")), equals('A'));
    });

    test('identity lambda on an int', () {
      expect(eval('((LAMBDA (N) N) 42)').asInt(), equals(42));
    });

    test('lambda takes car of its argument', () {
      expect(symName(eval("((LAMBDA (X) (CAR X)) '(A B))")), equals('A'));
    });

    test('two parameter lambda', () {
      // ((LAMBDA (X Y) (CONS X Y)) 'A 'B) → (A . B)
      final p = eval("((LAMBDA (X Y) (CONS X Y)) 'A 'B)");
      expect(symName(car(p)), equals('A'));
      expect(symName(cdr(p)), equals('B'));
    });

    test('lambda uses its param twice', () {
      // ((LAMBDA (X) (CONS X X)) 'A) → (A . A)
      final p = eval("((LAMBDA (X) (CONS X X)) 'A)");
      expect(symName(car(p)), equals('A'));
      expect(symName(cdr(p)), equals('A'));
    });

    test('lambda body can use cond', () {
      expect(symName(eval("((LAMBDA (X) (COND ((ATOM X) 'YES) ('T 'NO))) 'Q)")),
          equals('YES'));
      expect(
          symName(eval("((LAMBDA (X) (COND ((ATOM X) 'YES) ('T 'NO))) '(Q))")),
          equals('NO'));
    });

    test('argument is itself a lambda application', () {
      // Outer identity applied to the result of an inner lambda.
      // ((LAMBDA (X) X) ((LAMBDA (Y) (CAR Y)) '(P Q))) → P
      expect(symName(eval("((LAMBDA (X) X) ((LAMBDA (Y) (CAR Y)) '(P Q)))")),
          equals('P'));
    });

    test('lambda result feeds a primitive', () {
      // (CDR ((LAMBDA (X) X) '(A B C))) → (B C); car of that → B
      expect(
          symName(eval("(CAR (CDR ((LAMBDA (X) X) '(A B C))))")), equals('B'));
    });

    // ---- LABEL — named / recursive functions (L2c-2) ----

    test('label identity applied', () {
      // A trivial (non-recursive) labelled lambda still works.
      expect(symName(eval("((LABEL F (LAMBDA (X) X)) 'A)")), equals('A'));
    });

    test('label ff first atom mccarthy canonical', () {
      // McCarthy's `ff`: the first atom found by descending `car`s.
      //   ff[x] = [atom[x] → x; T → ff[car[x]]]
      // ff[((A B) C)] descends (A B) then A → A.
      const src = '((LABEL FF (LAMBDA (X) '
          '(COND ((ATOM X) X) '
          "('T (FF (CAR X)))))) "
          "'((A B) C))";
      expect(symName(eval(src)), equals('A'));
    });

    test('label last walks the cdr spine', () {
      // last[l] = [atom[cdr[l]] → car[l]; T → last[cdr[l]]]
      // last[(A B C)] → C (nil is an atom, so it stops at the final
      // cell).
      const src = '((LABEL LAST (LAMBDA (L) '
          '(COND ((ATOM (CDR L)) (CAR L)) '
          "('T (LAST (CDR L)))))) "
          "'(A B C))";
      expect(symName(eval(src)), equals('C'));
    });

    test('label single element base case', () {
      // last[(A)] → A immediately: cdr[(A)] = nil, atom[nil] = T.
      const src = '((LABEL LAST (LAMBDA (L) '
          '(COND ((ATOM (CDR L)) (CAR L)) '
          "('T (LAST (CDR L)))))) "
          "'(A))";
      expect(symName(eval(src)), equals('A'));
    });

    test('label nonterminating recursion errors cleanly', () {
      // A self-call that never shrinks its argument must hit the
      // VM's call-depth guard (a clean error), never a native stack
      // overflow.
      const src = "((LABEL LOOP (LAMBDA (X) (LOOP X))) 'A)";
      final module = compileSource(src, 'e2e');
      try {
        run(module);
        fail('must not terminate');
      } on VmError catch (e) {
        // CallDepthExceeded (or, defensively, the
        // instruction-budget backstop).
        final msg = e.toString();
        expect(msg.contains('call depth') || msg.contains('instruction budget'),
            isTrue,
            reason: 'unexpected error: $msg');
      }
    });

    // ---- Closures as values + dynamic apply (L2c-3a) ----

    test('higher order apply identity', () {
      // Pass identity as a value, then apply the parameter to a
      // datum.
      //   ((LAMBDA (F) (F 'A)) (LAMBDA (X) X)) ⇒ A
      expect(
          symName(eval("((LAMBDA (F) (F 'A)) (LAMBDA (X) X))")), equals('A'));
    });

    test('higher order apply a primitive closure', () {
      // The passed closure runs a primitive in its body.
      //   ((LAMBDA (F) (F '(A B))) (LAMBDA (X) (CAR X))) ⇒ A
      expect(symName(eval("((LAMBDA (F) (F '(A B))) (LAMBDA (X) (CAR X)))")),
          equals('A'));
    });

    test('closure returned then applied', () {
      // A lambda returns another lambda (no free vars), which is
      // then applied:
      //   (((LAMBDA (X) (LAMBDA (Y) Y)) 'Z) 'W) ⇒ W
      // The head of the outer call is itself an application
      // returning a closure, so it lowers to a dynamic `apply`.
      expect(
          symName(eval("(((LAMBDA (X) (LAMBDA (Y) Y)) 'Z) 'W)")), equals('W'));
    });

    test('bare lambda value is a closure pair', () {
      // A LAMBDA standing alone is now a value: a (*CLOSURE* …)
      // pair, whose car is the un-forgeable tag symbol.
      final v = eval('(LAMBDA (X) X)');
      expect(symName(car(v)), equals('*CLOSURE*'));
    });

    test('applying a non closure is a clean runtime error', () {
      // `('FOO 'A)` — the head evaluates to a symbol, not a
      // closure. It must be a clean NotAClosure error, never a
      // panic.
      final module = compileSource("('FOO 'A)", 'e2e');
      try {
        run(module);
        fail('applying a symbol must fail');
      } on VmError catch (e) {
        expect(e.toString().contains('non-closure'), isTrue,
            reason: 'unexpected: $e');
      }
    });

    test('omega combinator terminates with a depth error', () {
      // ((LAMBDA (X) (X X)) (LAMBDA (X) (X X))) — the Ω combinator:
      // it type-checks in untyped Lisp and self-applies forever.
      // Lowered with closures + `apply`, it must hit the call-depth
      // guard (clean error), never overflow the native stack.
      final module =
          compileSource('((LAMBDA (X) (X X)) (LAMBDA (X) (X X)))', 'e2e');
      try {
        run(module);
        fail('Ω must not terminate');
      } on VmError catch (e) {
        final msg = e.toString();
        expect(msg.contains('call depth') || msg.contains('instruction budget'),
            isTrue,
            reason: 'unexpected error: $msg');
      }
    });

    // ---- Free-variable capture (L2c-3b) ----

    test('closure captures then applied later', () {
      // Curry: the inner lambda captures X, is returned as a
      // closure, and is applied later — the captured X must survive
      // in the closure's env.
      //   (((LAMBDA (X) (LAMBDA (Y) (CONS X Y))) 'A) 'B) ⇒ (A . B)
      final p = eval("(((LAMBDA (X) (LAMBDA (Y) (CONS X Y))) 'A) 'B)");
      expect(symName(car(p)), equals('A'));
      expect(symName(cdr(p)), equals('B'));
    });

    test('direct application captures enclosing param', () {
      // The inner lambda is directly applied (not returned), still
      // capturing X.
      //   ((LAMBDA (X) ((LAMBDA (Y) (CONS X Y)) 'B)) 'A) ⇒ (A . B)
      final p = eval("((LAMBDA (X) ((LAMBDA (Y) (CONS X Y)) 'B)) 'A)");
      expect(symName(car(p)), equals('A'));
      expect(symName(cdr(p)), equals('B'));
    });

    test('transitive capture through two levels', () {
      // The innermost lambda references X (outermost) and Z
      // (middle) — both must thread through the lifting chain.
      //   ((LAMBDA (X) ((LAMBDA (Z) ((LAMBDA (Y) (CONS X (CONS Z Y))) '()))
      //                 'B)) 'A) ⇒ (A B)
      final p = eval(
        "((LAMBDA (X) ((LAMBDA (Z) ((LAMBDA (Y) (CONS X (CONS Z Y))) '())) 'B)) 'A)",
      );
      expect(symName(car(p)), equals('A')); // X
      expect(symName(car(cdr(p))), equals('B')); // Z
      expect(cdr(cdr(p)).isNil(), isTrue);
    });

    test('captured closure passed to a higher order function', () {
      // Build an adder-ish closure that captures X, pass it to a
      // function that applies it.
      //   ((LAMBDA (G) (G 'B)) ((LAMBDA (X) (LAMBDA (Y) (CONS X Y))) 'A))
      //     ⇒ (A . B)
      final p = eval(
          "((LAMBDA (G) (G 'B)) ((LAMBDA (X) (LAMBDA (Y) (CONS X Y))) 'A))");
      expect(symName(car(p)), equals('A'));
      expect(symName(cdr(p)), equals('B'));
    });

    test('shadowing param is not captured', () {
      // The inner lambda's own param X shadows the outer X — the
      // body sees the inner X, not the captured one.
      //   ((LAMBDA (X) ((LAMBDA (X) X) 'INNER)) 'OUTER) ⇒ INNER
      expect(symName(eval("((LAMBDA (X) ((LAMBDA (X) X) 'INNER)) 'OUTER)")),
          equals('INNER'));
    });

    // ---- LABEL capture + LABEL-as-value: recursive closures ----

    test('label body captures enclosing variable', () {
      // The recursive `F` returns the captured `N` at its base
      // case.
      //   ((LAMBDA (N) ((LABEL F (LAMBDA (X)
      //       (COND ((ATOM X) N) ('T (F (CAR X)))))) '((A) B))) 'Z) ⇒ Z
      const src = '((LAMBDA (N) ((LABEL F (LAMBDA (X) '
          '(COND ((ATOM X) N) (\'T (F (CAR X)))))) \'((A) B))) \'Z)';
      expect(symName(eval(src)), equals('Z'));
    });

    test('recursive label passed as a value and applied', () {
      // Pass a recursive LABEL (last) as a value to a higher-order
      // function, which applies it.
      //   ((LAMBDA (G) (G '(A B C)))
      //    (LABEL LAST (LAMBDA (L)
      //        (COND ((ATOM (CDR L)) (CAR L)) ('T (LAST (CDR L))))))) ⇒ C
      const src = "((LAMBDA (G) (G '(A B C))) "
          '(LABEL LAST (LAMBDA (L) '
          '(COND ((ATOM (CDR L)) (CAR L)) (\'T (LAST (CDR L)))))))';
      expect(symName(eval(src)), equals('C'));
    });

    test('recursive label value with capture', () {
      // A recursive LABEL that *captures* an enclosing var, used as
      // a value: descends to the first atom and returns the
      // captured STOP.
      //   ((LAMBDA (STOP) ((LAMBDA (G) (G '(A B)))
      //       (LABEL F (LAMBDA (X)
      //           (COND ((ATOM X) STOP) ('T (F (CAR X)))))))) 'DONE) ⇒ DONE
      const src = "((LAMBDA (STOP) ((LAMBDA (G) (G '(A B))) "
          '(LABEL F (LAMBDA (X) '
          "(COND ((ATOM X) STOP) ('T (F (CAR X)))))))) 'DONE)";
      expect(symName(eval(src)), equals('DONE'));
    });

    test('nonterminating label value hits depth guard', () {
      // A non-terminating recursive LABEL used as a value must
      // still hit the call-depth guard when applied — never a
      // native stack overflow.
      //   ((LAMBDA (G) (G 'A)) (LABEL LOOP (LAMBDA (X) (LOOP X))))
      const src = "((LAMBDA (G) (G 'A)) (LABEL LOOP (LAMBDA (X) (LOOP X))))";
      final module = compileSource(src, 'e2e');
      try {
        run(module);
        fail('must not terminate');
      } on VmError catch (e) {
        final msg = e.toString();
        expect(msg.contains('call depth') || msg.contains('instruction budget'),
            isTrue,
            reason: 'unexpected error: $msg');
      }
    });

    test('nested label calls outer captured label', () {
      // Regression: an inner LABEL `G` calls an outer LABEL `F`
      // that captured an enclosing `N`, but `G`'s own body doesn't
      // mention `N`. `F`'s recursive-call forwarding needs `N` live
      // inside `G`, so `G` must transitively capture it. Descends
      // ((A) B) → atom → returns N=Z.
      const src = '((LAMBDA (N) '
          '((LABEL F (LAMBDA (X) '
          '(COND ((ATOM X) N) '
          "('T ((LABEL G (LAMBDA (Y) (F Y))) (CAR X)))))) "
          "'((A) B))) "
          "'Z)";
      expect(symName(eval(src)), equals('Z'));
    });
  });
}
