/// Strict phase 1 State Machine Markup reader: line documents, the
/// TOML-compatible value subset, and typed definition building.
library;

import 'dart:convert';

import 'package:coding_adventures_state_machine/state_machine.dart';

import 'errors.dart';

/// The current State Machine Markup document version.
const String stateMachineMarkupFormat = 'state-machine/v1';

/// Parse State Machine Markup v1 text into a raw document.
RawDocument parseDocument(String source) {
  if (utf8.encode(source).length > maxSourceBytes) {
    throw MarkupSourceTooLarge(
        len: utf8.encode(source).length, max: maxSourceBytes);
  }

  final document = RawDocument();
  var section = const DocumentSection.root();
  final lines = _splitLines(source);
  var lineIndex = 0;

  while (lineIndex < lines.length) {
    final lineNumber = lineIndex + 1;
    final rawLine = _trimEndCr(lines[lineIndex]);
    if (utf8.encode(rawLine).length > maxLineBytes) {
      throw MarkupLineTooLong(
          line: lineNumber,
          len: utf8.encode(rawLine).length,
          max: maxLineBytes);
    }

    final line = _stripComment(rawLine).trim();
    if (line.isEmpty) {
      lineIndex += 1;
      continue;
    }

    if (line.startsWith('[[')) {
      if (!line.endsWith(']]')) {
        throw _parseError(lineNumber, 1, 'array table header is not closed');
      }
      final table = line.substring(2, line.length - 2).trim();
      switch (table) {
        case 'states':
          if (document.states.length >= maxStates) {
            throw MarkupTooManyStates(
                count: document.states.length + 1, max: maxStates);
          }
          document.states.add({});
          section = DocumentSection.state(document.states.length - 1);
        case 'tokens':
          document.tokens.add({});
          section = DocumentSection.token(document.tokens.length - 1);
        case 'inputs':
          document.inputs.add({});
          section = DocumentSection.input(document.inputs.length - 1);
        case 'registers':
          document.registers.add({});
          section = DocumentSection.register(document.registers.length - 1);
        case 'guards':
          document.guards.add({});
          section = DocumentSection.guard(document.guards.length - 1);
        case 'fixtures':
          document.fixtures.add({});
          section = DocumentSection.fixture(document.fixtures.length - 1);
        case 'transitions':
          if (document.transitions.length >= maxTransitions) {
            // Defensive: 16385 headers need >278KB, so the 256KiB source
            // limit always fires first (same in the reference).
            // coverage:ignore-start
            throw MarkupTooManyTransitions(
                count: document.transitions.length + 1, max: maxTransitions);
            // coverage:ignore-end
          }
          document.transitions.add({});
          section = DocumentSection.transition(document.transitions.length - 1);
        default:
          throw MarkupUnsupportedTable(table: table, line: lineNumber);
      }
      lineIndex += 1;
      continue;
    }

    if (line.startsWith('[')) {
      throw MarkupUnsupportedTable(table: line, line: lineNumber);
    }

    final collected = _collectStatement(lines, lineIndex);
    final statement = collected.$1;
    final consumedUntil = collected.$2;
    final eq = statement.indexOf('=');
    if (eq < 0) {
      throw _parseError(lineNumber, 1, 'expected key = value');
    }
    final key = statement.substring(0, eq).trim();
    final valueSource = statement.substring(eq + 1);
    if (key.isEmpty) {
      throw _parseError(lineNumber, 1, 'key must not be empty');
    }
    if (key.contains('.')) {
      throw _parseError(
          lineNumber, 1, 'dotted keys are outside the phase 1 profile');
    }
    if (!key.runes.every((c) => _isAsciiAlphanumeric(c) || c == 0x5f)) {
      throw _parseError(lineNumber, 1,
          'keys may contain only ASCII letters, digits, and underscores');
    }

    final table = section.name;
    if (!section.fieldAllowed(key)) {
      throw MarkupUnsupportedField(table: table, field: key, line: lineNumber);
    }
    final value = parseValue(valueSource.trim(), lineNumber);
    final fields = document.fieldsFor(section);
    if (fields.containsKey(key)) {
      throw MarkupDuplicateKey(
          table: section.name, field: key, line: lineNumber);
    }
    fields[key] = value;
    lineIndex = consumedUntil + 1;
  }

  return document;
}

