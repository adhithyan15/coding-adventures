/// Property tests for `coding_adventures_twig_parser`, using the
/// in-lane `pbt` package: the closed failure vocabulary, twin
/// agreement, determinism, sane positions, quote collapse, name
/// provenance, and the infallible declaration emitter — all with
/// fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_twig_parser/twig_parser.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// Twig-dense hostile text: every grammar sigil and keyword plus
/// whitespace and out-of-alphabet noise.
Gen<String> hostileTwig(int minLen, int maxLen) {
  const pieces = [
    '(',
    ')',
    "'",
    ':',
    '->',
    '#t',
    '#f',
    'nil',
    'define',
    'lambda',
    'let',
    'let*',
    'if',
    'begin',
    'quote',
    'match',
    'type',
    'record',
    'union',
    'module',
    'typed',
    'strict',
    'export',
    'import',
    'Int',
    'Member',
    'fn',
    'int',
    'bool',
    'any',
    'str',
    'sym',
    '_',
    'x',
    'foo',
    'Point',
    'f0',
    '0',
    '42',
    '-7',
    '"s"',
    '"a b"',
    ' ',
    '\n',
    ';c\n',
    '@',
    '€',
    '\\',
    '"',
    '+',
    '=',
  ];
  return Gen.list(
      minLen,
      maxLen,
      Gen.integer(BigInt.zero, BigInt.from(pieces.length - 1))
          .map((i) => pieces[i.toInt()])).map((xs) => xs.join(' '));
}

Gen<String> smallName() => Gen.oneOf([
      Gen.constant('x'),
      Gen.constant('foo'),
      Gen.constant('p1'),
      Gen.constant('Point'),
      Gen.constant('_'),
    ]);

Gen<String> smallInt() => Gen.oneOf([
      Gen.constant('0'),
      Gen.constant('42'),
      Gen.constant('-7'),
    ]);

/// Syntactically valid Twig expressions, depth-capped.
Gen<String> validExpr(int depth) {
  final atoms = [
    smallInt(),
    Gen.constant('#t'),
    Gen.constant('nil'),
    smallName(),
    Gen.constant("'sym"),
    Gen.constant('(quote q)'),
  ];
  if (depth <= 0) return Gen.oneOf(atoms);
  final sub = validExpr(depth - 1);
  return Gen.oneOf([
    ...atoms,
    Gen.tuple2(sub, sub).map((t) => '(f ${t.$1} ${t.$2})'),
    Gen.tuple3(sub, sub, sub).map((t) => '(if ${t.$1} ${t.$2} ${t.$3})'),
    Gen.tuple2(sub, sub).map((t) => '(let ((x ${t.$1})) ${t.$2})'),
    Gen.tuple2(sub, sub).map((t) => '(begin ${t.$1} ${t.$2})'),
    sub.map((e) => '(lambda (x) $e)'),
    sub.map((e) => '(match $e (y y) (_ nil))'),
  ]);
}

/// Syntactically valid Twig programs.
Gen<String> validProgram() {
  final expr = validExpr(2);
  return Gen.oneOf([
    expr,
    expr.map((e) => '(define x $e)'),
    expr.map((e) => '(define (f a) $e)'),
    Gen.constant('(type Nat int)'),
    Gen.constant('(record Point (x : int) (y : int))'),
    Gen.constant('(union B (T) (F))'),
    expr.map((e) => '(module m (typed strict)) (define x $e)'),
  ]);
}

/// Every expression in a program, transitively.
List<Expr> allExprs(Program p) {
  final out = <Expr>[];
  void walkExpr(Expr e) {
    out.add(e);
    switch (e) {
      case IntLit() || BoolLit() || NilLit() || StrLit() || SymLit():
      case VarRef():
        break;
      case Lambda(:final body):
        for (final b in body) {
          walkExpr(b);
        }
      case If(:final cond, :final thenBranch, :final elseBranch):
        walkExpr(cond);
        walkExpr(thenBranch);
        walkExpr(elseBranch);
      case Apply(:final fnExpr, :final args):
        walkExpr(fnExpr);
        for (final a in args) {
          walkExpr(a);
        }
      case Let(:final bindings, :final body):
      case LetStar(:final bindings, :final body):
        for (final b in bindings) {
          walkExpr(b.$2);
        }
        for (final b in body) {
          walkExpr(b);
        }
      case Begin(:final exprs):
        for (final b in exprs) {
          walkExpr(b);
        }
      case Match(:final scrutinee, :final arms):
        walkExpr(scrutinee);
        for (final a in arms) {
          for (final b in a.body) {
            walkExpr(b);
          }
        }
    }
  }

  for (final form in p.forms) {
    switch (form) {
      case Define(:final expr):
        walkExpr(expr);
      case TypeAlias() || RecordDef() || UnionDef():
        break;
      case ExprForm(:final expr):
        walkExpr(expr);
    }
  }
  return out;
}

