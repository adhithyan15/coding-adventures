/// #18814 — differential tests: the linear fusion passes against the
/// quadratic ones they replaced, plus the engine-trace and heredoc-tag
/// removal differentials.
///
/// Mirrors `differential_tests.rs`. The production pipeline
/// ([RubyLexer.runEraTokenFusions]) and the reference pipeline
/// ([refApplyEraTokenFusions], in `reference_passes.dart`) must agree
/// after every step, on three input families: the vendored string
/// literals of the reference `lib.rs`, the vendored Ruby corpus files,
/// and seeded fragment soups.
///
/// Fixture regeneration: `tool/regen_fixtures.dart` re-harvests
/// `lib_rs_literals.json` from the reference sources and re-copies the
/// corpus. Lane tests never read outside the package.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

import 'harvester.dart';
import 'reference_passes.dart';
import 'test_support.dart';

// ---------------------------------------------------------------------------
// The string-literal harvester.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Fixtures.
// ---------------------------------------------------------------------------

/// Vendored, sorted, deduped string literals of the reference `lib.rs`.
List<String> libRsLiterals() =>
    (jsonDecode(File('test/fixtures/lib_rs_literals.json').readAsStringSync())
            as List)
        .cast<String>();

/// Vendored Ruby corpus files: `(name, source)` in sorted path order.
List<(String, String)> corpusFiles() {
  final dir = Directory('test/fixtures/corpus');
  final paths = dir
      .listSync(recursive: true)
      .whereType<File>()
      .where((f) => f.path.endsWith('.rb'))
      .map((f) => f.path)
      .toList()
    ..sort();
  return [
    for (final p in paths) (p, File(p).readAsStringSync()),
  ];
}

// ---------------------------------------------------------------------------
// Seeded fragment soups.
// ---------------------------------------------------------------------------

const List<String> fragments = [
  '0',
  'x1F',
  'b101',
  'o17',
  'd10',
  'xZZ',
  '0x1F',
  '1',
  '5',
  '1_000',
  '.',
  'e',
  'E',
  'e10',
  'E5',
  '1.5',
  '1e+3',
  '2.5e-3',
  '..',
  '...',
  '>',
  '>=',
  '>>',
  '>>=',
  '<',
  '<<',
  '<=',
  '=',
  '+',
  '-',
  '*',
  '/',
  '%',
  '**',
  '&',
  '|',
  '^',
  '||',
  '&&',
  '->',
  '&.',
  'r',
  'i',
  '2r',
  '3i',
  '(',
  ')',
  '[',
  ']',
  '{',
  '}',
  ',',
  ';',
  ':',
  '::',
  'a',
  'b',
  'foo',
  'puts',
  'x',
  '_1',
  '_2',
  'if',
  'unless',
  'while',
  'until',
  'end',
  'do',
  '|x|',
  'then',
  'else',
  'begin',
  'rescue',
  'super',
  'yield',
  'return',
  'nil',
  'true',
  'def',
  '"s"',
  "'t'",
  ':sym',
  '%w[a b]',
  'x = <<A',
  '(<<A',
  ',<<~B',
  'x = <<-A',
  '\nA\n',
  '\n  B\n',
  '\nbody\n',
  ' ',
  ' ',
  ' ',
  '\t',
  '\n',
  '\n',
  '\n\n',
];

/// 64-bit LCG with Knuth's MMIX constants (BigInt state: Dart ints
/// are 64-bit signed, so the unsigned wrap needs the extra room).
class _Lcg {
  _Lcg(int seed) : _s = BigInt.from(seed);
  BigInt _s;
  static final _mask = (BigInt.one << 64) - BigInt.one;
  int next() {
    _s = (_s * BigInt.from(6364136223846793005) +
            BigInt.from(1442695040888963407)) &
        _mask;
    return (_s >> 33).toInt();
  }

  int below(int n) => next() % n;
}

String soup(int seed) {
  final rng = _Lcg(seed);
  final len = 1 + rng.below(40);
  final out = StringBuffer();
  for (var k = 0; k < len; k++) {
    out.write(fragments[rng.below(fragments.length)]);
  }
  return out.toString();
}

// ---------------------------------------------------------------------------
// The pipelines.
// ---------------------------------------------------------------------------

/// One step's view of a lexer: the step name, the tokens and the
/// whitespace flags right after it ran.
typedef _Snapshot = (String, List<Token>, List<bool>);

/// Two scratch lexers per era — one for each pipeline — reloaded with
/// each input's pre-fusion stream.
class _Pipelines {
  _Pipelines()
      : byEra = [
          for (final era in eraVersions) (era, RubyLexer(era), RubyLexer(era)),
        ];

  final List<(String, RubyLexer, RubyLexer)> byEra;