/// A parsed line document, before typed definition building.
class RawDocument {
  final Map<String, MarkupValue> root = {};
  final List<Map<String, MarkupValue>> states = [];
  final List<Map<String, MarkupValue>> transitions = [];
  final List<Map<String, MarkupValue>> tokens = [];
  final List<Map<String, MarkupValue>> inputs = [];
  final List<Map<String, MarkupValue>> registers = [];
  final List<Map<String, MarkupValue>> guards = [];
  final List<Map<String, MarkupValue>> fixtures = [];

  Map<String, MarkupValue> fieldsFor(DocumentSection section) {
    return switch (section) {
      DocumentSectionRoot() => root,
      DocumentSectionState(index: final i) => states[i],
      DocumentSectionTransition(index: final i) => transitions[i],
      DocumentSectionToken(index: final i) => tokens[i],
      DocumentSectionInput(index: final i) => inputs[i],
      DocumentSectionRegister(index: final i) => registers[i],
      DocumentSectionGuard(index: final i) => guards[i],
      DocumentSectionFixture(index: final i) => fixtures[i],
    };
  }

  /// Build a typed definition from this raw document.
  StateMachineDefinition intoDefinition() {
    final format = _requiredString(root, 'format', 'root');
    if (format != stateMachineMarkupFormat) {
      throw MarkupInvalidFormat(found: format);
    }
    final name = _requiredString(root, 'name', 'root');
    final kind = parseKind(_requiredString(root, 'kind', 'root'));

    final definition = StateMachineDefinition(name: name, kind: kind);
    final withRoot = definition.copyWith(
      version: _optionalString(root, 'version', 'root'),
      profile: _optionalString(root, 'profile', 'root'),
      initial: _optionalString(root, 'initial', 'root'),
      done: _optionalString(root, 'done', 'root'),
      alphabet: (_optionalArray(root, 'alphabet', 'root')) ?? const <String>[],
      stackAlphabet:
          (_optionalArray(root, 'stack_alphabet', 'root')) ?? const <String>[],
      initialStack: _optionalString(root, 'initial_stack', 'root'),
      runtimeMin: _optionalString(root, 'runtime_min', 'root'),
      includes: (_optionalArray(root, 'includes', 'root')) ?? const <String>[],
    );
    var built = withRoot;

    built = built.copyWith(tokens: [
      for (var index = 0; index < tokens.length; index++)
        TokenDefinition(
          name: _requiredString(tokens[index], 'name', 'tokens[$index]'),
          fields: (_optionalArray(tokens[index], 'fields', 'tokens[$index]')) ??
              const <String>[],
        ),
    ]);

    built = built.copyWith(inputs: [
      for (var index = 0; index < inputs.length; index++)
        InputDefinition(
          id: _requiredString(inputs[index], 'id', 'inputs[$index]'),
          matcher: _requiredMatcher(inputs[index], 'matcher', 'inputs[$index]'),
        ),
    ]);

    built = built.copyWith(registers: [
      for (var index = 0; index < registers.length; index++)
        RegisterDefinition(
          id: _requiredString(registers[index], 'id', 'registers[$index]'),
          typeName:
              _requiredString(registers[index], 'type', 'registers[$index]'),
        ),
    ]);

    built = built.copyWith(guards: [
      for (var index = 0; index < guards.length; index++)
        GuardDefinition(
          id: _requiredString(guards[index], 'id', 'guards[$index]'),
        ),
    ]);

    built = built.copyWith(fixtures: [
      for (var index = 0; index < fixtures.length; index++)
        FixtureDefinition(
          name: _requiredString(fixtures[index], 'name', 'fixtures[$index]'),
          input: _requiredString(fixtures[index], 'input', 'fixtures[$index]'),
          tokens:
              (_optionalArray(fixtures[index], 'tokens', 'fixtures[$index]')) ??
                  const <String>[],
        ),
    ]);

    built = built.copyWith(states: [
      for (var index = 0; index < states.length; index++)
        StateDefinition(
          id: _requiredString(states[index], 'id', 'states[$index]'),
          initial:
              (_optionalBool(states[index], 'initial', 'states[$index]')) ??
                  false,
          accepting:
              (_optionalBool(states[index], 'accepting', 'states[$index]')) ??
                  false,
          finalState:
              (_optionalBool(states[index], 'final', 'states[$index]')) ??
                  false,
          externalEntry: (_optionalBool(
                  states[index], 'external_entry', 'states[$index]')) ??
              false,
        ),
    ]);

    built = built.copyWith(transitions: [
      for (var index = 0; index < transitions.length; index++)
        _transitionDefinition(transitions[index], 'transitions[$index]'),
    ]);

    return built;
  }
}