/// Every (line, column) carried by a program's expressions.
List<(int, int)> allPositions(Program p) => [
      for (final e in allExprs(p))
        switch (e) {
          IntLit(:final line, :final column) => (line, column),
          BoolLit(:final line, :final column) => (line, column),
          NilLit(:final line, :final column) => (line, column),
          StrLit(:final line, :final column) => (line, column),
          SymLit(:final line, :final column) => (line, column),
          VarRef(:final line, :final column) => (line, column),
          Lambda(:final line, :final column) => (line, column),
          If(:final line, :final column) => (line, column),
          Apply(:final line, :final column) => (line, column),
          Let(:final line, :final column) => (line, column),
          LetStar(:final line, :final column) => (line, column),
          Begin(:final line, :final column) => (line, column),
          Match(:final line, :final column) => (line, column),
        },
    ];

/// Every identifier surfaced by a program (definitions, references,
/// symbols, type names).
List<String> allNames(Program p) {
  final out = <String>[];
  for (final e in allExprs(p)) {
    if (e is VarRef) out.add(e.name);
    if (e is SymLit) out.add(e.name);
    if (e is Lambda) out.addAll(e.params);
    if (e is Match) {
      for (final a in e.arms) {
        final pat = a.pat;
        if (pat is BindingPat) out.add(pat.name);
        if (pat is VariantPat) {
          out.add(pat.name);
          out.addAll(pat.bindings);
        }
      }
    }
  }
  for (final form in p.forms) {
    switch (form) {
      case Define(:final name):
      case TypeAlias(:final name):
      case RecordDef(:final name):
      case UnionDef(:final name):
        out.add(name);
      case ExprForm():
        break;
    }
  }
  return out;
}

void main() {
  group('properties', () {
    test('parse fails closed with TwigParseError only', () {
      check(
        'closed-vocabulary',
        checkProperty<String>(
          BigInt.from(9001),
          PbtOptions(numTests: 400, seed: BigInt.from(9001)),
          (rng) => hostileTwig(0, 60).sample(rng),
          (input) {
            try {
              parseTwig(input);
            } on TwigParseError {
              return true;
            }
            return true;
          },
        ),
      );
    });

    test('nullable twin agrees with the throwing API', () {
      check(
        'twin-agreement',
        checkProperty<String>(
          BigInt.from(9002),
          PbtOptions(numTests: 400, seed: BigInt.from(9002)),
          (rng) => hostileTwig(0, 60).sample(rng),
          (input) {
            Program? soft;
            try {
              soft = tryParseTwig(input);
            } catch (_) {
              return false; // the twin must never throw
            }
            Program? hard;
            try {
              hard = parseTwig(input);
            } on TwigParseError {
              hard = null;
            }
            return soft == hard;
          },
        ),
      );
    });

    test('parse is deterministic', () {
      check(
        'determinism',
        checkProperty<String>(
          BigInt.from(9003),
          PbtOptions(numTests: 400, seed: BigInt.from(9003)),
          (rng) => hostileTwig(0, 60).sample(rng),
          (input) {
            final a = tryParseTwig(input);
            final b = tryParseTwig(input);
            return a == b;
          },
        ),
      );
    });

    test('failures carry positioned, non-empty errors', () {
      check(
        'error-shape',
        checkProperty<String>(
          BigInt.from(9004),
          PbtOptions(numTests: 400, seed: BigInt.from(9004)),
          (rng) => hostileTwig(0, 60).sample(rng),
          (input) {
            try {
              parseTwig(input);
            } on TwigParseError catch (e) {
              return e.message.isNotEmpty && e.line >= 1 && e.column >= 1;
            }
            return true;
          },
        ),
      );
    });

    test('valid programs always parse with sane positions', () {
      check(
        'valid-positions',
        checkProperty<String>(
          BigInt.from(9005),
          PbtOptions(numTests: 400, seed: BigInt.from(9005)),
          (rng) => validProgram().sample(rng),
          (input) {
            final p = tryParseTwig(input);
            if (p == null) return false;
            return allPositions(p).every((pos) => pos.$1 >= 1 && pos.$2 >= 1);
          },
        ),
      );
    });

    test('quote forms collapse without quote residue', () {
      check(
        'quote-collapse',
        checkProperty<String>(
          BigInt.from(9006),
          PbtOptions(numTests: 400, seed: BigInt.from(9006)),
          (rng) => validProgram().sample(rng),
          (input) {
            final p = tryParseTwig(input);
            if (p == null) return false;
            return allExprs(p)
                .whereType<SymLit>()
                .every((s) => s.name.isNotEmpty && !s.name.startsWith("'"));
          },
        ),
      );
    });

    test('parsed names always occur in the source', () {
      check(
        'name-provenance',
        checkProperty<String>(
          BigInt.from(9007),
          PbtOptions(numTests: 400, seed: BigInt.from(9007)),
          (rng) => validProgram().sample(rng),
          (input) {
            final p = tryParseTwig(input);
            if (p == null) return false;
            return allNames(p).every(input.contains);
          },
        ),
      );
    });

    test('declaration emission never throws', () {
      check(
        'emit-total',
        checkProperty<String>(
          BigInt.from(9008),
          PbtOptions(numTests: 400, seed: BigInt.from(9008)),
          (rng) => hostileTwig(0, 60).sample(rng),
          (input) {
            final p = tryParseTwig(input);
            if (p == null) return true;
            emitTypeDeclarations(p);
            return true;
          },
        ),
      );
    });
  });
}
