# coding_adventures_language_core

A Dart port of the `language-core` Rust crate: a
language-learning domain model with etymology queries.
Languages, scripts, graphemes, phonemes, lexemes with
etymology links, lessons, exercises, and review bindings
live in one `LanguageCollection`.

```dart
import 'package:coding_adventures_language_core/language_core.dart';

final collection = LanguageCollection(
  lexemes: [
    Lexeme(id: 'la-schola', languageId: 'la', lemma: 'schola', glosses: ['school']),
    Lexeme(id: 'es-escuela', languageId: 'es', lemma: 'escuela', glosses: ['school']),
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
```

List fields are live growable lists copied at construction.
The optional serde feature is not ported.