/// A value in the TOML-compatible subset.
sealed class MarkupValue {
  const MarkupValue();
}

/// A basic string value.
final class MarkupString extends MarkupValue {
  const MarkupString(this.value);
  final String value;
}

/// A boolean value.
final class MarkupBool extends MarkupValue {
  const MarkupBool(this.value);
  final bool value;
}

/// A string array value.
final class MarkupArray extends MarkupValue {
  const MarkupArray(this.values);
  final List<String> values;
}

/// An inline table value.
final class MarkupTable extends MarkupValue {
  const MarkupTable(this.fields);
  final Map<String, MarkupValue> fields;
}

/// The table a parsed line belongs to.
sealed class DocumentSection {
  const DocumentSection();

  /// The root table.
  const factory DocumentSection.root() = DocumentSectionRoot;

  /// A `[[states]]` table by index.
  const factory DocumentSection.state(int index) = DocumentSectionState;

  /// A `[[transitions]]` table by index.
  const factory DocumentSection.transition(int index) =
      DocumentSectionTransition;

  /// A `[[tokens]]` table by index.
  const factory DocumentSection.token(int index) = DocumentSectionToken;

  /// An `[[inputs]]` table by index.
  const factory DocumentSection.input(int index) = DocumentSectionInput;

  /// A `[[registers]]` table by index.
  const factory DocumentSection.register(int index) = DocumentSectionRegister;

  /// A `[[guards]]` table by index.
  const factory DocumentSection.guard(int index) = DocumentSectionGuard;

  /// A `[[fixtures]]` table by index.
  const factory DocumentSection.fixture(int index) = DocumentSectionFixture;

  /// The diagnostic table name (`root`, `states[0]`, ...).
  String get name => switch (this) {
        DocumentSectionRoot() => 'root',
        DocumentSectionState(index: final i) => 'states[$i]',
        DocumentSectionTransition(index: final i) => 'transitions[$i]',
        DocumentSectionToken(index: final i) => 'tokens[$i]',
        DocumentSectionInput(index: final i) => 'inputs[$i]',
        DocumentSectionRegister(index: final i) => 'registers[$i]',
        DocumentSectionGuard(index: final i) => 'guards[$i]',
        DocumentSectionFixture(index: final i) => 'fixtures[$i]',
      };

  /// Whether [field] is allowed in this section's phase 1 profile.
  bool fieldAllowed(String field) {
    return switch (this) {
      DocumentSectionRoot() => const {
          'format',
          'name',
          'kind',
          'version',
          'profile',
          'initial',
          'done',
          'alphabet',
          'stack_alphabet',
          'initial_stack',
          'runtime_min',
          'includes',
        }.contains(field),
      DocumentSectionState() => const {
          'id',
          'initial',
          'accepting',
          'final',
          'external_entry',
        }.contains(field),
      DocumentSectionToken() => field == 'name' || field == 'fields',
      DocumentSectionInput() => field == 'id' || field == 'matcher',
      DocumentSectionRegister() => field == 'id' || field == 'type',
      DocumentSectionGuard() => field == 'id',
      DocumentSectionFixture() =>
        field == 'name' || field == 'input' || field == 'tokens',
      DocumentSectionTransition() => const {
          'from',
          'on',
          'matcher',
          'to',
          'guard',
          'stack_pop',
          'stack_push',
          'actions',
          'consume',
        }.contains(field),
    };
  }
}

/// The root table.
final class DocumentSectionRoot extends DocumentSection {
  const DocumentSectionRoot();
}

/// A `[[states]]` table by index.
final class DocumentSectionState extends DocumentSection {
  const DocumentSectionState(this.index);
  final int index;
}

