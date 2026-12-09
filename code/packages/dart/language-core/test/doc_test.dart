/// Documentation tests for `coding_adventures_language_core`:
/// the README snippet, exactly as written.
library;

import 'package:coding_adventures_language_core/language_core.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final collection = LanguageCollection(
        lexemes: [
          Lexeme(
            id: 'la-schola',
            languageId: 'la',
            lemma: 'schola',
            glosses: ['school'],
          ),
          Lexeme(
            id: 'es-escuela',
            languageId: 'es',
            lemma: 'escuela',
            glosses: ['school'],
          ),
        ],
        lexemeLinks: [
          const LexemeLink(
            sourceLexemeId: 'es-escuela',
            targetLexemeId: 'la-schola',
            relation: LexemeRelation.inheritedFrom,
            note: 'through Vulgar Latin',
          ),
        ],
      );
      final path = etymologyPath(collection, 'es-escuela');
      expect(
        [for (final l in path) l.id],
        ['es-escuela', 'la-schola'],
      );
    });
  });
}
