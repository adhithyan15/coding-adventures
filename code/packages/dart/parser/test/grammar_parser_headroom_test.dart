/// The stack-headroom check behind `maxFrameDepth` (issue #22210).
///
/// `maxFrameDepth` claims that the parser can hold four times its frame
/// limit before the Dart VM's default stack overflows. This test re-measures
/// that on every run, so a change that makes the parser's frames bigger (or a
/// platform with bigger frames) fails here instead of in production.
///
/// How
/// ---
///
/// The parser has no switch that lifts its limits, on purpose. So the test
/// writes a copy of `lib/src/grammar_parser.dart` with the three limits set
/// to 2^40 and a high-water mark on the frame counter, plus a small probe
/// program, under this package's own `.dart_tool/` directory, and runs the
/// probe in a FRESH `dart` process per grammar shape. A fresh process matters:
/// it runs unoptimized code, whose frames are the largest; a warmed-up
/// process goes deeper and would flatter the result.
///
/// For each shape the probe parses nesting 2 and 3 to learn how many frame
/// units one level costs, picks the nesting that needs at least
/// `4 * maxFrameDepth` units, parses that once, and reports whether the stack
/// held. The shapes are the ones in the `maxFrameDepth` table: the widest
/// frame of every element kind, a chain of rules, and left recursion.
@TestOn('vm')
library;

import 'dart:io';

import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

/// The probe program. It imports the lifted copy as `variant.dart`.
const String _probeSource = r'''
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_lexer/lexer.dart';

import 'variant.dart';

Token t(String type, String value) =>
    Token(type: type, value: value, line: 1, column: 1);

List<Token> parens(int n) => [
      for (var i = 0; i < n; i++) t('LPAREN', '('),
      t('NUMBER', '1'),
      for (var i = 0; i < n; i++) t('RPAREN', ')'),
      t('EOF', ''),
    ];

List<Token> leftNested(int n) => [
      for (var i = 0; i < n; i++) ...[
        t('NUMBER', '1'),
        t('PLUS', '+'),
        t('LPAREN', '('),
      ],
      t('NUMBER', '1'),
      for (var i = 0; i < n; i++) t('RPAREN', ')'),
      t('EOF', ''),
    ];

String wrap(String open, String close, int times) {
  var body = 'expr';
  for (var i = 0; i < times; i++) {
    body = '$open $body $close';
  }
  return body;
}

ParserGrammar wrapped(String open, String close, {String tail = ''}) =>
    parseParserGrammar(
        'expr = LPAREN ${wrap(open, close, 200)} $tail RPAREN | NUMBER ;');

void main(List<String> args) {
  final shape = args[0];
  final target = int.parse(args[1]);
  var tokens = parens;
  late final ParserGrammar grammar;
  switch (shape) {
    case 'paren':
      grammar = parseParserGrammar('expr = LPAREN expr RPAREN | NUMBER ;');
    case 'group':
      grammar = wrapped('(', ')');
    case 'optional':
      grammar = wrapped('[', ']');
    case 'sequence':
      grammar = wrapped('(', '[ COMMA ] )');
    case 'alternation':
      grammar = wrapped('(', '| COMMA )');
    case 'repetition':
      grammar = wrapped('{', 'COMMA }');
    case 'one-or-more':
      grammar = wrapped('{', '}+');
    case 'separated':
      grammar = wrapped('{', '// COMMA }+');
    case 'lookahead':
      grammar = wrapped('&', '', tail: 'expr');
    case 'rule-chain':
      grammar = parseParserGrammar('expr = LPAREN c1 RPAREN | NUMBER ; '
          '${[for (var i = 1; i < 50; i++) 'c$i = c${i + 1} ;'].join(' ')} '
          'c50 = expr ;');
    case 'left-recursion':
      grammar = parseParserGrammar(
          'expr = expr PLUS term | term ; term = LPAREN expr RPAREN | NUMBER ;');
      tokens = leftNested;
    default:
      throw ArgumentError(shape);
  }

  int highWater(int n) {
    final parser = GrammarParser(tokens(n), grammar);
    try {
      parser.parse();
    } on GrammarParseError {
      // Some shapes do not match the input; the descent still happened.
    }
    return parser.debugMaxFrames;
  }

  final perLevel = highWater(3) - highWater(2);
  final n = 3 + ((target - highWater(3)) / perLevel).ceil();
  final parser = GrammarParser(tokens(n), grammar);
  try {
    parser.parse();
  } on StackOverflowError {
    print('overflow ${parser.debugFrames}');
    return;
  } on GrammarParseError {
    // As above: a non-matching input still descended all the way.
  }
  print('held ${parser.debugMaxFrames} $n');
}
''';