/// A `[[transitions]]` table by index.
final class DocumentSectionTransition extends DocumentSection {
  const DocumentSectionTransition(this.index);
  final int index;
}

/// A `[[tokens]]` table by index.
final class DocumentSectionToken extends DocumentSection {
  const DocumentSectionToken(this.index);
  final int index;
}

/// An `[[inputs]]` table by index.
final class DocumentSectionInput extends DocumentSection {
  const DocumentSectionInput(this.index);
  final int index;
}

/// A `[[registers]]` table by index.
final class DocumentSectionRegister extends DocumentSection {
  const DocumentSectionRegister(this.index);
  final int index;
}

/// A `[[guards]]` table by index.
final class DocumentSectionGuard extends DocumentSection {
  const DocumentSectionGuard(this.index);
  final int index;
}

/// A `[[fixtures]]` table by index.
final class DocumentSectionFixture extends DocumentSection {
  const DocumentSectionFixture(this.index);
  final int index;
}

/// Build one transition definition from a raw transition table.
TransitionDefinition _transitionDefinition(
    Map<String, MarkupValue> transition, String table) {
  final matcher = _optionalMatcher(transition, 'matcher', table);
  final rawOn = _optionalString(transition, 'on', table);
  final String? on = (rawOn != null && rawOn != 'epsilon') ? rawOn : null;
  final toValue = transition['to'];
  final List<String> to;
  if (toValue is MarkupString) {
    to = [toValue.value];
  } else if (toValue is MarkupArray) {
    to = List<String>.of(toValue.values);
  } else if (toValue == null) {
    throw MarkupMissingField(table: table, field: 'to');
  } else {
    throw MarkupInvalidField(
        table: table, field: 'to', expected: 'a string or string array');
  }
  return TransitionDefinition(
    from: _requiredString(transition, 'from', table),
    on: on,
    matcher: matcher,
    to: to,
    guard: _optionalString(transition, 'guard', table),
    stackPop: _optionalString(transition, 'stack_pop', table),
    stackPush:
        (_optionalArray(transition, 'stack_push', table)) ?? const <String>[],
    actions: (_optionalArray(transition, 'actions', table)) ?? const <String>[],
    consume: (_optionalBool(transition, 'consume', table)) ?? true,
  );
}

/// Parse a machine kind name.
MachineKind parseKind(String kind) {
  return switch (kind) {
    'dfa' => MachineKind.dfa,
    'nfa' => MachineKind.nfa,
    'pda' => MachineKind.pda,
    'modal' => MachineKind.modal,
    'statechart' => MachineKind.statechart,
    'transducer' => MachineKind.transducer,
    _ => throw MarkupUnknownKind(kind: kind),
  };
}

/// Split source into lines like Rust `str::lines` (no empty tail).
List<String> _splitLines(String source) {
  final lines = source.split('\n');
  if (source.endsWith('\n')) lines.removeLast();
  return lines;
}

/// Strip all trailing carriage returns.
String _trimEndCr(String line) {
  var end = line.length;
  while (end > 0 && line.codeUnitAt(end - 1) == 0x0d) {
    end -= 1;
  }
  return line.substring(0, end);
}

/// Collect one (possibly multi-line) statement starting at [startIndex].
/// Returns the statement text and the index of its last line.
(String, int) _collectStatement(List<String> lines, int startIndex) {
  var statement = _stripComment(_trimEndCr(lines[startIndex])).trim();
  var current = startIndex;

  while (!_valueIsClosed(statement)) {
    current += 1;
    if (current >= lines.length) {
      throw _parseError(startIndex + 1, 1, 'value is not closed');
    }
    final rawLine = _trimEndCr(lines[current]);
    if (utf8.encode(rawLine).length > maxLineBytes) {
      throw MarkupLineTooLong(
          line: current + 1,
          len: utf8.encode(rawLine).length,
          max: maxLineBytes);
    }
    statement = '$statement\n${_stripComment(rawLine).trim()}';
  }

  return (statement, current);
}

