library;

// SPDX-License-Identifier: Apache-2.0
//
// Language-learning domain model: languages, scripts,
// graphemes, phonemes, lexemes with etymology links, lessons,
// exercises, and review bindings — plus the etymology path,
// shared-ancestor, and lesson-card queries.
//
// Fidelity notes: list fields are live growable lists copied
// at construction (the reference moves owned vectors).
// Serde serialization (an optional reference feature, unused
// by every unit test) is not ported. Debug spellings mirror
// the derived `Debug`s bytewise (probed), with `{:?}` string
// escapes (lane-46 table, including its unassigned-Cn
// boundary).

bool _stringsEqual(List<String> a, List<String> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

bool _itemsEqual<T>(List<T> a, List<T> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// The whole domain store.
final class LanguageCollection {
  LanguageCollection({
    List<Language>? languages,
    List<Script>? scripts,
    List<Grapheme>? graphemes,
    List<Phoneme>? phonemes,
    List<Lexeme>? lexemes,
    List<LexemeLink>? lexemeLinks,
    List<LessonNode>? lessonNodes,
    List<Exercise>? exercises,
    List<ReviewBinding>? reviewBindings,
  })  : languages = List.of(languages ?? <Language>[]),
        scripts = List.of(scripts ?? <Script>[]),
        graphemes = List.of(graphemes ?? <Grapheme>[]),
        phonemes = List.of(phonemes ?? <Phoneme>[]),
        lexemes = List.of(lexemes ?? <Lexeme>[]),
        lexemeLinks = List.of(lexemeLinks ?? <LexemeLink>[]),
        lessonNodes = List.of(lessonNodes ?? <LessonNode>[]),
        exercises = List.of(exercises ?? <Exercise>[]),
        reviewBindings = List.of(reviewBindings ?? <ReviewBinding>[]);

  /// The languages.
  final List<Language> languages;

  /// The scripts.
  final List<Script> scripts;

  /// The graphemes.
  final List<Grapheme> graphemes;

  /// The phonemes.
  final List<Phoneme> phonemes;

  /// The lexemes.
  final List<Lexeme> lexemes;

  /// The etymology links.
  final List<LexemeLink> lexemeLinks;

  /// The lesson nodes.
  final List<LessonNode> lessonNodes;

  /// The exercises.
  final List<Exercise> exercises;

  /// The review bindings.
  final List<ReviewBinding> reviewBindings;

  @override
  bool operator ==(Object other) =>
      other is LanguageCollection &&
      _itemsEqual(other.languages, languages) &&
      _itemsEqual(other.scripts, scripts) &&
      _itemsEqual(other.graphemes, graphemes) &&
      _itemsEqual(other.phonemes, phonemes) &&
      _itemsEqual(other.lexemes, lexemes) &&
      _itemsEqual(other.lexemeLinks, lexemeLinks) &&
      _itemsEqual(other.lessonNodes, lessonNodes) &&
      _itemsEqual(other.exercises, exercises) &&
      _itemsEqual(other.reviewBindings, reviewBindings);

  @override
  int get hashCode => Object.hash(
        Object.hashAll(languages),
        Object.hashAll(scripts),
        Object.hashAll(graphemes),
        Object.hashAll(phonemes),
        Object.hashAll(lexemes),
        Object.hashAll(lexemeLinks),
        Object.hashAll(lessonNodes),
        Object.hashAll(exercises),
        Object.hashAll(reviewBindings),
      );

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'LanguageCollection { languages: [${languages.join(', ')}], '
      'scripts: [${scripts.join(', ')}], '
      'graphemes: [${graphemes.join(', ')}], '
      'phonemes: [${phonemes.join(', ')}], '
      'lexemes: [${lexemes.join(', ')}], '
      'lexeme_links: [${lexemeLinks.join(', ')}], '
      'lesson_nodes: [${lessonNodes.join(', ')}], '
      'exercises: [${exercises.join(', ')}], '
      'review_bindings: [${reviewBindings.join(', ')}] }';
}

/// A language.
final class Language {
  const Language({
    required this.id,
    required this.name,
    required this.autonym,
    this.iso6393,
  });

  /// The id.
  final String id;

  /// The name.
  final String name;

  /// The autonym.
  final String autonym;

  /// The ISO 639-3 code, if any.
  final String? iso6393;

  @override
  bool operator ==(Object other) =>
      other is Language &&
      other.id == id &&
      other.name == name &&
      other.autonym == autonym &&
      other.iso6393 == iso6393;

  @override
  int get hashCode => Object.hash(id, name, autonym, iso6393);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Language { id: ${_q(id)}, name: ${_q(name)}, '
      'autonym: ${_q(autonym)}, iso_639_3: ${_o(iso6393)} }';
}

/// A writing direction.
enum WritingDirection {
  leftToRight,
  rightToLeft,
  topToBottom;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() {
    switch (this) {
      case WritingDirection.leftToRight:
        return 'LeftToRight';
      case WritingDirection.rightToLeft:
        return 'RightToLeft';
      case WritingDirection.topToBottom:
        return 'TopToBottom';
    }
  }
}

/// A script.
final class Script {
  const Script({
    required this.id,
    required this.languageId,
    required this.name,
    required this.direction,
  });

  /// The id.
  final String id;

  /// The language id.
  final String languageId;

  /// The name.
  final String name;

  /// The writing direction.
  final WritingDirection direction;

  @override
  bool operator ==(Object other) =>
      other is Script &&
      other.id == id &&
      other.languageId == languageId &&
      other.name == name &&
      other.direction == direction;

  @override
  int get hashCode => Object.hash(id, languageId, name, direction);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'Script { id: ${_q(id)}, language_id: ${_q(languageId)}, '
      'name: ${_q(name)}, direction: $direction }';
}

/// A grapheme.
final class Grapheme {
  Grapheme({
    required this.id,
    required this.scriptId,
    required this.symbol,
    required this.transliteration,
    List<String>? phonemeIds,
  }) : phonemeIds = List.of(phonemeIds ?? <String>[]);

  /// The id.
  final String id;

  /// The script id.
  final String scriptId;

  /// The symbol.
  final String symbol;

  /// The transliteration.
  final String transliteration;

  /// The phoneme ids.
  final List<String> phonemeIds;

  @override
  bool operator ==(Object other) =>
      other is Grapheme &&
      other.id == id &&
      other.scriptId == scriptId &&
      other.symbol == symbol &&
      other.transliteration == transliteration &&
      _stringsEqual(other.phonemeIds, phonemeIds);

  @override
  int get hashCode => Object.hash(
        id,
        scriptId,
        symbol,
        transliteration,
        Object.hashAll(phonemeIds),
      );

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Grapheme { id: ${_q(id)}, script_id: ${_q(scriptId)}, '
      'symbol: ${_q(symbol)}, transliteration: ${_q(transliteration)}, '
      'phoneme_ids: [${phonemeIds.map(_q).join(', ')}] }';
}

/// A phoneme.
final class Phoneme {
  const Phoneme({
    required this.id,
    required this.languageId,
    required this.ipa,
    required this.description,
  });

  /// The id.
  final String id;

  /// The language id.
  final String languageId;

  /// The IPA symbol.
  final String ipa;

  /// The description.
  final String description;

  @override
  bool operator ==(Object other) =>
      other is Phoneme &&
      other.id == id &&
      other.languageId == languageId &&
      other.ipa == ipa &&
      other.description == description;

  @override
  int get hashCode => Object.hash(id, languageId, ipa, description);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'Phoneme { id: ${_q(id)}, language_id: ${_q(languageId)}, '
      'ipa: ${_q(ipa)}, description: ${_q(description)} }';
}

/// A lexeme.
final class Lexeme {
  Lexeme({
    required this.id,
    required this.languageId,
    required this.lemma,
    this.transliteration,
    List<String>? glosses,
    List<String>? tags,
  })  : glosses = List.of(glosses ?? <String>[]),
        tags = List.of(tags ?? <String>[]);

  /// The id.
  final String id;

  /// The language id.
  final String languageId;

  /// The lemma.
  final String lemma;

  /// The transliteration, if any.
  final String? transliteration;

  /// The glosses.
  final List<String> glosses;

  /// The tags.
  final List<String> tags;

  @override
  bool operator ==(Object other) =>
      other is Lexeme &&
      other.id == id &&
      other.languageId == languageId &&
      other.lemma == lemma &&
      other.transliteration == transliteration &&
      _stringsEqual(other.glosses, glosses) &&
      _stringsEqual(other.tags, tags);

  @override
  int get hashCode => Object.hash(
        id,
        languageId,
        lemma,
        transliteration,
        Object.hashAll(glosses),
        Object.hashAll(tags),
      );

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'Lexeme { id: ${_q(id)}, language_id: ${_q(languageId)}, '
      'lemma: ${_q(lemma)}, transliteration: ${_o(transliteration)}, '
      'glosses: [${glosses.map(_q).join(', ')}], '
      'tags: [${tags.map(_q).join(', ')}] }';
}

/// An etymology relation.
enum LexemeRelation {
  inheritedFrom,
  borrowedFrom,
  derivedFrom,
  cognateWith,
  relatedTo;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() {
    switch (this) {
      case LexemeRelation.inheritedFrom:
        return 'InheritedFrom';
      case LexemeRelation.borrowedFrom:
        return 'BorrowedFrom';
      case LexemeRelation.derivedFrom:
        return 'DerivedFrom';
      case LexemeRelation.cognateWith:
        return 'CognateWith';
      case LexemeRelation.relatedTo:
        return 'RelatedTo';
    }
  }
}

/// An etymology link.
final class LexemeLink {
  const LexemeLink({
    required this.sourceLexemeId,
    required this.targetLexemeId,
    required this.relation,
    required this.note,
  });

  /// The source lexeme id.
  final String sourceLexemeId;

  /// The target lexeme id.
  final String targetLexemeId;

  /// The relation.
  final LexemeRelation relation;

  /// The note.
  final String note;

  @override
  bool operator ==(Object other) =>
      other is LexemeLink &&
      other.sourceLexemeId == sourceLexemeId &&
      other.targetLexemeId == targetLexemeId &&
      other.relation == relation &&
      other.note == note;

  @override
  int get hashCode =>
      Object.hash(sourceLexemeId, targetLexemeId, relation, note);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'LexemeLink { source_lexeme_id: ${_q(sourceLexemeId)}, '
      'target_lexeme_id: ${_q(targetLexemeId)}, relation: $relation, '
      'note: ${_q(note)} }';
}

/// A lesson node.
final class LessonNode {
  LessonNode({
    required this.id,
    required this.languageId,
    required this.title,
    List<String>? conceptIds,
    List<String>? exerciseIds,
  })  : conceptIds = List.of(conceptIds ?? <String>[]),
        exerciseIds = List.of(exerciseIds ?? <String>[]);

  /// The id.
  final String id;

  /// The language id.
  final String languageId;

  /// The title.
  final String title;

  /// The concept ids.
  final List<String> conceptIds;

  /// The exercise ids.
  final List<String> exerciseIds;

  @override
  bool operator ==(Object other) =>
      other is LessonNode &&
      other.id == id &&
      other.languageId == languageId &&
      other.title == title &&
      _stringsEqual(other.conceptIds, conceptIds) &&
      _stringsEqual(other.exerciseIds, exerciseIds);

  @override
  int get hashCode => Object.hash(
        id,
        languageId,
        title,
        Object.hashAll(conceptIds),
        Object.hashAll(exerciseIds),
      );

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'LessonNode { id: ${_q(id)}, language_id: ${_q(languageId)}, '
      'title: ${_q(title)}, concept_ids: [${conceptIds.map(_q).join(', ')}], '
      'exercise_ids: [${exerciseIds.map(_q).join(', ')}] }';
}

/// An exercise kind.
enum ExerciseKind {
  scriptReading,
  transliteration,
  vocabularyRecall,
  grammarPattern,
  etymologyStory;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() {
    switch (this) {
      case ExerciseKind.scriptReading:
        return 'ScriptReading';
      case ExerciseKind.transliteration:
        return 'Transliteration';
      case ExerciseKind.vocabularyRecall:
        return 'VocabularyRecall';
      case ExerciseKind.grammarPattern:
        return 'GrammarPattern';
      case ExerciseKind.etymologyStory:
        return 'EtymologyStory';
    }
  }
}

/// An exercise.
final class Exercise {
  Exercise({
    required this.id,
    required this.languageId,
    required this.kind,
    required this.prompt,
    required this.answer,
    List<String>? itemIds,
  }) : itemIds = List.of(itemIds ?? <String>[]);

  /// The id.
  final String id;

  /// The language id.
  final String languageId;

  /// The kind.
  final ExerciseKind kind;

  /// The prompt.
  final String prompt;

  /// The answer.
  final String answer;

  /// The item ids.
  final List<String> itemIds;

  @override
  bool operator ==(Object other) =>
      other is Exercise &&
      other.id == id &&
      other.languageId == languageId &&
      other.kind == kind &&
      other.prompt == prompt &&
      other.answer == answer &&
      _stringsEqual(other.itemIds, itemIds);

  @override
  int get hashCode => Object.hash(
        id,
        languageId,
        kind,
        prompt,
        answer,
        Object.hashAll(itemIds),
      );

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'Exercise { id: ${_q(id)}, language_id: ${_q(languageId)}, '
      'kind: $kind, prompt: ${_q(prompt)}, answer: ${_q(answer)}, '
      'item_ids: [${itemIds.map(_q).join(', ')}] }';
}

/// A review binding.
final class ReviewBinding {
  const ReviewBinding({required this.itemId, required this.engramCardId});

  /// The item id.
  final String itemId;

  /// The engram card id.
  final String engramCardId;

  @override
  bool operator ==(Object other) =>
      other is ReviewBinding &&
      other.itemId == itemId &&
      other.engramCardId == engramCardId;

  @override
  int get hashCode => Object.hash(itemId, engramCardId);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'ReviewBinding { item_id: ${_q(itemId)}, '
      'engram_card_id: ${_q(engramCardId)} }';
}

/// Trace a lexeme to its ancestor through inheritance links.
List<Lexeme> etymologyPath(LanguageCollection collection, String lexemeId) {
  final path = <Lexeme>[];
  var currentId = lexemeId;
  final seen = <String>[];

  while (!seen.contains(currentId)) {
    seen.add(currentId);
    final current = _findLexeme(collection, currentId);
    if (current == null) {
      break;
    }
    path.add(current);

    LexemeLink? link;
    for (final candidate in collection.lexemeLinks) {
      if (candidate.sourceLexemeId == currentId &&
          (candidate.relation == LexemeRelation.inheritedFrom ||
              candidate.relation == LexemeRelation.borrowedFrom ||
              candidate.relation == LexemeRelation.derivedFrom)) {
        link = candidate;
        break;
      }
    }
    if (link == null) {
      break;
    }
    currentId = link.targetLexemeId;
  }

  return path;
}

/// Find lexemes sharing an ancestor through inheritance links.
List<Lexeme> lexemesWithSharedAncestor(
  LanguageCollection collection,
  String ancestorLexemeId,
) {
  final result = <Lexeme>[];
  for (final link in collection.lexemeLinks) {
    if (link.targetLexemeId == ancestorLexemeId &&
        (link.relation == LexemeRelation.inheritedFrom ||
            link.relation == LexemeRelation.borrowedFrom ||
            link.relation == LexemeRelation.derivedFrom)) {
      final source = _findLexeme(collection, link.sourceLexemeId);
      if (source != null) {
        result.add(source);
      }
    }
  }
  return result;
}

/// Return the review card ids bound to a lesson's concepts.
List<String> reviewCardIdsForLesson(
  LanguageCollection collection,
  String lessonId,
) {
  LessonNode? lesson;
  for (final candidate in collection.lessonNodes) {
    if (candidate.id == lessonId) {
      lesson = candidate;
      break;
    }
  }
  if (lesson == null) {
    return [];
  }

  final cards = <String>[];
  for (final binding in collection.reviewBindings) {
    if (lesson.conceptIds.contains(binding.itemId)) {
      cards.add(binding.engramCardId);
    }
  }
  return cards;
}

Lexeme? _findLexeme(LanguageCollection collection, String id) {
  for (final lexeme in collection.lexemes) {
    if (lexeme.id == id) {
      return lexeme;
    }
  }
  return null;
}

/// Render [s] as `Some("...")` or `None`, like `Option<String>`'s `Debug`.
String _o(String? s) => s == null ? 'None' : 'Some(${_q(s)})';

/// Quote [s] like Rust's `{:?}` Debug format for strings.
String _q(String s) => '"${_debugEscape(s)}"';

/// Escape [s] like Rust's `{:?}` Debug format for strings.
///
/// Short forms (`\"`, `\\`, `\n`, `\r`, `\t`, `\0`), then
/// `\u{hex}` for every other non-printable scalar: C0, DEL, C1,
/// spaces other than U+0020, line/paragraph separators, format
/// controls, private use, and noncharacters. Adapted from the
/// probe-verified lane-46 table.
///
/// Known boundary (shared with lane 46): unassigned (Cn)
/// scalars print raw here while Rust escapes them — matching
/// that needs Rust's exact Unicode tables. Differentials keep
/// display strings away from Cn scalars.
String _debugEscape(String s) {
  final out = StringBuffer();
  for (final rune in s.runes) {
    if (rune == 0x22) {
      out.write('\\"');
    } else if (rune == 0x5C) {
      out.write('\\\\');
    } else if (rune == 0x0A) {
      out.write('\\n');
    } else if (rune == 0x0D) {
      out.write('\\r');
    } else if (rune == 0x09) {
      out.write('\\t');
    } else if (rune == 0x00) {
      out.write('\\0');
    } else if (rune < 0x20 ||
        (rune >= 0x7F && rune <= 0x9F) ||
        _isUnprintable(rune)) {
      out.write('\\u{${rune.toRadixString(16)}}');
    } else {
      out.writeCharCode(rune);
    }
  }
  return out.toString();
}

/// Non-printable scalars above U+009F, as inclusive ranges: Zs
/// sans space, Zl, Zp, Cf, Co, and FDD0–FDEF (noncharacters
/// U+nFFFE/F are handled by the trailing rule).
bool _isUnprintable(int r) {
  const ranges = [
    (0xA0, 0xA0),
    (0x1680, 0x1680),
    (0x2000, 0x200A),
    (0x2028, 0x2029),
    (0x202F, 0x202F),
    (0x205F, 0x205F),
    (0x3000, 0x3000),
    (0xAD, 0xAD),
    (0x600, 0x605),
    (0x61C, 0x61C),
    (0x6DD, 0x6DD),
    (0x70F, 0x70F),
    (0x890, 0x891),
    (0x8E2, 0x8E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x13438),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
    (0xE0100, 0xE01EF),
    (0xE000, 0xF8FF),
    (0xF0000, 0xFFFFD),
    (0x100000, 0x10FFFD),
    (0xFDD0, 0xFDEF),
  ];
  for (final range in ranges) {
    if (r >= range.$1 && r <= range.$2) {
      return true;
    }
  }
  return (r & 0xFFFF) >= 0xFFFE;
}