/// The lifted copy of the parser: every limit at 2^40, the counters exposed,
/// and a high-water mark on the frame counter. Fails loudly if the source no
/// longer has the shape this relies on.
String _liftedParser(String source) {
  var lifted = source;
  void replace(Pattern from, String to) {
    final next = lifted.replaceFirst(from, to);
    if (next == lifted) {
      throw StateError(
          'headroom test: grammar_parser.dart no longer has $from');
    }
    lifted = next;
  }

  replace("import 'ast.dart';",
      "import 'package:coding_adventures_parser/src/ast.dart';");
  for (final name in ['defaultMaxDepth', 'maxDepthCeiling', 'maxFrameDepth']) {
    replace(RegExp('^const int $name = [^;]+;', multiLine: true),
        'const int $name = 1 << 40;');
  }
  replace('  int _frames = 0;\n', '''
  int _frames = 0;
  int _maxFrames = 0;
  int get debugFrames => _frames;
  int get debugMaxFrames => _maxFrames;
''');
  replace('    _frames += cost;\n', '''
    _frames += cost;
    if (_frames > _maxFrames) _maxFrames = _frames;
''');
  return lifted;
}

void main() {
  const shapes = [
    'paren',
    'group',
    'optional',
    'sequence',
    'alternation',
    'repetition',
    'one-or-more',
    'separated',
    'lookahead',
    'rule-chain',
    'left-recursion',
  ];
  const target = 4 * maxFrameDepth;

  late final Directory workDir;
  late final String packageConfig;

  setUpAll(() {
    // Under this package's own `.dart_tool/` (git-ignored, owned by whoever
    // runs the tests), never a shared temporary directory: the test runs
    // code it writes, so nobody else may be able to swap it in between.
    final root = Directory.current.path;
    packageConfig = '$root/.dart_tool/package_config.json';
    if (!File(packageConfig).existsSync()) {
      fail('run `dart pub get` first: $packageConfig is missing');
    }
    workDir = Directory('$root/.dart_tool/grammar_parser_headroom');
    workDir.createSync(recursive: true);
    final source = File('$root/lib/src/grammar_parser.dart').readAsStringSync();
    File('${workDir.path}/variant.dart')
        .writeAsStringSync(_liftedParser(source));
    File('${workDir.path}/probe.dart').writeAsStringSync(_probeSource);
  });

  test(
    'every shape holds four times maxFrameDepth on a fresh default stack',
    () async {
      // Four processes at a time: each is independent, and a process's stack
      // does not depend on how many others are running.
      final results = <String, String>{};
      for (var i = 0; i < shapes.length; i += 4) {
        final batch = shapes.skip(i).take(4);
        final outputs = await Future.wait(batch.map((shape) async {
          final run = await Process.run(Platform.resolvedExecutable, [
            '--packages=$packageConfig',
            '${workDir.path}/probe.dart',
            shape,
            '$target',
          ]);
          if (run.exitCode != 0) {
            return 'exit ${run.exitCode}: ${run.stderr}';
          }
          return (run.stdout as String).trim();
        }));
        results.addAll(Map.fromIterables(batch, outputs));
      }
      for (final MapEntry(key: shape, value: output) in results.entries) {
        final fields = output.split(' ');
        expect(fields.first, equals('held'),
            reason: '$shape overflowed before ${4}x maxFrameDepth '
                '($target frame units): $output');
        expect(int.parse(fields[1]), greaterThanOrEqualTo(target),
            reason: '$shape did not reach the target: $output');
      }
    },
    timeout: const Timeout(Duration(minutes: 3)),
  );
}