/// Whether a statement's value part is syntactically complete.
/// Statements without `=` count as closed (the missing-`=` error is
/// reported later, at key/value splitting).
bool _valueIsClosed(String statement) {
  final eq = statement.indexOf('=');
  if (eq < 0) return true;
  final value = statement.substring(eq + 1).trim();

  var inString = false;
  var escaped = false;
  var bracketDepth = 0;
  var braceDepth = 0;

  for (final ch in value.runes) {
    if (inString) {
      if (escaped) {
        escaped = false;
      } else if (ch == 0x5c) {
        escaped = true;
      } else if (ch == 0x22) {
        inString = false;
      }
      continue;
    }
    switch (ch) {
      case 0x22:
        inString = true;
      case 0x5b:
        bracketDepth += 1;
      case 0x5d:
        bracketDepth = bracketDepth > 0 ? bracketDepth - 1 : 0;
      case 0x7b:
        braceDepth += 1;
      case 0x7d:
        braceDepth = braceDepth > 0 ? braceDepth - 1 : 0;
    }
  }

  return !inString && bracketDepth == 0 && braceDepth == 0;
}

/// Parse one value, rejecting trailing characters.
MarkupValue parseValue(String source, int line) {
  final parsed = _parseValuePrefix(source, line);
  _requireEmpty(parsed.$2, line);
  return parsed.$1;
}

/// Parse one value prefix, returning the value and the rest.
(MarkupValue, String) _parseValuePrefix(String source, int line) {
  final text = source.trimLeft();
  if (text.startsWith('"')) {
    final parsed = _parseQuotedString(text, line);
    return (MarkupString(parsed.$1), parsed.$2);
  }
  if (text.startsWith('[')) {
    final parsed = _parseArrayPrefix(text, line);
    return (MarkupArray(parsed.$1), parsed.$2);
  }
  if (text.startsWith('{')) {
    final parsed = _parseInlineTablePrefix(text, line);
    return (MarkupTable(parsed.$1), parsed.$2);
  }
  if (text.startsWith('true') && _boundaryAfter(text, 4)) {
    return (const MarkupBool(true), text.substring(4));
  }
  if (text.startsWith('false') && _boundaryAfter(text, 5)) {
    return (const MarkupBool(false), text.substring(5));
  }
  if (text.isEmpty) {
    throw _parseError(line, 1, 'missing value');
  }
  throw _parseError(line, 1,
      'expected a basic string, boolean, string array, or inline table value');
}

/// Whether the character at UTF-16 [index] ends a `true`/`false`
/// literal: end of input, whitespace, or `,`, `}`, `]`.
bool _boundaryAfter(String text, int index) {
  if (index >= text.length) return true;
  final unit = text.codeUnitAt(index);
  if (unit == 0x2c || unit == 0x7d || unit == 0x5d) return true;
  if (unit >= 0xd800 && unit <= 0xdbff && index + 1 < text.length) {
    // Astral scalar: never a boundary character.
    return false;
  }
  return _isWhitespace(unit);
}

/// Whitespace per Rust `char::is_whitespace` (proven identical to
/// Dart's `trim` over U+0000..U+3001).
bool _isWhitespace(int rune) {
  return const {
    0x09,
    0x0a,
    0x0b,
    0x0c,
    0x0d,
    0x20,
    0x85,
    0xa0,
    0x1680,
    0x2000,
    0x2001,
    0x2002,
    0x2003,
    0x2004,
    0x2005,
    0x2006,
    0x2007,
    0x2008,
    0x2009,
    0x200a,
    0x2028,
    0x2029,
    0x202f,
    0x205f,
    0x3000,
  }.contains(rune);
}

/// Whether [rune] is an ASCII letter or digit.
bool _isAsciiAlphanumeric(int rune) {
  return (rune >= 0x30 && rune <= 0x39) ||
      (rune >= 0x41 && rune <= 0x5a) ||
      (rune >= 0x61 && rune <= 0x7a);
}

