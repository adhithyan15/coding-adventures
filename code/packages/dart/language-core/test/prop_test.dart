/// Property tests for `coding_adventures_language_core` over
/// the in-lane `pbt` package: query results against
/// independent models, and Debug hygiene over hostile
/// strings. Fixed seeds.
library;

import 'package:coding_adventures_language_core/language_core.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

int _draw(List<int> state, int n) => (_next(state) >> 16) % n;

// Hostile codepoints, never unassigned Cn (the documented
// escape-table boundary).
const _pool = [
  0x61,
  0x62,
  0x22,
  0x5c,
  0x0a,
  0x00,
  0x01,
  0x7f,
  0x80,
  0xa0,
  0xad,
  0x2028,
  0x2603,
  0x10348,
  0xfeff,
  0xfffe,
  0x20,
];

String _str(List<int> state, int maxLen) {
  final len = _draw(state, maxLen + 1);
  return String.fromCharCodes([
    for (var i = 0; i < len; i++) _pool[_draw(state, _pool.length)],
  ]);
}

LexemeRelation _relation(List<int> state) =>
    LexemeRelation.values[_draw(state, LexemeRelation.values.length)];

bool _isInheritance(LexemeRelation r) =>
    r == LexemeRelation.inheritedFrom ||
    r == LexemeRelation.borrowedFrom ||
    r == LexemeRelation.derivedFrom;

LanguageCollection _collection(List<int> state) {
  final lexemes = [
    for (var i = 0, n = _draw(state, 6); i < n; i++)
      Lexeme(
        id: 'l$i',
        languageId: _str(state, 2),
        lemma: _str(state, 4),
        transliteration: _draw(state, 2) == 0 ? _str(state, 3) : null,
        glosses: [
          for (var k = 0, m = _draw(state, 3); k < m; k++) _str(state, 3)
        ],
        tags: [for (var k = 0, m = _draw(state, 3); k < m; k++) _str(state, 2)],
      ),
  ];
  final links = [
    for (var i = 0, n = _draw(state, 8); i < n; i++)
      LexemeLink(
        sourceLexemeId: 'l${_draw(state, 8)}',
        targetLexemeId: 'l${_draw(state, 8)}',
        relation: _relation(state),
        note: _str(state, 3),
      ),
  ];
  return LanguageCollection(lexemes: lexemes, lexemeLinks: links);
}

bool _hygienic(String s) {
  for (final r in s.runes) {
    if (r < 0x20 || (r >= 0x7f && r <= 0x9f)) {
      return false;
    }
  }
  return true;
}

void main() {
  group('properties', () {
    test('etymology paths are valid inheritance chains', () {
      _check(
        'path model',
        checkProperty<BigInt>(
          _b(20201),
          PbtOptions(numTests: 300, seed: _b(20201)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final collection = _collection(state);
            final query = 'l${_draw(state, 9)}';
            final path = etymologyPath(collection, query);
            // Independent walk.
            final want = <String>[];
            final seen = <String>{};
            var current = query;
            while (!seen.contains(current)) {
              seen.add(current);
              if (!collection.lexemes.any((l) => l.id == current)) {
                break;
              }
              want.add(current);
              LexemeLink? link;
              for (final candidate in collection.lexemeLinks) {
                if (candidate.sourceLexemeId == current &&
                    _isInheritance(candidate.relation)) {
                  link = candidate;
                  break;
                }
              }
              if (link == null) {
                break;
              }
              current = link.targetLexemeId;
            }
            if (path.length != want.length) {
              return false;
            }
            for (var i = 0; i < want.length; i++) {
              if (path[i].id != want[i]) {
                return false;
              }
            }
            // Terminates within the lexeme count.
            return path.length <= collection.lexemes.length;
          },
        ),
      );
    });

    test('shared ancestors match the link model', () {
      _check(
        'ancestor model',
        checkProperty<BigInt>(
          _b(20202),
          PbtOptions(numTests: 300, seed: _b(20202)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final collection = _collection(state);
            final ancestor = 'l${_draw(state, 9)}';
            final got = lexemesWithSharedAncestor(collection, ancestor);
            final want = <String>[];
            for (final link in collection.lexemeLinks) {
              if (link.targetLexemeId == ancestor &&
                  _isInheritance(link.relation) &&
                  collection.lexemes.any((l) => l.id == link.sourceLexemeId)) {
                want.add(link.sourceLexemeId);
              }
            }
            if (got.length != want.length) {
              return false;
            }
            for (var i = 0; i < want.length; i++) {
              if (got[i].id != want[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('lesson cards match the binding model', () {
      _check(
        'cards model',
        checkProperty<BigInt>(
          _b(20203),
          PbtOptions(numTests: 300, seed: _b(20203)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final lessons = [
              for (var i = 0, n = _draw(state, 4); i < n; i++)
                LessonNode(
                  id: 's$i',
                  languageId: 'l',
                  title: _str(state, 3),
                  conceptIds: [
                    for (var k = 0, m = _draw(state, 4); k < m; k++)
                      'c${_draw(state, 5)}',
                  ],
                ),
            ];
            final bindings = [
              for (var i = 0, n = _draw(state, 6); i < n; i++)
                ReviewBinding(
                  itemId: 'c${_draw(state, 5)}',
                  engramCardId: 'card$i',
                ),
            ];
            final collection = LanguageCollection(
              lessonNodes: lessons,
              reviewBindings: bindings,
            );
            final query = 's${_draw(state, 5)}';
            final got = reviewCardIdsForLesson(collection, query);
            LessonNode? lesson;
            for (final candidate in lessons) {
              if (candidate.id == query) {
                lesson = candidate;
              }
            }
            if (lesson == null) {
              return got.isEmpty;
            }
            final want = [
              for (final binding in bindings)
                if (lesson.conceptIds.contains(binding.itemId))
                  binding.engramCardId,
            ];
            if (got.length != want.length) {
              return false;
            }
            for (var i = 0; i < want.length; i++) {
              if (got[i] != want[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('debug never leaks raw controls', () {
      _check(
        'debug hygiene',
        checkProperty<BigInt>(
          _b(20204),
          PbtOptions(numTests: 300, seed: _b(20204)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final collection = LanguageCollection(
              languages: [
                Language(
                  id: _str(state, 4),
                  name: _str(state, 4),
                  autonym: _str(state, 4),
                  iso6393: _draw(state, 2) == 0 ? _str(state, 2) : null,
                ),
              ],
              lexemes: [
                Lexeme(
                  id: _str(state, 3),
                  languageId: _str(state, 2),
                  lemma: _str(state, 5),
                  transliteration: _draw(state, 2) == 0 ? _str(state, 3) : null,
                  glosses: [_str(state, 4)],
                  tags: [_str(state, 2)],
                ),
              ],
            );
            return _hygienic(collection.toString());
          },
        ),
      );
    });
  });
}
