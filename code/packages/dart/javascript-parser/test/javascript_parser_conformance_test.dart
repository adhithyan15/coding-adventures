import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_javascript_parser/coding_adventures_javascript_parser.dart';
import 'package:crypto/crypto.dart';
import 'package:test/test.dart';

const int _maxFixtureBytes = 2097152; // 2 MB ceiling

const Map<String, String> _expectedGrammarSha256 = <String, String>{
  'javascript':
      'feea9524e2dcd71f05823fac61f49003841322c81e799b598a81c882ad1b120d',
  'es1': '55350425c4bb284f6e7ad8277a9168357bba7f4e50036a4cd0cdbbc45a35d5a5',
  'es3': '370dc33602ac3aa93758fdf8d1aca57268bf293dfd9d9c8f6a18811145067ef4',
  'es5': '1dd6b2d694eadb12564d37bbf9d81af1d4d48451e371743cd497ee9a5852fe4d',
  'es2015': '18178b0cff14104eb0a1d6a098a96fb5e1e75aad9c2fcb6d6fb52905343f1a52',
  'es2016': 'e7643e42f4d15b191385166948fb1297e28a062fb07b5d853d8e630cc2741958',
  'es2017': '6d19335434b79c6ee07b5191af1102d3cbfd8d41f34847c3be85f9ce090a6a4c',
  'es2018': 'c3be3d8f9d193a627baca1340100affe1ffab967f4ae5ef3af7cde6ce70eeeed',
  'es2019': 'f0d2994817c6fae7e649a65c63578b9cda325615aa73220bf8db17403966a0de',
  'es2020': '6509e60e12ef802116b0fd868d9151d0ad1a76efff1232b67e7fe35cb6ce9ecf',
  'es2021': 'a4234aa092c5884052f0a4e6a0775cd1356b16ed2216c57cc809e9d99f6fdd88',
  'es2022': '058cb10ff0d7f0584da6847617e0f0daa6143f505f37de71c757b3e81d3dc76b',
  'es2023': '661fbaa6421de334c46f74f57aaaaa7f88de60acf1f15b30c30f33764f6f9fc8',
  'es2024': 'a2e000f1cac291814490b1715c70d949d8d55c43bc35299bdd817933125f9af0',
  'es2025': 'df50b64dc7f2bacef539633179c5abb16da1074ac7ddb8a423ad3ede08b48988',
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

Map<String, dynamic> _projectAst(Object node, List<Token> tokens) {
  if (node is Token) {
    final index = tokens.indexWhere((t) => identical(t, node));
    final tokenIndex = index >= 0 ? index : tokens.indexOf(node);
    return <String, dynamic>{'token': tokenIndex};
  }
  if (node is ASTNode) {
    return <String, dynamic>{
      'rule': node.ruleName,
      'children': node.children.map((c) => _projectAst(c, tokens)).toList(),
    };
  }
  throw StateError('Unexpected AST node type: $node');
}

void main() {
  group('JavaScript Parser Conformance', () {
    test('Canonical cases replay from language-frontends-v1 cases.json', () {
      final casesData = _loadBoundedJson(
        'code/specs/fixtures/language-frontends-v1/cases.json',
      );
      final cases = (casesData['cases'] as List<dynamic>)
          .cast<Map<String, dynamic>>()
          .where((c) => c['family'] == 'javascript')
          .toList();

      expect(
        cases,
        isNotEmpty,
        reason: 'Expected at least one canonical JavaScript case',
      );

      for (final testCase in cases) {
        final caseId = testCase['id'] as String;
        final source = testCase['source'] as String;
        final version = testCase['version'] as String?;
        final outcome = testCase['outcome'] as String;

        if (outcome == 'ok') {
          final parser = createJavascriptParser(source, version: version);
          final ast = parser.parse();
          final projected = _projectAst(ast, parser.tokens);
          final expectedAst = testCase['ast'] as Map<String, dynamic>;

          expect(
            projected,
            equals(expectedAst),
            reason: 'AST mismatch for case $caseId',
          );

          final astFromSource = parseJavascript(source, version: version);
          expect(
            _projectAst(astFromSource, parser.tokens),
            equals(expectedAst),
          );

          final astFromTokens = parseJavascriptTokens(
            parser.tokens,
            version: version,
          );
          expect(
            _projectAst(astFromTokens, parser.tokens),
            equals(expectedAst),
          );
        } else {
          expect(
            () => parseJavascript(source, version: version),
            throwsA(isA<JavascriptParseException>()),
            reason: 'Expected syntax error for case $caseId',
          );
        }
      }
    });

    test('Grammar SHA-256 matches manifest entry for all 15 editions', () {
      final grammarsData = _loadBoundedJson(
        'code/specs/fixtures/language-frontends-v1/grammars.json',
      );
      final grammars = (grammarsData['grammars'] as List<dynamic>)
          .cast<Map<String, dynamic>>()
          .where((g) => g['family'] == 'javascript' && g['kind'] == 'grammar')
          .toList();

      expect(grammars, hasLength(15));
      for (final entry in grammars) {
        final version = entry['version'] as String;
        final expectedHash = _expectedGrammarSha256[version];
        expect(expectedHash, isNotNull,
            reason: 'Unknown version in manifest: $version');
        expect(entry['sha256'], equals(expectedHash));

        final grammarBytes = _loadBoundedBytes(entry['path'] as String);
        final computedSha256 = sha256.convert(grammarBytes).toString();
        expect(computedSha256, equals(expectedHash));
      }
    });

    test(
        'Pre-compiled grammar rules are loaded and valid across all 15 editions',
        () {
      for (final version in supportedJavascriptParserVersions) {
        final grammar = loadJavascriptParserGrammar(version: version);
        expect(grammar.rules, isNotEmpty);
        expect(grammar.rules.first.name, equals('program'));
      }
    });
  });
}