/// Parse an array value prefix, returning the items and the rest.
(List<String>, String) _parseArrayPrefix(String source, int line) {
  if (!source.startsWith('[')) {
    // Defensive: the caller only invokes this when the source starts
    // with `[`, on the same immutable string.
    // coverage:ignore-start
    throw _parseError(line, 1, 'array must start with `[`');
    // coverage:ignore-end
  }
  var rest = source.substring(1);
  final values = <String>[];

  while (true) {
    rest = rest.trimLeft();
    if (rest.startsWith(']')) {
      return (values, rest.substring(1));
    }
    if (values.length >= maxArrayItems) {
      throw MarkupTooManyArrayItems(
          line: line, count: values.length + 1, max: maxArrayItems);
    }
    if (!rest.startsWith('"')) {
      throw _parseError(line, 1, 'arrays may contain only strings');
    }
    final parsed = _parseQuotedString(rest, line);
    values.add(parsed.$1);
    rest = parsed.$2.trimLeft();
    if (rest.startsWith(',')) {
      rest = rest.substring(1);
      continue;
    }
    if (rest.startsWith(']')) {
      return (values, rest.substring(1));
    }
    throw _parseError(line, 1, 'expected `,` or `]` after array item');
  }
}

/// Parse an inline table prefix, returning the fields and the rest.
(Map<String, MarkupValue>, String) _parseInlineTablePrefix(
    String source, int line) {
  if (!source.startsWith('{')) {
    // Defensive: the caller only invokes this when the source starts
    // with `{`, on the same immutable string.
    // coverage:ignore-start
    throw _parseError(line, 1, 'inline table must start with `{`');
    // coverage:ignore-end
  }
  var rest = source.substring(1);
  final fields = <String, MarkupValue>{};

  while (true) {
    rest = rest.trimLeft();
    if (rest.startsWith('}')) {
      return (fields, rest.substring(1));
    }
    final eq = rest.indexOf('=');
    if (eq < 0) {
      throw _parseError(line, 1, 'inline table entry must be `key = value`');
    }
    final key = rest.substring(0, eq).trim();
    if (key.isEmpty) {
      throw _parseError(line, 1, 'inline table key must not be empty');
    }
    if (!key.runes.every((ch) => _isAsciiAlphanumeric(ch) || ch == 0x5f)) {
      throw _parseError(line, 1,
          'inline table keys may contain only ASCII letters, digits, and underscores');
    }
    final parsed = _parseValuePrefix(rest.substring(eq + 1).trimLeft(), line);
    if (fields.containsKey(key)) {
      throw MarkupDuplicateKey(table: 'inline_table', field: key, line: line);
    }
    fields[key] = parsed.$1;
    rest = parsed.$2.trimLeft();
    if (rest.startsWith(',')) {
      rest = rest.substring(1);
      continue;
    }
    if (rest.startsWith('}')) {
      return (fields, rest.substring(1));
    }
    throw _parseError(line, 1, 'expected `,` or `}` after inline table entry');
  }
}

/// Defensive input limits, matching the reference.
const int maxSourceBytes = 256 * 1024;
const int maxLineBytes = 8 * 1024;
const int maxStates = 4096;
const int maxTransitions = 16384;
const int maxArrayItems = 4096;

/// Rune cursor tracking UTF-16 and byte offsets, so columns match the
/// reference's byte indexing exactly.
class _Cursor {
  _Cursor._(this.text, this.runes, this.utf16Starts, this.byteStarts);

  factory _Cursor.of(String text) {
    final runes = text.runes.toList();
    final utf16Starts = <int>[0];
    final byteStarts = <int>[0];
    for (final r in runes) {
      utf16Starts.add(utf16Starts.last + (r > 0xffff ? 2 : 1));
      byteStarts.add(byteStarts.last + _utf8Length(r));
    }
    return _Cursor._(text, runes, utf16Starts, byteStarts);
  }

  final String text;
  final List<int> runes;
  final List<int> utf16Starts;
  final List<int> byteStarts;

  int get length => runes.length;

  // Only read by the unreachable not-closed diagnostic below.
  int get totalBytes => byteStarts.last; // coverage:ignore-line

  /// The source text from rune [pos] onward.
  String restFrom(int pos) => text.substring(utf16Starts[pos]);
}

/// UTF-8 length of one scalar (lone surrogates count WTF-8 style).
int _utf8Length(int rune) {
  if (rune < 0x80) return 1;
  if (rune < 0x800) return 2;
  if (rune < 0x10000) return 3;
  return 4;
}

/// Whether [rune] is a control character (Rust `char::is_control`).
bool _isControl(int rune) {
  return rune < 0x20 || (rune >= 0x7f && rune <= 0x9f);
}

