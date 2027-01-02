import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_javascript_lexer/coding_adventures_javascript_lexer.dart';
import 'package:crypto/crypto.dart';
import 'package:test/test.dart';

const int _maxFixtureBytes = 2097152; // 2 MB ceiling

const Map<String, String> _expectedTokensSha256 = <String, String>{
  'javascript':
      'c50106f728a03c2c1e8632e4a0756cd49c51ee2b6bc2386235509b8bf9b75de5',
  'es1': '2b862548a1529153cfdc3348a3354f71a87864ee7139929bc681d729b2be374d',
  'es3': '2c3871b9a327d89bf14a7e0bd6cbb7544b7c229acbbee39c70e889a6eddcc035',
  'es5': 'a311babc42b919a81e934546dc8832d90625361e9045b8970ff859c19ae1ade7',
  'es2015': '86566b1c2ec746b4c38d26540538edd1226d0f6528766b6de51881ca4b51b143',
  'es2016': '20fbad79c1d30a845d5fee4476e9c53484c8217dab0ebd90e22fe94e2b6512bd',
  'es2017': '51607bae10525051be62d4e6e1152a8310a8a39e0a5546e4d75f22518739e9af',
  'es2018': 'ae989b2373f5de437f806d7b1c0fe9d7644ab1ee7d3233ca440d3581c21918e6',
  'es2019': 'df0120cb0dd8f79f51e70a9ad416627323c5a6a291ea65a8aee4800243c2719b',
  'es2020': '4565a014bd33e75334e1a8b45c8eb1bee978ba8903488e6d6a9ca70ad6d04dd2',
  'es2021': '15d11e23fba4f3528f787f5e4b58dae04f45fe8f56177132ee23819a9820b2b2',
  'es2022': '32a124e3a0972deae58fd9277571d16f0c8b0088e70cb3df2361374fc001fc00',
  'es2023': '697746ed53239fa4b94d9faf976a7e0b40c6dc4b8302da4297396279a1c45b7b',
  'es2024': '3d6589dd1f31f0813b670b5f1ef70dcf30c68ae40e2aef0ec78a93210d6d61a5',
  'es2025': 'a316985559a7cb6f3fbe7ea2ad40bd39477fb79c30e6437a6bf1937c29105eb5',
};

File _locateFixture(String relativePath) {
  var dir = Directory.current;
  for (var i = 0; i < 6; i++) {
    final candidate = File('${dir.path}/$relativePath');
    if (candidate.existsSync()) {
      return candidate;
    }
    final parent = dir.parent;
    if (parent.path == dir.path) break;
    dir = parent;
  }
  throw StateError('Could not find fixture: $relativePath');
}

List<int> _loadBoundedBytes(String relativePath) {
  final file = _locateFixture(relativePath);
  final raf = file.openSync(mode: FileMode.read);
  try {
    final bytes = raf.readSync(_maxFixtureBytes + 1);
    if (bytes.length > _maxFixtureBytes) {
      throw StateError('Fixture file exceeds byte limit: ${bytes.length}');
    }
    return bytes;
  } finally {
    raf.closeSync();
  }
}

Map<String, dynamic> _loadBoundedJson(String relativePath) {
  final bytes = _loadBoundedBytes(relativePath);
  final content = utf8.decode(bytes);
  return jsonDecode(content) as Map<String, dynamic>;
}

void main() {
  group('JavaScript Lexer Conformance', () {
    test('Canonical cases replay from language-frontends-v1 cases.json', () {
      final casesData = _loadBoundedJson(
          'code/specs/fixtures/language-frontends-v1/cases.json');
      final cases = (casesData['cases'] as List<dynamic>)
          .cast<Map<String, dynamic>>()
          .where((c) => c['family'] == 'javascript')
          .toList();

      expect(cases, isNotEmpty,
          reason: 'Expected at least one canonical JavaScript case');

      for (final testCase in cases) {
        final caseId = testCase['id'] as String;
        final source = testCase['source'] as String;
        final version = testCase['version'] as String?;
        final outcome = testCase['outcome'] as String;

        if (outcome == 'ok') {
          final tokens = tokenizeJavascript(source, version: version);
          final expectedTokens = (testCase['tokens'] as List<dynamic>)
              .cast<Map<String, dynamic>>();

          expect(tokens.length, equals(expectedTokens.length),
              reason: 'Token count mismatch for case $caseId');

          for (var i = 0; i < tokens.length; i++) {
            final tok = tokens[i];
            final exp = expectedTokens[i];
            expect(tok.type, equals(exp['type']),
                reason: 'Token type mismatch at $i in $caseId');
            expect(tok.value, equals(exp['value']),
                reason: 'Token value mismatch at $i in $caseId');
            expect(tok.line, equals(exp['line']),
                reason: 'Token line mismatch at $i in $caseId');
            expect(tok.column, equals(exp['column']),
                reason: 'Token column mismatch at $i in $caseId');
          }
        } else {
          expect(
            () => tokenizeJavascript(source, version: version),
            throwsA(isA<JavascriptLexerException>()),
            reason: 'Expected lexical exception for case $caseId',
          );
        }
      }
    });

    test('Tokens file SHA-256 matches manifest entry for all 15 editions', () {
      final grammarsData = _loadBoundedJson(
          'code/specs/fixtures/language-frontends-v1/grammars.json');
      final grammars = (grammarsData['grammars'] as List<dynamic>)
          .cast<Map<String, dynamic>>()
          .where((g) => g['family'] == 'javascript' && g['kind'] == 'tokens')
          .toList();

      expect(grammars, hasLength(15));
      for (final entry in grammars) {
        final version = entry['version'] as String;
        final expectedHash = _expectedTokensSha256[version];
        expect(expectedHash, isNotNull,
            reason: 'Unknown version in manifest: $version');
        expect(entry['sha256'], equals(expectedHash));

        final tokenBytes = _loadBoundedBytes(entry['path'] as String);
        final computedSha256 = sha256.convert(tokenBytes).toString();
        expect(computedSha256, equals(expectedHash));
      }
    });

    test('Precompiled grammar rules load across all 15 editions', () {
      for (final version in supportedJavascriptVersions) {
        final grammar = loadJavascriptTokenGrammar(version: version);
        expect(grammar.definitions, isNotEmpty);
        expect(grammar.version, equals(1));
      }
    });
  });
}
