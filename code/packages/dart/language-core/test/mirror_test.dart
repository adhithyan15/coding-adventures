/// Behavioral mirrors of the Rust `language-core` test suite:
/// the three `#[test]`s in the `#[cfg(test)]` module of `src/lib.rs`.
library;

import 'package:coding_adventures_language_core/language_core.dart';
import 'package:test/test.dart';

Lexeme _lexeme(String id, String languageId, String lemma, String gloss) =>
    Lexeme(
      id: id,
      languageId: languageId,
      lemma: lemma,
      glosses: [gloss],
    );

LanguageCollection _collection() => LanguageCollection(
      languages: [
        const Language(
          id: 'la',
          name: 'Latin',
          autonym: 'Latina',
          iso6393: 'lat',
        ),
        const Language(
          id: 'es',
          name: 'Spanish',
          autonym: 'Espanol',
          iso6393: 'spa',
        ),
        const Language(
          id: 'fr',
          name: 'French',
          autonym: 'francais',
          iso6393: 'fra',
        ),
        const Language(
          id: 'en',
          name: 'English',
          autonym: 'English',
          iso6393: 'eng',
        ),
      ],
      scripts: [
        const Script(
          id: 'tamil-script',
          languageId: 'ta',
          name: 'Tamil',
          direction: WritingDirection.leftToRight,
        ),
      ],
      graphemes: [
        Grapheme(
          id: 'tamil-a',
          scriptId: 'tamil-script',
          symbol: 'a',
          transliteration: 'a',
          phonemeIds: ['ta-a'],
        ),
      ],
      phonemes: [
        const Phoneme(
          id: 'ta-a',
          languageId: 'ta',
          ipa: 'a',
          description: 'open front vowel',
        ),
      ],
      lexemes: [
        _lexeme('la-schola', 'la', 'schola', 'school'),
        _lexeme('es-escuela', 'es', 'escuela', 'school'),
        _lexeme('fr-ecole', 'fr', 'ecole', 'school'),
        _lexeme('en-school', 'en', 'school', 'school'),
      ],
      lexemeLinks: [
        const LexemeLink(
          sourceLexemeId: 'es-escuela',
          targetLexemeId: 'la-schola',
          relation: LexemeRelation.inheritedFrom,
          note: 'Spanish inherited the word through Vulgar Latin.',
        ),
        const LexemeLink(
          sourceLexemeId: 'fr-ecole',
          targetLexemeId: 'la-schola',
          relation: LexemeRelation.inheritedFrom,
          note: 'French inherited the word through Old French.',
        ),
        const LexemeLink(
          sourceLexemeId: 'en-school',
          targetLexemeId: 'la-schola',
          relation: LexemeRelation.borrowedFrom,
          note: 'English borrowed the word through Germanic and Latin contact.',
        ),
      ],
      lessonNodes: [
        LessonNode(
          id: 'spanish-school-story',
          languageId: 'es',
          title: 'Escuela and its cousins',
          conceptIds: ['es-escuela', 'la-schola'],
          exerciseIds: ['exercise-1'],
        ),
      ],
      exercises: [
        Exercise(
          id: 'exercise-1',
          languageId: 'es',
          kind: ExerciseKind.etymologyStory,
          prompt: 'Trace escuela back to Latin.',
          answer: 'escuela comes from Latin schola.',
          itemIds: ['es-escuela', 'la-schola'],
        ),
      ],
      reviewBindings: [
        const ReviewBinding(
          itemId: 'es-escuela',
          engramCardId: 'card-es-escuela',
        ),
        const ReviewBinding(
          itemId: 'la-schola',
          engramCardId: 'card-la-schola',
        ),
      ],
    );

void main() {
  group('mirrors', () {
    test('etymology path traces to ancestor', () {
      final path = etymologyPath(_collection(), 'es-escuela');
      final ids = [for (final lexeme in path) lexeme.id];

      expect(ids, ['es-escuela', 'la-schola']);
    });

    test('shared ancestor finds cognate story candidates', () {
      final cousins = lexemesWithSharedAncestor(_collection(), 'la-schola');
      final ids = [for (final lexeme in cousins) lexeme.id];

      expect(ids, ['es-escuela', 'fr-ecole', 'en-school']);
    });

    test('lesson review bindings return engram cards', () {
      final cards = reviewCardIdsForLesson(
        _collection(),
        'spanish-school-story',
      );

      expect(cards, ['card-es-escuela', 'card-la-schola']);
    });
  });
}
