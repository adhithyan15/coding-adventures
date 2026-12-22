import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_typescript_parser/coding_adventures_typescript_parser.dart';
import 'package:crypto/crypto.dart';
import 'package:test/test.dart';

const int _maxFixtureBytes = 2097152; // 2 MB ceiling

const Map<String, String> _expectedGrammarSha256 = <String, String>{
  'typescript':
      '6e231c7ad4b784a457a85e76473a4b4c082dc50904580d59ec2a1c76fad484ae',
  'ts1.0': '4a1026d89b57e28fbc1604ac056a0a98c59467854182fc76194118320c908e7c',
  'ts2.0': '69889e039de2e10272523d0d863d26704ddd456a03f133f87f9dbbd528a4061f',
  'ts3.0': 'c61131849cea2c9163868aab8c3e02dcaea70f51da1b76000895725f3e6f799d',
  'ts4.0': '715a0cc028b96429597a379879e004060473c4deb96842c6bd40bd2dddf99b49',
  'ts5.0': '06ecfeaf2c98b8abfa80ddc2de3d087ba9f76d3c6a9e84c85ebca1fd7da26502',
  'ts5.8': '27c162d477feb34f28afb16203676da993d8e46d311fc8adfed78268442d1ba3',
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
  group('TypeScript Parser Conformance', () {
    test('Canonical cases replay from language-frontends-v1 cases.json', () {
      final casesData = _loadBoundedJson(
        'code/specs/fixtures/language-frontends-v1/cases.json',
      );
      final cases = (casesData['cases'] as List<dynamic>)
          .cast<Map<String, dynamic>>()
          .where((c) => c['family'] == 'typescript')
          .toList();

      expect(
        cases,
        isNotEmpty,
        reason: 'Expected at least one canonical TypeScript case',
      );

      for (final testCase in cases) {
        final caseId = testCase['id'] as String;
        final source = testCase['source'] as String;
        final version = testCase['version'] as String;
        final outcome = testCase['outcome'] as String;

        if (outcome == 'ok') {
          final parser = createTypescriptParser(source, version: version);
          final ast = parser.parse();
          final projected = _projectAst(ast, parser.tokens);
          final expectedAst = testCase['ast'] as Map<String, dynamic>;

          expect(
            projected,
            equals(expectedAst),
            reason: 'AST mismatch for case $caseId',
          );

          // Verify parseTypescript and parseTypescriptTokens
          final astFromSource = parseTypescript(source, version: version);
          expect(
            _projectAst(astFromSource, parser.tokens),
            equals(expectedAst),
          );

          final astFromTokens = parseTypescriptTokens(
            parser.tokens,
            version: version,
          );
          expect(
            _projectAst(astFromTokens, parser.tokens),
            equals(expectedAst),
          );
        } else {
          expect(
            () => parseTypescript(source, version: version),
            throwsA(isA<TypescriptParseException>()),
            reason: 'Expected syntax error for case $caseId',
          );
        }
      }
    });

    test('Grammar SHA-256 matches manifest entry for all 7 editions', () {
      final grammarsData = _loadBoundedJson(
        'code/specs/fixtures/language-frontends-v1/grammars.json',
      );
      final grammars = (grammarsData['grammars'] as List<dynamic>)
          .cast<Map<String, dynamic>>()
          .where((g) => g['family'] == 'typescript' && g['kind'] == 'grammar')
          .toList();

      expect(grammars, hasLength(7));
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
        'Pre-compiled grammar rules are loaded and valid across all 7 editions',
        () {
      for (final version in supportedTypescriptParserVersions) {
        final grammar = loadTypescriptParserGrammar(version: version);
        expect(grammar.rules, isNotEmpty);
        expect(grammar.rules.first.name, equals('program'));
      }
    });
  });
}
