/// Mirrors of the reference `mccarthy-lisp-iir-compiler` unit
/// tests (`src/lib.rs` `mod tests`): IIR-shape assertions over
/// [compileSource] (execution is covered by `e2e_test.dart`).
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:coding_adventures_mccarthy_lisp_iir_compiler/mccarthy_lisp_iir_compiler.dart';
import 'package:test/test.dart';

/// The `main` function's instruction ops, in order.
List<String> ops(String src) {
  final m = compileSource(src, 't');
  return [for (final i in m.functions[0].instructions) i.op];
}

/// Names of the `call_builtin` callees in `main`, in order.
List<String> builtinsOf(IIRModule m) {
  return [
    for (final i in m.functions[0].instructions)
      if (i.op == 'call_builtin') (i.srcs[0] as OpVar).name
  ];
}

void main() {
  group('compile', () {
    test('module metadata', () {
      final m = compileSource('42', 'demo');
      expect(m.name, equals('demo'));
      expect(m.language, equals('mccarthy-lisp'));
      expect(m.entryPoint, equals('main'));
      expect(m.functions.length, equals(1));
      expect(m.functions[0].name, equals('main'));
      expect(m.validate(), isEmpty);
    });

    test('integer literal is const then ret', () {
      expect(ops('42'), equals(['const', 'ret']));
    });

    test('empty program returns nil', () {
      // No forms → just a nil const + ret.
      expect(ops(''), equals(['const', 'ret']));
    });

    test('quoted list expands to cons chain', () {
      // '(A B C) → cons(A, cons(B, cons(C, nil)))
      // consts: A, B, C, nil = 4 consts; conses = 3; plus ret.
      final o = ops("'(A B C)");
      expect(o.where((x) => x == 'const').length, equals(4));
      expect(o.where((x) => x == 'call_builtin').length, equals(3));
      expect(o.last, equals('ret'));
    });

    test('car emits a car builtin', () {
      final m = compileSource("(CAR '(A B C))", 't');
      final calls = builtinsOf(m);
      expect(calls, contains('car'));
      expect(calls, contains('cons')); // building the quoted list
    });

    test('atom lowers to pair then not', () {
      final m = compileSource("(ATOM 'X)", 't');
      expect(builtinsOf(m), equals(['pair?', 'not']));
    });

    test('cons sets may alloc', () {
      final m = compileSource("(CONS 'A 'B)", 't');
      final cons = m.functions[0].instructions.firstWhere(
          (i) => i.op == 'call_builtin' && (i.srcs[0] as OpVar).name == 'cons');
      expect(cons.mayAlloc, isTrue);
    });

    test('symbol const uses var operand', () {
      // A quoted symbol must be `const Var(name)`, not Str (which
      // would make a heap string), so the VM interns it as a symbol.
      final m = compileSource("'FOO", 't');
      final c = m.functions[0].instructions[0];
      expect(c.op, equals('const'));
      expect((c.srcs[0] as OpVar).name, equals('FOO'));
    });

    test('nil const is ref pair zero', () {
      final m = compileSource("'()", 't');
      final c = m.functions[0].instructions[0];
      expect(c.op, equals('const'));
      expect((c.srcs[0] as OpInt).value, equals(0));
      expect(c.typeHint, equals('ref<LispyPair>'));
    });

    // ---- error paths ----

    test('bare symbol is unbound', () {
      try {
        compileSource('X', 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('unbound variable'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('cond emits branch and funnel ops', () {
      // (COND ((ATOM 'X) 'A) ('T 'B)) — two clauses → two
      // jmp_if_false, and every clause path funnels into one
      // register via `mov`.
      final m = compileSource("(COND ((ATOM 'X) 'A) ('T 'B))", 't');
      final o = [for (final i in m.functions[0].instructions) i.op];
      expect(o.where((x) => x == 'jmp_if_false').length, equals(2));
      expect(o, contains('jmp'));
      expect(o, contains('label'));
      expect(o, contains('mov'));
      // The emitted IIR is well-formed (all branch targets are
      // defined).
      expect(m.validate(), isEmpty);
    });

    test('cond clause must be a pair', () {
      try {
        compileSource("(COND ('T))", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('2 elements'), isTrue,
            reason: 'message was: ${e.message}');
      }
      try {
        compileSource("(COND ('T 'A 'B))", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('2 elements'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('empty cond is nil', () {
      // (COND) with no clauses lowers to a nil result — and
      // validates.
      final m = compileSource('(COND)', 't');
      expect(m.validate(), isEmpty);
    });

    test('applied lambda emits a function and a call', () {
      // ((LAMBDA (X) (CAR X)) '(A B)) → a `lambda_0` function + a
      // `call`.
      final m = compileSource("((LAMBDA (X) (CAR X)) '(A B))", 't');
      // Two functions: the lambda and `main`.
      expect(m.functions.length, equals(2));
      expect(m.functions.any((f) => f.name == 'lambda_0'), isTrue);
      final lam = m.functions.firstWhere((f) => f.name == 'lambda_0');
      expect(lam.paramNames(), equals(['X']));
      // main contains a `call` to the lambda.
      final main = m.getFunction('main')!;
      expect(
          main.instructions.any((i) =>
              i.op == 'call' && (i.srcs.first as OpVar).name == 'lambda_0'),
          isTrue);
      expect(m.validate(), isEmpty);
    });

    test('lambda param is in scope in its body', () {
      // The body may reference its own param `X` (a register read).
      compileSource("((LAMBDA (X) X) 'A)", 't');
    });

    // ---- L2c-3a: closures as values + dynamic apply ----

    test('applying a parameter emits apply not call', () {
      // ((LAMBDA (F) (F 'A)) (LAMBDA (X) X)) — inside the outer
      // body, `F` is a parameter, so `(F 'A)` is a *dynamic*
      // application → `apply`.
      final m = compileSource("((LAMBDA (F) (F 'A)) (LAMBDA (X) X))", 't');
      // The outer lambda's body (lambda_0) contains an `apply`
      // whose head operand is the parameter register `F` (not a
      // function name).
      final outer = m.getFunction('lambda_0')!;
      final apply = outer.instructions.firstWhere((i) => i.op == 'apply');
      expect((apply.srcs.first as OpVar).name, equals('F'));
      // The argument lambda is lifted + wrapped as a closure value
      // in main.
      final main = m.getFunction('main')!;
      expect(
          main.instructions.any((i) =>
              i.op == 'const' && (i.srcs.first as OpVar).name == '*CLOSURE*'),
          isTrue);
      expect(m.validate(), isEmpty);
    });

    test('closure value has unforgeable tag', () {
      // The `*CLOSURE*` tag is not a lexable symbol, so a user
      // program literally cannot type it — confirm the lexer
      // rejects it as source even though the compiler emits it
      // internally.
      expect(
          () => compileSource("'*CLOSURE*", 't'), throwsA(isA<CompileError>()));
    });

    test('applying a nested application emits apply', () {
      // ((CAR (CONS (LAMBDA (X) X) '())) 'A) — the head is a nested
      // application returning a closure → dynamic apply.
      final m = compileSource("((CAR (CONS (LAMBDA (X) X) '())) 'A)", 't');
      final main = m.getFunction('main')!;
      expect(main.instructions.any((i) => i.op == 'apply'), isTrue);
      expect(m.validate(), isEmpty);
    });

    test('cannot apply an integer', () {
      try {
        compileSource("(5 'A)", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('cannot apply'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    // ---- L2c-3b: free-variable capture ----

    test('inner lambda captures enclosing param as leading param', () {
      // ((LAMBDA (X) (LAMBDA (Y) (CONS X Y))) 'A) — the inner
      // lambda-value captures X, so its lifted function `lambda_1`
      // has parameters [X, Y] (captured first, then own), and the
      // closure built in the outer body conses the captured X into
      // the env.
      final m = compileSource("((LAMBDA (X) (LAMBDA (Y) (CONS X Y))) 'A)", 't');
      final inner = m.getFunction('lambda_1')!;
      expect(inner.paramNames(), equals(['X', 'Y']));
      // The outer lambda (lambda_0) builds the closure: it conses
      // the captured register `X` into the env list before tagging
      // it.
      final outer = m.getFunction('lambda_0')!;
      expect(
          outer.instructions.any((i) =>
              i.op == 'call_builtin' &&
              (i.srcs.first as OpVar).name == 'cons' &&
              i.srcs.any((o) => o is OpVar && o.name == 'X')),
          isTrue);
      expect(m.validate(), isEmpty);
    });

    test('direct inner application forwards captured register', () {
      // ((LAMBDA (X) ((LAMBDA (Y) (CONS X Y)) 'B)) 'A) — the inner
      // lambda is *directly applied*, so the outer body emits a
      // `call` to it that forwards the captured `X` register as the
      // leading argument.
      final m =
          compileSource("((LAMBDA (X) ((LAMBDA (Y) (CONS X Y)) 'B)) 'A)", 't');
      final inner = m.getFunction('lambda_1')!;
      expect(inner.paramNames(), equals(['X', 'Y']));
      final outer = m.getFunction('lambda_0')!;
      // a `call lambda_1, [X, <B>]` — X is the captured leading arg.
      final call = outer.instructions.firstWhere(
          (i) => i.op == 'call' && (i.srcs.first as OpVar).name == 'lambda_1');
      expect((call.srcs[1] as OpVar).name, equals('X'));
      expect(m.validate(), isEmpty);
    });

    test('top level lambda captures nothing', () {
      // A lambda with no enclosing scope captures nothing — its
      // lifted function has exactly its own params (the L2c-3a
      // shape, unchanged).
      final m = compileSource('(LAMBDA (X) X)', 't');
      final f = m.getFunction('lambda_0')!;
      expect(f.paramNames(), equals(['X']));
    });

    test('capture is precise not over capture', () {
      // The inner lambda references only its own `Y`, not the
      // enclosing `X`, so it must capture NOTHING — its lifted
      // function has exactly `[Y]`.
      final m = compileSource("((LAMBDA (X) (LAMBDA (Y) Y)) 'A)", 't');
      final inner = m.getFunction('lambda_1')!;
      expect(inner.paramNames(), equals(['Y']));
      // And the closure built for it has an empty env (no captured
      // cons of X).
      final outer = m.getFunction('lambda_0')!;
      expect(
          outer.instructions.any((i) =>
              i.op == 'call_builtin' &&
              (i.srcs.first as OpVar).name == 'cons' &&
              i.srcs.any((o) => o is OpVar && o.name == 'X')),
          isFalse);
    });

    test('lambda body free variable is unbound', () {
      // `Y` is not a parameter — no closures yet, so it is unbound.
      try {
        compileSource("((LAMBDA (X) Y) 'A)", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('unbound variable'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('lambda arity is checked', () {
      try {
        compileSource("((LAMBDA (X Y) X) 'A)", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('argument'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('duplicate lambda param rejected', () {
      try {
        compileSource("((LAMBDA (X X) X) 'A 'B)", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('duplicate'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('bare lambda value lowers to a closure', () {
      // A LAMBDA in value position is a first-class closure value:
      // it lifts a `lambda_0` function and emits the closure cons
      // `(*CLOSURE* lambda_0)`.
      final m = compileSource('(LAMBDA (X) X)', 't');
      expect(m.functions.any((f) => f.name == 'lambda_0'), isTrue);
      final main = m.getFunction('main')!;
      // The tag symbol `*CLOSURE*` is emitted as a `const Var`.
      expect(
          main.instructions.any((i) =>
              i.op == 'const' && (i.srcs.first as OpVar).name == '*CLOSURE*'),
          isTrue);
      // The function name is embedded as a symbol const too.
      expect(
          main.instructions.any((i) =>
              i.op == 'const' && (i.srcs.first as OpVar).name == 'lambda_0'),
          isTrue);
      // No `call`/`apply` — it is a value, not an application.
      expect(main.instructions.every((i) => i.op != 'call' && i.op != 'apply'),
          isTrue);
      expect(m.validate(), isEmpty);
    });

    test('bare label value lowers to a closure', () {
      // An unapplied LABEL in value position is a recursive
      // closure value: it lifts a `label_0` function and emits the
      // closure cons `(*CLOSURE* label_0)`.
      final m = compileSource('(LABEL F (LAMBDA (X) X))', 't');
      expect(m.functions.any((f) => f.name == 'label_0'), isTrue);
      final main = m.getFunction('main')!;
      expect(
          main.instructions.any((i) =>
              i.op == 'const' && (i.srcs.first as OpVar).name == '*CLOSURE*'),
          isTrue);
      expect(
          main.instructions.any((i) =>
              i.op == 'const' && (i.srcs.first as OpVar).name == 'label_0'),
          isTrue);
      expect(m.validate(), isEmpty);
    });

    test('applied label emits a function and a call', () {
      // ((LABEL F (LAMBDA (X) X)) 'A) → a `label_0` function + a
      // `call`.
      final m = compileSource("((LABEL F (LAMBDA (X) X)) 'A)", 't');
      expect(m.functions.any((f) => f.name == 'label_0'), isTrue);
      final lam = m.functions.firstWhere((f) => f.name == 'label_0');
      expect(lam.paramNames(), equals(['X']));
      final main = m.getFunction('main')!;
      expect(
          main.instructions.any((i) =>
              i.op == 'call' && (i.srcs.first as OpVar).name == 'label_0'),
          isTrue);
      expect(m.validate(), isEmpty);
    });

    test('label body can call itself recursively', () {
      // The body references `FF` in call position — it must lower
      // to a `call` back into the same `label_0` function
      // (recursion), and the module must validate (the call target
      // exists).
      const src =
          "((LABEL FF (LAMBDA (X) (COND ((ATOM X) X) ('T (FF (CAR X)))))) '((A) B))";
      final m = compileSource(src, 't');
      final body = m.getFunction('label_0')!;
      // Exactly one self `call` to `label_0` inside the body.
      final selfCalls = body.instructions
          .where((i) =>
              i.op == 'call' && (i.srcs.first as OpVar).name == 'label_0')
          .length;
      expect(selfCalls, equals(1));
      expect(m.validate(), isEmpty);
    });

    test('label captures enclosing param as leading param', () {
      // The labelled body references the enclosing `N` (free) — it
      // must be captured as a leading parameter of `label_0`
      // (before its own `X`), so the lifted function is `[N, X]`.
      const src = "((LAMBDA (N) ((LABEL F (LAMBDA (X) "
          "(COND ((ATOM X) N) ('T (F (CAR X)))))) '(A))) 'Z)";
      final m = compileSource(src, 't');
      // The labelled function gensym shares the counter with
      // lambdas, so find it by prefix rather than assuming an
      // index.
      final f = m.functions.firstWhere((f) => f.name.startsWith('label_'));
      expect(f.paramNames(), equals(['N', 'X']));
      // The recursive self-call forwards the captured `N` register.
      final selfCall = f.instructions.firstWhere(
          (i) => i.op == 'call' && (i.srcs.first as OpVar).name == f.name);
      expect((selfCall.srcs[1] as OpVar).name, equals('N'));
      expect(m.validate(), isEmpty);
    });

    test('label name in value position is a recursive closure', () {
      // Returning `F` from inside its own body is a first-class
      // recursive closure value: `((LABEL F (LAMBDA (X) F)) 'A)`
      // compiles, builds `label_0`, and the body emits the closure
      // tag for `F`.
      final m = compileSource("((LABEL F (LAMBDA (X) F)) 'A)", 't');
      final body = m.getFunction('label_0')!;
      expect(
          body.instructions.any((i) =>
              i.op == 'const' && (i.srcs.first as OpVar).name == '*CLOSURE*'),
          isTrue);
      expect(m.validate(), isEmpty);
    });

    test('label recursive call arity is checked', () {
      // `(FF X Y)` — two args to a one-param labelled function.
      try {
        compileSource("((LABEL FF (LAMBDA (X) (FF X X))) 'A)", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('expects 1 argument'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('label application arity is checked', () {
      try {
        compileSource("((LABEL F (LAMBDA (X Y) X)) 'A)", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('argument'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('label name must be a symbol', () {
      try {
        compileSource("((LABEL (F) (LAMBDA (X) X)) 'A)", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('LABEL name must be a symbol'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('label body must be a lambda', () {
      try {
        compileSource("((LABEL F 'A) 'B)", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('body of a LABEL must be a LAMBDA'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('label wrong element count rejected', () {
      try {
        compileSource("((LABEL F) 'A)", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('3 elements'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('label name is out of scope after its body', () {
      // `FF` is bound only inside the LABEL body. A *sibling*
      // top-level reference to it must be unbound (lexical scope).
      try {
        compileSource("((LABEL FF (LAMBDA (X) X)) 'A) (FF 'B)", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(
            e.message.contains('unknown form') || e.message.contains('unbound'),
            isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('wrong arity errors', () {
      try {
        compileSource("(CAR '(A) '(B))", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('expects 1'), isTrue,
            reason: 'message was: ${e.message}');
      }
      try {
        compileSource("(CONS 'A)", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('expects 2'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('unknown primitive errors', () {
      try {
        compileSource("(FROBNICATE 'A)", 't');
        fail('expected rejection');
      } on CompileError catch (e) {
        expect(e.message.contains('unknown form'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('lexer parse errors propagate', () {
      expect(() => compileSource('car', 't'),
          throwsA(isA<CompileError>())); // lowercase → parse error
    });

    test('huge flat quoted list does not overflow', () {
      // Regression: a flat quoted list has paren-depth 1, so it
      // bypasses the parser's nesting cap. The cdr-spine walk must
      // be iterative, or N tens-of-thousands recurses the stack to
      // death. 50k elements is well past the overflow point of a
      // recursive walk.
      const n = 50000;
      final buf = StringBuffer()..write("'(");
      for (var i = 0; i < n; i++) {
        buf.write('A ');
      }
      buf.write(')');
      final m = compileSource(buf.toString(), 't');
      // n cons cells + n symbol consts + 1 nil const + 1 ret.
      expect(m.functions[0].instructions.length, equals(2 * n + 2));
    });
  });
}
