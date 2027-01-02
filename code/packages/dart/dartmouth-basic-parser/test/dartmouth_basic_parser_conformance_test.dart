import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_dartmouth_basic_lexer/dartmouth_basic_lexer.dart';
import 'package:coding_adventures_dartmouth_basic_parser/dartmouth_basic_parser.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:crypto/crypto.dart';
import 'package:test/test.dart';

const int _maxCorpusBytes = 1048576;
const int _readChunkBytes = 16384;
const String _corpusPath =
    '../../../specs/fixtures/dartmouth-basic-v1/cases.json';
const String _tokensGrammarPath =
    '../../../grammars/dartmouth_basic/dartmouth_basic.tokens';
const String _parserGrammarPath =
    '../../../grammars/dartmouth_basic/dartmouth_basic.grammar';

List<int> _readBoundedBytes(String path) {
  final raf = File(path).openSync();
  try {
    final builder = BytesBuilder(copy: false);
    var total = 0;
    while (true) {
      final chunk = raf.readSync(_readChunkBytes);
      if (chunk.isEmpty) break;
      total += chunk.length;
      if (total > _maxCorpusBytes) {
        throw StateError('File exceeded bounded read limit.');
      }
      builder.add(chunk);
    }
    return builder.toBytes();
  } finally {
    raf.closeSync();
  }
}

ASTNode? _findFirstRule(ASTNode node, String ruleName) {
  if (node.ruleName == ruleName) return node;
  for (final child in node.children) {
    if (child is ASTNode) {
      final found = _findFirstRule(child, ruleName);
      if (found != null) return found;
    }
  }
  return null;
}

int _countRightNestedPower(ASTNode node) {
  var depth = 0;
  ASTNode? current = node;
  while (current != null && current.ruleName == 'power') {
    depth += 1;
    ASTNode? next;
    for (final child in current.children) {
      if (child is ASTNode && child.ruleName == 'power') {
        next = child;
        break;
      }
    }
    current = next;
  }
  return depth;
}

void main() {
  final rawCorpus = _readBoundedBytes(_corpusPath);
  final corpus = jsonDecode(utf8.decode(rawCorpus)) as Map<String, Object?>;
  final hashes = corpus['grammar_sha256']! as Map<String, Object?>;
  final cases = (corpus['cases']! as List<Object?>)
      .map((entry) => entry! as Map<String, Object?>)
      .toList();

  test('grammar SHA-256 digests match pinned dartmouth-basic-v1 provenance',
      () {
    expect(corpus['version'], equals(1));
    expect(cases.length, greaterThanOrEqualTo(25));

    final tokensDigest =
        sha256.convert(_readBoundedBytes(_tokensGrammarPath)).toString();
    final grammarDigest =
        sha256.convert(_readBoundedBytes(_parserGrammarPath)).toString();

    expect(tokensDigest, equals(dartmouthBasicTokensSha256));
    expect(grammarDigest, equals(dartmouthBasicGrammarSha256));
    expect(hashes['tokens'], equals(dartmouthBasicTokensSha256));
    expect(hashes['grammar'], equals(dartmouthBasicGrammarSha256));
  });

  for (final vector in cases) {
    final id = vector['id']! as String;
    final source = vector['source']! as String;
    final outcome = vector['outcome']! as String;
    final skipLexerCheck = vector['skip_lexer_check'] as bool? ?? false;

    test('conformance[$id]', () {
      if (outcome == 'error') {
        final expectedKind = vector['error_kind']! as String;
        expect(
          () => parseDartmouthBasic(source),
          throwsA(
            isA<DartmouthBasicParseException>().having(
              (e) => e.kind.name,
              'kind',
              expectedKind,
            ),
          ),
        );
        return;
      }

      if (!skipLexerCheck && vector.containsKey('expected_tokens')) {
        final tokens = tokenizeDartmouthBasic(source);
        final expectedTokens = (vector['expected_tokens']! as List<Object?>)
            .map((e) => e! as Map<String, Object?>)
            .toList();
        expect(
          tokens.map((t) => {'type': t.type, 'value': t.value}).toList(),
          equals(expectedTokens),
        );
      }

      final ast = parseDartmouthBasic(source);
      if (vector.containsKey('expected_root')) {
        expect(ast.ruleName, equals(vector['expected_root']));
      }
      if (vector.containsKey('expected_line_count')) {
        final lineCount = ast.children
            .where((c) => c is ASTNode && c.ruleName == 'line')
            .length;
        expect(lineCount, equals(vector['expected_line_count']));
      }
      if (vector.containsKey('expected_stmt_rule')) {
        final stmtRule = vector['expected_stmt_rule']! as String;
        expect(_findFirstRule(ast, stmtRule), isNotNull);
      }
      if (vector['check_right_assoc_power'] == true) {
        final powerNode = _findFirstRule(ast, 'power');
        expect(powerNode, isNotNull);
        expect(_countRightNestedPower(powerNode!), equals(3));
      }
    });
  }
}
