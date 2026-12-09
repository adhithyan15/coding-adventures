/// Edge-case, contract, and boundary tests for `language-core`.
library;

import 'package:coding_adventures_language_core/language_core.dart';
import 'package:test/test.dart';

Lexeme _lexeme(String id) => Lexeme(
      id: id,
      languageId: 'l',
      lemma: 'm',
      glosses: ['g'],
    );

LexemeLink _link(String source, String target, LexemeRelation relation) =>
    LexemeLink(
      sourceLexemeId: source,
      targetLexemeId: target,
      relation: relation,
      note: 'n',
    );

LanguageCollection _chain() => LanguageCollection(
      lexemes: [_lexeme('a'), _lexeme('b'), _lexeme('c')],
      lexemeLinks: [
        _link('a', 'b', LexemeRelation.inheritedFrom),
        _link('b', 'c', LexemeRelation.borrowedFrom),
        _link('c', 'a', LexemeRelation.derivedFrom),
      ],
    );

void main() {
  group('debug spellings', () {
    test('enums render', () {
      expect(WritingDirection.leftToRight.toString(), 'LeftToRight');
      expect(WritingDirection.rightToLeft.toString(), 'RightToLeft');
      expect(WritingDirection.topToBottom.toString(), 'TopToBottom');
      expect(LexemeRelation.inheritedFrom.toString(), 'InheritedFrom');
      expect(LexemeRelation.borrowedFrom.toString(), 'BorrowedFrom');
      expect(LexemeRelation.derivedFrom.toString(), 'DerivedFrom');
      expect(LexemeRelation.cognateWith.toString(), 'CognateWith');
      expect(LexemeRelation.relatedTo.toString(), 'RelatedTo');
      expect(ExerciseKind.scriptReading.toString(), 'ScriptReading');
      expect(ExerciseKind.transliteration.toString(), 'Transliteration');
      expect(ExerciseKind.vocabularyRecall.toString(), 'VocabularyRecall');
      expect(ExerciseKind.grammarPattern.toString(), 'GrammarPattern');
      expect(ExerciseKind.etymologyStory.toString(), 'EtymologyStory');
    });

    test('structs render with options and lists', () {
      expect(
        const Language(
          id: 'la',
          name: 'Latin',
          autonym: 'Latina',
          iso6393: 'lat',
        ).toString(),
        'Language { id: "la", name: "Latin", autonym: "Latina", '
        'iso_639_3: Some("lat") }',
      );
      expect(
        const Language(id: 'x', name: '', autonym: '').toString(),
        'Language { id: "x", name: "", autonym: "", iso_639_3: None }',
      );
      expect(
        _lexeme('i').toString(),
        'Lexeme { id: "i", language_id: "l", lemma: "m", '
        'transliteration: None, glosses: ["g"], tags: [] }',
      );
      expect(
        const LexemeLink(
          sourceLexemeId: 's',
          targetLexemeId: 't',
          relation: LexemeRelation.cognateWith,
          note: 'n',
        ).toString(),
        'LexemeLink { source_lexeme_id: "s", target_lexeme_id: "t", '
        'relation: CognateWith, note: "n" }',
      );
      expect(
          LanguageCollection().toString(), startsWith('LanguageCollection { '));
      expect(
        LanguageCollection().toString(),
        'LanguageCollection { languages: [], scripts: [], graphemes: [], '
        'phonemes: [], lexemes: [], lexeme_links: [], lesson_nodes: [], '
        'exercises: [], review_bindings: [] }',
      );
    });

    test('escapes are pinned bytewise', () {
      expect(
        const Language(
          id: 'la',
          name: 'Latin',
          autonym: 'a"b\n\r\t\x00\u{a0}\u{2603}',
          iso6393: 'lat',
        ).toString(),
        'Language { id: "la", name: "Latin", '
        'autonym: "a\\"b\\n\\r\\t\\0\\u{a0}\u{2603}", iso_639_3: Some("lat") }',
      );
    });
  });

  group('etymology paths', () {
    test('unknown id yields empty path', () {
      expect(etymologyPath(_chain(), 'ghost'), isEmpty);
    });

    test('linkless lexeme yields itself', () {
      final collection = LanguageCollection(
        lexemes: [_lexeme('solo')],
      );
      final path = etymologyPath(collection, 'solo');
      expect([for (final l in path) l.id], ['solo']);
    });

    test('cycles stop at the revisit', () {
      final path = etymologyPath(_chain(), 'a');
      expect([for (final l in path) l.id], ['a', 'b', 'c']);
    });

    test('self loop yields once', () {
      final collection = LanguageCollection(
        lexemes: [_lexeme('a')],
        lexemeLinks: [_link('a', 'a', LexemeRelation.inheritedFrom)],
      );
      final path = etymologyPath(collection, 'a');
      expect([for (final l in path) l.id], ['a']);
    });

    test('non-inheritance relations are not followed', () {
      final collection = LanguageCollection(
        lexemes: [_lexeme('a'), _lexeme('b')],
        lexemeLinks: [
          _link('a', 'b', LexemeRelation.cognateWith),
          _link('a', 'b', LexemeRelation.relatedTo),
        ],
      );
      final path = etymologyPath(collection, 'a');
      expect([for (final l in path) l.id], ['a']);
    });

    test('missing target stops the path', () {
      final collection = LanguageCollection(
        lexemes: [_lexeme('a')],
        lexemeLinks: [_link('a', 'ghost', LexemeRelation.inheritedFrom)],
      );
      final path = etymologyPath(collection, 'a');
      expect([for (final l in path) l.id], ['a']);
    });

    test('first link in list order wins', () {
      final collection = LanguageCollection(
        lexemes: [_lexeme('a'), _lexeme('b'), _lexeme('c')],
        lexemeLinks: [
          _link('a', 'b', LexemeRelation.inheritedFrom),
          _link('a', 'c', LexemeRelation.borrowedFrom),
        ],
      );
      final path = etymologyPath(collection, 'a');
      expect([for (final l in path) l.id], ['a', 'b']);
    });
  });

  group('shared ancestors', () {
    test('unknown ancestor yields empty', () {
      expect(lexemesWithSharedAncestor(_chain(), 'ghost'), isEmpty);
    });

    test('dangling sources are skipped', () {
      final collection = LanguageCollection(
        lexemes: [_lexeme('kept')],
        lexemeLinks: [
          _link('ghost', 'kept', LexemeRelation.inheritedFrom),
          _link('kept', 'kept', LexemeRelation.borrowedFrom),
        ],
      );
      final found = lexemesWithSharedAncestor(collection, 'kept');
      expect([for (final l in found) l.id], ['kept']);
    });

    test('non-inheritance relations are ignored', () {
      final collection = LanguageCollection(
        lexemes: [_lexeme('a'), _lexeme('b')],
        lexemeLinks: [
          _link('a', 'b', LexemeRelation.cognateWith),
          _link('a', 'b', LexemeRelation.relatedTo),
        ],
      );
      expect(lexemesWithSharedAncestor(collection, 'b'), isEmpty);
    });

    test('results follow link order', () {
      final collection = LanguageCollection(
        lexemes: [_lexeme('x'), _lexeme('y'), _lexeme('z')],
        lexemeLinks: [
          _link('y', 'root', LexemeRelation.derivedFrom),
          _link('x', 'root', LexemeRelation.inheritedFrom),
          _link('z', 'root', LexemeRelation.borrowedFrom),
        ],
      );
      final found = lexemesWithSharedAncestor(collection, 'root');
      expect(
        [for (final l in found) l.id],
        ['y', 'x', 'z'],
      );
    });
  });

  group('lesson cards', () {
    test('unknown lesson yields empty', () {
      expect(reviewCardIdsForLesson(_chain(), 'ghost'), isEmpty);
    });

    test('non-concept bindings are skipped in binding order', () {
      final collection = LanguageCollection(
        lessonNodes: [
          LessonNode(
            id: 'lesson',
            languageId: 'l',
            title: 't',
            conceptIds: ['a', 'c'],
          ),
        ],
        reviewBindings: [
          const ReviewBinding(itemId: 'b', engramCardId: 'card-b'),
          const ReviewBinding(itemId: 'c', engramCardId: 'card-c'),
          const ReviewBinding(itemId: 'a', engramCardId: 'card-a'),
        ],
      );
      expect(
        reviewCardIdsForLesson(collection, 'lesson'),
        ['card-c', 'card-a'],
      );
    });

    test('lesson without concepts yields empty', () {
      final collection = LanguageCollection(
        lessonNodes: [
          LessonNode(id: 'lesson', languageId: 'l', title: 't'),
        ],
        reviewBindings: [
          const ReviewBinding(itemId: 'a', engramCardId: 'card-a'),
        ],
      );
      expect(reviewCardIdsForLesson(collection, 'lesson'), isEmpty);
    });
  });

  group('snapshot semantics', () {
    test('constructors copy caller lists', () {
      final glosses = ['g'];
      final lexeme = Lexeme(
        id: 'i',
        languageId: 'l',
        lemma: 'm',
        glosses: glosses,
      );
      glosses.add('late');
      expect(lexeme.glosses, ['g']);

      final lexemes = [_lexeme('a')];
      final collection = LanguageCollection(lexemes: lexemes);
      lexemes.add(_lexeme('b'));
      expect(collection.lexemes.length, 1);
    });
  });

  group('equality', () {
    test('each struct compares fieldwise', () {
      expect(
        const Language(id: 'i', name: 'n', autonym: 'a'),
        const Language(id: 'i', name: 'n', autonym: 'a'),
      );
      expect(
        const Language(id: 'i', name: 'n', autonym: 'a').hashCode,
        const Language(id: 'i', name: 'n', autonym: 'a').hashCode,
      );
      expect(
        const Language(id: 'i', name: 'n', autonym: 'a'),
        isNot(const Language(id: 'j', name: 'n', autonym: 'a')),
      );
      expect(
        const Language(id: 'i', name: 'n', autonym: 'a'),
        isNot(const Language(id: 'i', name: 'm', autonym: 'a')),
      );
      expect(
        const Language(id: 'i', name: 'n', autonym: 'a'),
        isNot(const Language(id: 'i', name: 'n', autonym: 'b')),
      );
      expect(
        const Language(id: 'i', name: 'n', autonym: 'a'),
        isNot(
          const Language(
            id: 'i',
            name: 'n',
            autonym: 'a',
            iso6393: 'x',
          ),
        ),
      );
      expect(const Language(id: 'i', name: 'n', autonym: 'a') == 'x', isFalse);
    });

    test('lexeme compares lists elementwise', () {
      final a = _lexeme('i');
      final b = _lexeme('i');
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a,
          isNot(Lexeme(id: 'i', languageId: 'l', lemma: 'n', glosses: ['g'])));
      expect(
        a,
        isNot(
          Lexeme(
            id: 'i',
            languageId: 'l',
            lemma: 'm',
            glosses: ['g', 'h'],
          ),
        ),
      );
    });

    test('collection compares every list', () {
      LanguageCollection withLexemes(List<Lexeme> lexemes) =>
          LanguageCollection(lexemes: lexemes);
      expect(LanguageCollection(), LanguageCollection());
      expect(LanguageCollection().hashCode, LanguageCollection().hashCode);
      expect(
        withLexemes([_lexeme('a')]),
        isNot(withLexemes([_lexeme('b')])),
      );
      expect(
        withLexemes([_lexeme('a')]),
        isNot(withLexemes([_lexeme('a'), _lexeme('b')])),
      );
      // Each list falsified independently.
      final one = (String which) {
        switch (which) {
          case 'languages':
            return LanguageCollection(
              languages: [const Language(id: 'i', name: 'n', autonym: 'a')],
            );
          case 'scripts':
            return LanguageCollection(
              scripts: [
                const Script(
                  id: 'i',
                  languageId: 'l',
                  name: 'n',
                  direction: WritingDirection.leftToRight,
                ),
              ],
            );
          case 'graphemes':
            return LanguageCollection(
              graphemes: [
                Grapheme(
                  id: 'i',
                  scriptId: 's',
                  symbol: 'y',
                  transliteration: 't',
                ),
              ],
            );
          case 'phonemes':
            return LanguageCollection(
              phonemes: [
                const Phoneme(
                  id: 'i',
                  languageId: 'l',
                  ipa: 'p',
                  description: 'd',
                ),
              ],
            );
          case 'lexemes':
            return withLexemes([_lexeme('a')]);
          case 'links':
            return LanguageCollection(
              lexemeLinks: [
                const LexemeLink(
                  sourceLexemeId: 's',
                  targetLexemeId: 't',
                  relation: LexemeRelation.relatedTo,
                  note: 'n',
                ),
              ],
            );
          case 'lessons':
            return LanguageCollection(
              lessonNodes: [
                LessonNode(id: 'i', languageId: 'l', title: 't'),
              ],
            );
          case 'exercises':
            return LanguageCollection(
              exercises: [
                Exercise(
                  id: 'i',
                  languageId: 'l',
                  kind: ExerciseKind.grammarPattern,
                  prompt: 'p',
                  answer: 'a',
                ),
              ],
            );
          default:
            return LanguageCollection(
              reviewBindings: [
                const ReviewBinding(itemId: 'i', engramCardId: 'c'),
              ],
            );
        }
      };
      for (final which in [
        'languages',
        'scripts',
        'graphemes',
        'phonemes',
        'lexemes',
        'links',
        'lessons',
        'exercises',
        'bindings',
      ]) {
        expect(one(which), isNot(LanguageCollection()), reason: which);
      }
      expect(LanguageCollection() == 'c', isFalse);
    });
  });

  group('every type compares hashes and renders', () {
    test('script', () {
      const a = Script(
        id: 'i',
        languageId: 'l',
        name: 'n',
        direction: WritingDirection.rightToLeft,
      );
      const b = Script(
        id: 'i',
        languageId: 'l',
        name: 'n',
        direction: WritingDirection.rightToLeft,
      );
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a,
        isNot(
          const Script(
            id: 'j',
            languageId: 'l',
            name: 'n',
            direction: WritingDirection.rightToLeft,
          ),
        ),
      );
      expect(
        a,
        isNot(
          const Script(
            id: 'i',
            languageId: 'l',
            name: 'n',
            direction: WritingDirection.topToBottom,
          ),
        ),
      );
      expect(a == 's', isFalse);
      expect(
        a.toString(),
        'Script { id: "i", language_id: "l", name: "n", '
        'direction: RightToLeft }',
      );
    });

    test('grapheme', () {
      final a = Grapheme(
        id: 'i',
        scriptId: 's',
        symbol: 'y',
        transliteration: 't',
        phonemeIds: ['p'],
      );
      final b = Grapheme(
        id: 'i',
        scriptId: 's',
        symbol: 'y',
        transliteration: 't',
        phonemeIds: ['p'],
      );
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a,
        isNot(
          Grapheme(
            id: 'i',
            scriptId: 's',
            symbol: 'y',
            transliteration: 't',
            phonemeIds: ['q'],
          ),
        ),
      );
      expect(
        a,
        isNot(
          Grapheme(
            id: 'i',
            scriptId: 's',
            symbol: 'z',
            transliteration: 't',
          ),
        ),
      );
      expect(a == 'g', isFalse);
      expect(
        a.toString(),
        'Grapheme { id: "i", script_id: "s", symbol: "y", '
        'transliteration: "t", phoneme_ids: ["p"] }',
      );
    });

    test('phoneme', () {
      const a = Phoneme(
        id: 'i',
        languageId: 'l',
        ipa: 'p',
        description: 'd',
      );
      const b = Phoneme(
        id: 'i',
        languageId: 'l',
        ipa: 'p',
        description: 'd',
      );
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a,
        isNot(
          const Phoneme(
            id: 'i',
            languageId: 'l',
            ipa: 'q',
            description: 'd',
          ),
        ),
      );
      expect(a == 'p', isFalse);
      expect(
        a.toString(),
        'Phoneme { id: "i", language_id: "l", ipa: "p", '
        'description: "d" }',
      );
    });

    test('lexeme link', () {
      const a = LexemeLink(
        sourceLexemeId: 's',
        targetLexemeId: 't',
        relation: LexemeRelation.derivedFrom,
        note: 'n',
      );
      const b = LexemeLink(
        sourceLexemeId: 's',
        targetLexemeId: 't',
        relation: LexemeRelation.derivedFrom,
        note: 'n',
      );
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a,
        isNot(
          const LexemeLink(
            sourceLexemeId: 'x',
            targetLexemeId: 't',
            relation: LexemeRelation.derivedFrom,
            note: 'n',
          ),
        ),
      );
      expect(a == 'l', isFalse);
      expect(
        a.toString(),
        'LexemeLink { source_lexeme_id: "s", target_lexeme_id: "t", '
        'relation: DerivedFrom, note: "n" }',
      );
    });

    test('lesson node', () {
      final a = LessonNode(
        id: 'i',
        languageId: 'l',
        title: 't',
        conceptIds: ['c'],
        exerciseIds: ['e'],
      );
      final b = LessonNode(
        id: 'i',
        languageId: 'l',
        title: 't',
        conceptIds: ['c'],
        exerciseIds: ['e'],
      );
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a,
        isNot(
          LessonNode(
            id: 'i',
            languageId: 'l',
            title: 't',
            conceptIds: ['x'],
            exerciseIds: ['e'],
          ),
        ),
      );
      expect(a == 'l', isFalse);
      expect(
        a.toString(),
        'LessonNode { id: "i", language_id: "l", title: "t", '
        'concept_ids: ["c"], exercise_ids: ["e"] }',
      );
    });

    test('exercise', () {
      final a = Exercise(
        id: 'i',
        languageId: 'l',
        kind: ExerciseKind.vocabularyRecall,
        prompt: 'p',
        answer: 'a',
        itemIds: ['x'],
      );
      final b = Exercise(
        id: 'i',
        languageId: 'l',
        kind: ExerciseKind.vocabularyRecall,
        prompt: 'p',
        answer: 'a',
        itemIds: ['x'],
      );
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a,
        isNot(
          Exercise(
            id: 'i',
            languageId: 'l',
            kind: ExerciseKind.grammarPattern,
            prompt: 'p',
            answer: 'a',
            itemIds: ['x'],
          ),
        ),
      );
      expect(a == 'e', isFalse);
      expect(
        a.toString(),
        'Exercise { id: "i", language_id: "l", kind: VocabularyRecall, '
        'prompt: "p", answer: "a", item_ids: ["x"] }',
      );
    });

    test('review binding', () {
      const a = ReviewBinding(itemId: 'i', engramCardId: 'c');
      const b = ReviewBinding(itemId: 'i', engramCardId: 'c');
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a,
        isNot(const ReviewBinding(itemId: 'j', engramCardId: 'c')),
      );
      expect(
        a,
        isNot(const ReviewBinding(itemId: 'i', engramCardId: 'd')),
      );
      expect(a == 'r', isFalse);
      expect(
        a.toString(),
        'ReviewBinding { item_id: "i", engram_card_id: "c" }',
      );
    });
  });

  group('enum exhaustiveness', () {
    test('switches cover every variant', () {
      String renderDirection(WritingDirection d) => switch (d) {
            WritingDirection.leftToRight => 'ltr',
            WritingDirection.rightToLeft => 'rtl',
            WritingDirection.topToBottom => 'ttb',
          };
      String renderRelation(LexemeRelation r) => switch (r) {
            LexemeRelation.inheritedFrom => 'inh',
            LexemeRelation.borrowedFrom => 'bor',
            LexemeRelation.derivedFrom => 'der',
            LexemeRelation.cognateWith => 'cog',
            LexemeRelation.relatedTo => 'rel',
          };
      String renderKind(ExerciseKind k) => switch (k) {
            ExerciseKind.scriptReading => 'read',
            ExerciseKind.transliteration => 'trans',
            ExerciseKind.vocabularyRecall => 'vocab',
            ExerciseKind.grammarPattern => 'gram',
            ExerciseKind.etymologyStory => 'etym',
          };
      expect(renderDirection(WritingDirection.topToBottom), 'ttb');
      expect(renderRelation(LexemeRelation.relatedTo), 'rel');
      expect(renderKind(ExerciseKind.etymologyStory), 'etym');
    });
  });
}