/// Parse a quoted string, returning the value and the rest.
(String, String) _parseQuotedString(String source, int line) {
  final cur = _Cursor.of(source);
  if (cur.length == 0 || cur.runes[0] != 0x22) {
    // Defensive: callers only pass text starting with a quote.
    // coverage:ignore-start
    throw _parseError(line, 1, 'string must start with a quote');
    // coverage:ignore-end
  }

  final out = StringBuffer();
  var i = 1;
  while (i < cur.length) {
    final r = cur.runes[i];
    final byteIndex = cur.byteStarts[i];
    if (r == 0x22) {
      return (out.toString(), cur.restFrom(i + 1));
    }
    if (r == 0x5c) {
      final backslashColumn = byteIndex + 1;
      i += 1;
      if (i >= cur.length) {
        // Defensive: statement collection only yields closed values.
        // coverage:ignore-start
        throw _parseError(
            line, backslashColumn, 'escape sequence is incomplete');
        // coverage:ignore-end
      }
      final e = cur.runes[i];
      switch (e) {
        case 0x22:
          out.writeCharCode(0x22);
          i += 1;
        case 0x5c:
          out.writeCharCode(0x5c);
          i += 1;
        case 0x2f:
          out.writeCharCode(0x2f);
          i += 1;
        case 0x62:
          out.writeCharCode(0x08);
          i += 1;
        case 0x66:
          out.writeCharCode(0x0c);
          i += 1;
        case 0x6e:
          out.writeCharCode(0x0a);
          i += 1;
        case 0x72:
          out.writeCharCode(0x0d);
          i += 1;
        case 0x74:
          out.writeCharCode(0x09);
          i += 1;
        case 0x75:
          final read = _readUnicodeEscape(cur, i, line, backslashColumn, 4);
          out.writeCharCode(read.$1);
          i = read.$2;
        case 0x55:
          final read = _readUnicodeEscape(cur, i, line, backslashColumn, 8);
          out.writeCharCode(read.$1);
          i = read.$2;
        default:
          throw _parseError(
              line, backslashColumn, 'unsupported string escape sequence');
      }
      continue;
    }
    if (_isControl(r)) {
      throw _parseError(
          line, byteIndex + 1, 'control characters must be escaped');
    }
    out.writeCharCode(r);
    i += 1;
  }

  // Defensive: statement collection only yields closed values.
  // coverage:ignore-start
  throw _parseError(line, cur.totalBytes, 'string is not closed');
  // coverage:ignore-end
}

/// Read a fixed-width hex escape after `u`/`U` at rune [pos].
/// Returns the scalar value and the position after the digits.
(int, int) _readUnicodeEscape(
    _Cursor cur, int pos, int line, int column, int width) {
  var value = 0;
  var i = pos + 1;
  for (var k = 0; k < width; k++) {
    if (i >= cur.length) {
      // Defensive: statement collection only yields closed values.
      // coverage:ignore-start
      throw _parseError(line, column, 'unicode escape is incomplete');
      // coverage:ignore-end
    }
    final digit = _hexDigit(cur.runes[i]);
    if (digit == null) {
      throw _parseError(
          line, column, 'unicode escape contains a non-hex digit');
    }
    value = (value << 4) | digit;
    i += 1;
  }
  if (value > 0x10ffff || (value >= 0xd800 && value <= 0xdfff)) {
    throw _parseError(
        line, column, 'unicode escape is not a valid scalar value');
  }
  return (value, i);
}

/// ASCII hex digit value, or null.
int? _hexDigit(int rune) {
  if (rune >= 0x30 && rune <= 0x39) return rune - 0x30;
  if (rune >= 0x61 && rune <= 0x66) return rune - 0x61 + 10;
  if (rune >= 0x41 && rune <= 0x46) return rune - 0x41 + 10;
  return null;
}

/// Reject non-blank trailing characters after a value.
void _requireEmpty(String rest, int line) {
  if (rest.trim().isNotEmpty) {
    throw _parseError(line, 1, 'unexpected trailing characters after value');
  }
}

