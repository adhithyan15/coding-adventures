/// Fuzz campaign for `coding_adventures_language_core` over
/// the in-lane `fuzz` package: hostile collections (cycles,
/// dangling ids, hostile strings) must never throw, must be
/// deterministic, and must Debug hygienically.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_language_core/language_core.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

String _str(Uint8List input, int Function() b, int maxLen) {
  // Small ids plus hostile scalars (C0, DEL, C1, NBSP,
  // U+2028, snowman): never unassigned Cn.
  const hostile = [0x00, 0x01, 0x1f, 0x7f, 0x80, 0x9f, 0x22, 0x5c, 0x0a];
  final len = b() % (maxLen + 1);
  final codes = <int>[];
  for (var i = 0; i < len; i++) {
    final v = b();
    if (v < 180) {
      codes.add(0x61 + (v % 8));
    } else if (v < 214) {
      codes.add(hostile[v % hostile.length]);
    } else if (v < 226) {
      codes.add(0xa0);
    } else if (v < 238) {
      codes.add(0x2028);
    } else {
      codes.add(0x2603);
    }
  }
  return String.fromCharCodes(codes);
}

bool _hygienic(String s) {
  for (final r in s.runes) {
    if (r < 0x20 || (r >= 0x7f && r <= 0x9f)) {
      return false;
    }
  }
  return true;
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  String run() {
    final mark = j;
    j = 0;
    try {
      final lexemes = [
        for (var i = 0, n = b() % 5; i < n; i++)
          Lexeme(
            id: _str(input, b, 3),
            languageId: _str(input, b, 2),
            lemma: _str(input, b, 5),
            transliteration: b() % 2 == 0 ? _str(input, b, 3) : null,
            glosses: [
              for (var k = 0, m = b() % 3; k < m; k++) _str(input, b, 3),
            ],
            tags: [for (var k = 0, m = b() % 2; k < m; k++) _str(input, b, 2)],
          ),
      ];
      final links = [
        for (var i = 0, n = b() % 6; i < n; i++)
          LexemeLink(
            sourceLexemeId: _str(input, b, 3),
            targetLexemeId: _str(input, b, 3),
            relation: LexemeRelation.values[b() % LexemeRelation.values.length],
            note: _str(input, b, 4),
          ),
      ];
      final lessons = [
        for (var i = 0, n = b() % 3; i < n; i++)
          LessonNode(
            id: _str(input, b, 3),
            languageId: _str(input, b, 2),
            title: _str(input, b, 4),
            conceptIds: [
              for (var k = 0, m = b() % 3; k < m; k++) _str(input, b, 3),
            ],
          ),
      ];
      final bindings = [
        for (var i = 0, n = b() % 4; i < n; i++)
          ReviewBinding(
            itemId: _str(input, b, 3),
            engramCardId: _str(input, b, 4),
          ),
      ];
      final collection = LanguageCollection(
        lexemes: lexemes,
        lexemeLinks: links,
        lessonNodes: lessons,
        reviewBindings: bindings,
      );
      cov.recordEdge(32 + (lexemes.length % 16));
      final out = StringBuffer();
      final queries = 1 + (b() % 4);
      for (var i = 0; i < queries; i++) {
        cov.recordEdge(48 + (b() % 8));
        final path = etymologyPath(collection, _str(input, b, 3));
        out.write('p${path.length};');
        final shared = lexemesWithSharedAncestor(collection, _str(input, b, 3));
        out.write('s${shared.length};');
        final cards = reviewCardIdsForLesson(collection, _str(input, b, 3));
        out.write('c${cards.length};');
      }
      final debug = collection.toString();
      if (!_hygienic(debug)) {
        return 'UNHYGIENIC:$debug';
      }
      out.write(debug);
      // Exercise remaining types over hostile strings.
      final dir = WritingDirection.values[b() % 3];
      final kind = ExerciseKind.values[b() % 5];
      out.write(
        LanguageCollection(
          languages: [
            Language(
              id: _str(input, b, 2),
              name: _str(input, b, 2),
              autonym: _str(input, b, 2),
            ),
          ],
          scripts: [
            Script(
              id: _str(input, b, 2),
              languageId: _str(input, b, 2),
              name: _str(input, b, 2),
              direction: dir,
            ),
          ],
          exercises: [
            Exercise(
              id: _str(input, b, 2),
              languageId: _str(input, b, 2),
              kind: kind,
              prompt: _str(input, b, 3),
              answer: _str(input, b, 3),
            ),
          ],
        ).toString(),
      );
      return out.toString();
    } finally {
      j = mark;
    }
  }

  try {
    final a = run();
    final b2 = run();
    if (a != b2) {
      return const OutcomeCrash('nondeterministic', ['run']);
    }
    if (a.startsWith('UNHYGIENIC:')) {
      return const OutcomeCrash('unhygienic-debug', ['debug']);
    }
    return const OutcomePass();
  } on ArgumentError {
    return const OutcomePass();
  }
}

void main() {
  group('fuzz', () {
    test('hostile collections never throw and stay deterministic', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0, 1, 2, 3, 4, 5]),
          Uint8List.fromList(List.filled(12, 0x61)),
          Uint8List.fromList([255, 0, 127, 34, 92, 10, 200, 40]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(20207)),
        _target,
      );
      expect(
        report.crashes,
        isEmpty,
        reason: 'crashes: ${report.crashes.map((c) => c.signature).join(',')}',
      );
      expect(report.totalEdges, greaterThan(0));
    });
  });
}