  /// Run both pipelines on [pre] under [era] (production first).
  (List<_Snapshot>, List<_Snapshot>) run(
      (List<Token>, List<bool>) pre, String era) {
    final entry = byEra.firstWhere((e) => e.$1 == era);
    final prod = entry.$2;
    final ref = entry.$3;
    prod.tokens = pre.$1;
    prod.whitespaceBeforeToken = pre.$2;
    ref.tokens = pre.$1;
    ref.whitespaceBeforeToken = pre.$2;
    final prodSteps = <_Snapshot>[];
    prod.runEraTokenFusions((name, lx) {
      prodSteps
          .add((name, List.of(lx.tokens), List.of(lx.whitespaceBeforeToken)));
    });
    final refSteps = <_Snapshot>[];
    refApplyEraTokenFusions(ref, (name, lx) {
      refSteps
          .add((name, List.of(lx.tokens), List.of(lx.whitespaceBeforeToken)));
    });
    return (prodSteps, refSteps);
  }
}

/// Tallies across a whole run, proving it was not vacuous.
class _Tally {
  int inputs = 0;
  int refused = 0;

  /// Step name → runs on which that step removed tokens.
  final Map<String, int> fused = {};
}

void main() {
  test('harvester reads escapes and raw strings', () {
    const src = 'let a = "x\\n\\t\\"q\\"\\\\"; // "not this"\n'
        '        let b = r#"raw "quoted""#; let c = \'"\'; let d: &\'static str = "\\u{41}\\x42";\n'
        '        let e = "joined \\\n'
        '                 line";';
    expect(
        rustStringLiterals(src),
        equals([
          'x\n\t"q"\\',
          'raw "quoted"',
          'AB',
          'joined line',
        ]));
  });

  test('soup generator matches the reference sequence', () {
    expect(fragments.length, equals(97));
    expect(soup(0), equals(',5>11e+3buntilbegin'));
    expect(soup(1), equals('return 1.5o17_2whileb rbegin+beginyield:sym:sym'));
    expect(
        soup(2),
        equals(
            'b101\'t\'.*1_0000x1F2.5e-3)puts::-truee10+0(<<AE\nA\nruntilend'));
    expect(soup(999),
        equals('defdefsuper\ttrueuntilbxZZ_2 \nbody\n\n  B\nE5.|(<<Aend|E'));
  });

  /// Compare the two pipelines on one input under each era.
  void assertSame(String source, List<String> eras, _Pipelines pipes,
      _Tally tally, String where) {
    tally.inputs += 1;
    final pre = prefusion(source);
    if (pre == null) {
      tally.refused += 1;
      return;
    }
    for (final era in eras) {
      final (prodSteps, refSteps) = pipes.run(pre, era);
      expect([for (final s in prodSteps) s.$1],
          equals([for (final s in refSteps) s.$1]),
          reason:
              'step order differs (era $era, $where ${debugSource(source)})');
      var before = pre.$1.length;
      for (var k = 0; k < prodSteps.length; k++) {
        final name = prodSteps[k].$1;
        expect(prodSteps[k].$2, equals(refSteps[k].$2),
            reason: '#18814: `$name` changed the tokens '
                '(era $era, $where ${debugSource(source)})');
        expect(prodSteps[k].$3, equals(refSteps[k].$3),
            reason: '#18814: `$name` changed the whitespace flags '
                '(era $era, $where ${debugSource(source)})');
        if (prodSteps[k].$2.length < before) {
          tally.fused[name] = (tally.fused[name] ?? 0) + 1;
        }
        before = prodSteps[k].$2.length;
      }
    }
  }

  const fusedPasses = [
    'fuse_range_ops',
    'fuse_radix_integers',
    'fuse_float_literals',
    'fuse_right_shifts',
    'fuse_compound_assigns',
    'fuse_lambda_arrow',
    'fuse_numeric_suffixes',
    'fuse_safe_nav',
  ];

  test('linear passes match reference on lib rs test inputs', () {
    final inputs = libRsLiterals();
    expect(inputs.length, greaterThan(500),
        reason: 'harvested only ${inputs.length} literals');
    final pipes = _Pipelines();
    final tally = _Tally();
    for (final src in inputs) {
      assertSame(src, eraVersions, pipes, tally, 'literal');
    }
    // ignore: avoid_print
    print('#18814 differential (lib.rs literals): ${tally.inputs} inputs x '
        'every era, ${tally.refused} refused, fusions: ${tally.fused}');
    for (final pass in fusedPasses) {
      expect(tally.fused[pass] ?? 0, greaterThan(0),
          reason: '#18814 differential never exercised a fusion in `$pass`');
    }
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('linear passes match reference on ruby corpora', () {
    final files = corpusFiles();
    expect(files.length, greaterThanOrEqualTo(40),
        reason: 'found only ${files.length} corpus files');
    final pipes = _Pipelines();
    final tally = _Tally();
    for (final (_, src) in files) {
      assertSame(src, eraVersions, pipes, tally, 'corpus');
    }
    // ignore: avoid_print
    print('#18814 differential (corpora, ${files.length} files): '
        '${tally.inputs} inputs x every era, ${tally.refused} refused, '
        'fusions: ${tally.fused}');
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('linear passes match reference on fragment soups', () {
    const soups = 1000;
    final pipes = _Pipelines();
    final tally = _Tally();
    for (var seed = 0; seed < soups; seed++) {
      assertSame(soup(seed), eraVersions, pipes, tally, 'soup $seed');
    }
    // ignore: avoid_print
    print('#18814 differential (soups): ${tally.inputs} inputs x every '
        'era, ${tally.refused} refused, fusions: ${tally.fused}');
    for (final pass in fusedPasses) {
      expect(tally.fused[pass] ?? 0, greaterThan(10),
          reason:
              '#18814 soups exercised `$pass` only ${tally.fused[pass]} times');
    }
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('dropping the engine trace never changes the stream', () {
    final inputs = <String>[
      ...libRsLiterals(),
      for (final (_, src) in corpusFiles()) src,
      for (var seed = 0; seed < 100; seed++) soup(seed),
    ];
    for (final src in inputs) {
      final a = _lexWithTraceLimit(src, 1);
      final b = _lexWithTraceLimit(src, 0x7FFFFFFFFFFFFFFF);
      expect(a.$1, equals(b.$1),
          reason: 'trace limit changed the error for ${debugSource(src)}');
      expect(a.$2, equals(b.$2),
          reason:
              'dropping the engine trace changed the lexing of ${debugSource(src)}');
      expect(a.$3, equals(b.$3),
          reason: 'trace limit changed diagnostics for ${debugSource(src)}');
    }
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('batched heredoc tag removal matches reference', () {
    final inputs = <String>[
      ..._heredocInputs(),
      ...libRsLiterals(),
      for (final (_, src) in corpusFiles()) src,
      for (var seed = 0; seed < 1000; seed++) soup(seed),
    ];
    var withHeredocs = 0;
    for (final src in inputs.where((s) => s.contains('<<'))) {
      final prod = _wholeLex(src, '3.3', false);
      final ref = _wholeLex(src, '3.3', true);
      expect(prod.$1, equals(ref.$1),
          reason: '#18814: heredoc tag removal changed the error of '
              '${debugSource(src)}');
      expect(prod.$2, equals(ref.$2),
          reason: '#18814: heredoc tag removal changed the lexing of '
              '${debugSource(src)}');
      expect(prod.$3, equals(ref.$3),
          reason: '#18814: heredoc tag removal changed the flags of '
              '${debugSource(src)}');
      expect(prod.$4, equals(ref.$4),
          reason: '#18814: heredoc tag removal changed diagnostics of '
              '${debugSource(src)}');
      if (prod.$1 == null &&
          prod.$2!
              .any((t) => t.value.startsWith('<<') && t.value.contains('\n'))) {
        withHeredocs += 1;
      }
    }
    expect(withHeredocs, greaterThan(50),
        reason: 'only $withHeredocs inputs had a heredoc');
  }, timeout: const Timeout(Duration(minutes: 10)));
}

/// Debug rendering of a differential input.
String debugSource(String src) =>
    '"${src.replaceAll('\\', '\\\\').replaceAll('\n', '\\n').replaceAll('\r', '\\r')}"';

/// Lex [source] to completion with the engine trace dropped after
/// every [limit] steps: `(error, tokens, diagnostics)`.
(String?, List<Token>?, List<Diagnostic>) _lexWithTraceLimit(
    String source, int limit) {
  final lexer = RubyLexer('3.3');
  lexer.engineTraceLimit = limit;
  try {
    lexer.push(source);
  } on RubyLexError catch (e) {
    return (e.toString(), null, List.of(lexer.diagnostics));
  }
  try {
    lexer.finish();
  } on String catch (e) {
    return (e, null, List.of(lexer.diagnostics));
  }
  return (null, lexer.drainTokens(), List.of(lexer.diagnostics));
}

/// Lex [source] under [era] from start to finish: `(error, tokens,
/// whitespace flags, diagnostics)`.
(String?, List<Token>?, List<bool>?, List<Diagnostic>?) _wholeLex(
    String source, String era, bool reference) {
  final lexer = RubyLexer(era);
  lexer.referenceHeredocs = reference;
  try {
    lexer.push(source);
  } on RubyLexError catch (e) {
    return (e.toString(), null, null, null);
  }
  try {
    lexer.finish();
  } on String catch (e) {
    return (e, null, null, null);
  }
  final tokens = lexer.drainTokens();
  return (
    null,
    tokens,
    List.of(lexer.whitespaceBeforeToken),
    List.of(lexer.diagnostics)
  );
}

/// Inputs that put many heredocs, of every variant, in many positions.
List<String> _heredocInputs() {
  final v = <String>[
    'x = <<A\nbody\nA\nputs x\n',
    'foo(<<A, <<B)\na\nA\nb\nB\nx&.y\n',
    'foo(<<A,<<A,<<A)\nA\nA\nA\n1..2\n',
    'a = <<~X\n    one\n  two\n  X\nb = <<-Y\n  y\n  Y\nc = 1.5e-3\n',
    'x = <<A\nunterminated\n',
    'x = <<A; y = <<B\nA\nB\nf = ->(z) { z }\n',
    'x = <<END\nEND\na >>= 2\n',
  ];
  for (final k in [1, 2, 3, 7, 50]) {
    v.add('foo(${'<<A,' * k}1)\n${'A\n' * k}x&.y\n');
  }
  return v;
}