/// Strip a `#` comment starting outside any string.
String _stripComment(String line) {
  var inString = false;
  var escaped = false;
  final units = line.codeUnits;
  for (var i = 0; i < units.length; i++) {
    final ch = units[i];
    if (inString) {
      if (escaped) {
        escaped = false;
      } else if (ch == 0x5c) {
        escaped = true;
      } else if (ch == 0x22) {
        inString = false;
      }
      continue;
    }
    if (ch == 0x22) {
      inString = true;
    } else if (ch == 0x23) {
      return line.substring(0, i);
    }
  }
  return line;
}

/// Read a required string field.
String _requiredString(
    Map<String, MarkupValue> fields, String field, String table) {
  final value = fields[field];
  if (value is MarkupString) return value.value;
  if (value == null) {
    throw MarkupMissingField(table: table, field: field);
  }
  throw MarkupInvalidField(table: table, field: field, expected: 'a string');
}

/// Read an optional string field.
String? _optionalString(
    Map<String, MarkupValue> fields, String field, String table) {
  final value = fields[field];
  if (value == null) return null;
  if (value is MarkupString) return value.value;
  throw MarkupInvalidField(table: table, field: field, expected: 'a string');
}

/// Read an optional boolean field.
bool? _optionalBool(
    Map<String, MarkupValue> fields, String field, String table) {
  final value = fields[field];
  if (value == null) return null;
  if (value is MarkupBool) return value.value;
  throw MarkupInvalidField(table: table, field: field, expected: 'a boolean');
}

/// Read an optional string-array field.
List<String>? _optionalArray(
    Map<String, MarkupValue> fields, String field, String table) {
  final value = fields[field];
  if (value == null) return null;
  if (value is MarkupArray) return List<String>.of(value.values);
  throw MarkupInvalidField(
      table: table, field: field, expected: 'a string array');
}

/// Read a required matcher field.
MatcherDefinition _requiredMatcher(
    Map<String, MarkupValue> fields, String field, String table) {
  final matcher = _optionalMatcher(fields, field, table);
  if (matcher == null) {
    throw MarkupMissingField(table: table, field: field);
  }
  return matcher;
}

/// Read an optional matcher field.
MatcherDefinition? _optionalMatcher(
    Map<String, MarkupValue> fields, String field, String table) {
  final value = fields[field];
  if (value == null) return null;
  if (value is MarkupTable) {
    return _parseMatcherTable(value.fields, table);
  }
  throw MarkupInvalidField(
      table: table, field: field, expected: 'an inline table');
}

/// Build a matcher from an inline table (exactly one key).
MatcherDefinition _parseMatcherTable(
    Map<String, MarkupValue> fields, String context) {
  if (fields.length != 1) {
    throw MarkupInvalidMatcher(
        context: context,
        message: 'matcher tables must contain exactly one key');
  }
  final kind = fields.keys.single;
  final value = fields[kind];
  if (kind == 'literal' && value is MarkupString) {
    return MatcherDefinition.literal(value.value);
  }
  if (kind == 'eof' && value is MarkupBool) {
    if (!value.value) {
      throw MarkupInvalidMatcher(
          context: context, message: '`eof` must be true when present');
    }
    return const MatcherDefinition.eof();
  }
  if (kind == 'anything' && value is MarkupBool) {
    if (!value.value) {
      throw MarkupInvalidMatcher(
          context: context, message: '`anything` must be true when present');
    }
    return const MatcherDefinition.anything();
  }
  if (kind == 'class' && value is MarkupString) {
    return MatcherDefinition.class_(value.value);
  }
  if (kind == 'one_of' && value is MarkupString) {
    return MatcherDefinition.oneOf(value.value);
  }
  if (kind == 'range' && value is MarkupArray && value.values.length == 2) {
    return MatcherDefinition.range(
        start: value.values[0], end: value.values[1]);
  }
  if (kind == 'any_of_classes' && value is MarkupArray) {
    return MatcherDefinition.anyOfClasses(List<String>.of(value.values));
  }
  if (kind == 'lookahead' && value is MarkupTable) {
    return MatcherDefinition.lookahead(
        _parseMatcherTable(value.fields, context));
  }
  throw MarkupInvalidMatcher(
      context: context, message: 'unsupported matcher entry `$kind`');
}

/// Build a parse error (thrown by the caller).
StateMachineMarkupError _parseError(int line, int column, String message) {
  return MarkupParse(line: line, column: column, message: message);
}
