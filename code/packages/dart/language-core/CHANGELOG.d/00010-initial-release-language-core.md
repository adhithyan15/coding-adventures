## 0.1.0

- Initial Dart lane of the language-core identity: the
  `LanguageCollection` domain model (`Language`, `Script`,
  `Grapheme`, `Phoneme`, `Lexeme`, `LexemeLink`,
  `LessonNode`, `Exercise`, `ReviewBinding`) with
  `etymologyPath`, `lexemesWithSharedAncestor`, and
  `reviewCardIdsForLesson`, ported with the reference's
  traversal order, cycle guards, and one-hop/transitive
  split, plus full `Debug` mirrors.
- Tests mirror the reference suite (3 Debug-mirror tests)
  and add 22 edge tests, 4 seeded property tests, a
  doc test, and a seeded fuzz campaign; 278/278 lines
  and 99/99 branches covered. Twin drivers agree
  byte-for-byte with the Rust release on 870 hostile
  collections (cycles, dangling ids, hostile scalars).
