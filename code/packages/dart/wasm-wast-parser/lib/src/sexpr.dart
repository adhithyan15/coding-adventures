/// Generic S-expression tree — the shared shape both the module
/// parser and the script parser walk.
///
/// The tokenizer only knows about parens/atoms/strings; this module groups
/// a flat token stream into a nested tree, so downstream code walks
/// `(a (b c) d)` as a real tree instead of hand-tracking paren depth
/// everywhere. WAT's own **folded instruction syntax** — `(i32.add
/// (i32.const 1) (local.get 0))` — is exactly this tree shape too, so
/// the instruction encoder walks the same [SExpr.list] nodes module
/// forms do; there is no separate "folded vs. flat" code path.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'errors.dart';
import 'tokenizer.dart';

sealed class SExpr {
  const SExpr();

  /// Byte offset of this form in the source. Declared abstract: every
  /// subclass carries its own `pos` field, so a switch body here would
  /// be unreachable (fields shadow it on every instance).
  int get pos;

  String? asAtom() => switch (this) {
        SExprAtom(:final value) => value,
        _ => null,
      };

  List<SExpr>? asList() => switch (this) {
        SExprList(:final items) => items,
        _ => null,
      };

  /// True when this is a `(head ...)` list whose first item is the atom
  /// `head` — the common "is this form a `func`/`import`/`i32.add`
  /// keyword form" check.
  bool isKeywordList(String head) {
    final self = this;
    return self is SExprList &&
        self.items.isNotEmpty &&
        self.items.first.asAtom() == head;
  }
}

final class SExprAtom extends SExpr {
  const SExprAtom(this.value, this.pos);

  final String value;
  final int pos;

  @override
  bool operator ==(Object other) =>
      other is SExprAtom && other.value == value && other.pos == pos;

  @override
  int get hashCode => Object.hash(value, pos);

  @override
  String toString() => 'Atom($value @ $pos)';
}

final class SExprStr extends SExpr {
  const SExprStr(this.bytes, this.pos);

  final Uint8List bytes;
  final int pos;

  @override
  bool operator ==(Object other) =>
      other is SExprStr &&
      other.pos == pos &&
      _bytesEqual(other.bytes, bytes);

  @override
  int get hashCode => Object.hash(Object.hashAll(bytes), pos);

  @override
  String toString() => 'Str($bytes @ $pos)';
}

final class SExprList extends SExpr {
  const SExprList(this.items, this.pos);

  final List<SExpr> items;
  final int pos;

  @override
  bool operator ==(Object other) =>
      other is SExprList &&
      other.pos == pos &&
      _listEquals(other.items, items);

  @override
  int get hashCode => Object.hash(Object.hashAll(items), pos);

  @override
  String toString() => 'List($items @ $pos)';
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _listEquals<T>(List<T> a, List<T> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// `items[idx]`, turned into a [WastParseError] instead of a caller
/// having to index-panic. Both walkers use it for positional
/// S-expression lists where a required trailing field can simply be
/// *missing* in malformed-but-syntactically-parseable input, and that
/// must produce a clean parse error, not a crash.
SExpr expectGet(List<SExpr> items, int idx) {
  if (idx < 0 || idx >= items.length) throw const UnexpectedEof();
  return items[idx];
}

List<SExpr> parseSource(String src) {
  final tokens = tokenize(src);
  final exprs = parseSexprs(tokens);
  return stripAnnotations(exprs);
}

// ─────────────────────────────────────────────────────────────────────────
// Annotations — WAT's `(@id ...)` custom out-of-band tooling syntax.
// ─────────────────────────────────────────────────────────────────────────

/// Recursively removes annotation forms — `(@id ...)`, used by tooling for
/// source maps and similar metadata that has no effect on module semantics
/// — from a parsed S-expression tree.
///
/// This runs ONCE, immediately after [parseSexprs] builds the tree (see
/// [parseSource]), and removes every annotation at every depth before any
/// semantic code ever sees the tree.
///
/// A list `(head ...)` is an annotation iff `head` is an atom starting
/// with `@`. The annotation's `id` is either the rest of that atom after
/// `@`, or an immediately-adjacent quoted string (checked via byte
/// position, since the tokenizer discards whitespace), which must itself
/// be valid UTF-8. A missing, empty, or non-adjacent id is malformed
/// ([EmptyAnnotationId]). Once a list IS recognized as an annotation,
/// everything else about its contents is simply discarded whole.
List<SExpr> stripAnnotations(List<SExpr> exprs) {
  final out = <SExpr>[];
  for (final e in exprs) {
    final kept = _stripOne(e);
    if (kept != null) out.add(kept);
  }
  return out;
}

bool _isAnnotationHead(List<SExpr> items) =>
    items.isNotEmpty &&
    items.first.asAtom() != null &&
    items.first.asAtom()!.startsWith('@');

/// Validate an annotation list's id. `items[0]` is already known to be
/// an atom starting with `@`.
void _validateAnnotationId(List<SExpr> items) {
  final headAtom = items[0].asAtom()!;
  final headPos = items[0].pos;
  final suffix = headAtom.substring(1);
  if (suffix.isNotEmpty) {
    // e.g. `(@a ...)` -- the id came from the atom itself.
    return;
  }
  // Bare `@` -- the id must come from an immediately-adjacent string.
  if (items.length < 2) throw EmptyAnnotationId(headPos);
  final second = items[1];
  if (second is SExprStr && second.pos == headPos + 1) {
    String text;
    try {
      text = utf8.decode(second.bytes);
    } on FormatException {
      throw InvalidUtf8(second.pos);
    }
    if (text.isEmpty) throw EmptyAnnotationId(headPos);
    return;
  }
  throw EmptyAnnotationId(headPos);
}

SExpr? _stripOne(SExpr e) {
  if (e is! SExprList) return e;
  if (_isAnnotationHead(e.items)) {
    _validateAnnotationId(e.items);
    return null;
  }
  final kept = <SExpr>[];
  for (final item in e.items) {
    final k = _stripOne(item);
    if (k != null) kept.add(k);
  }
  return SExprList(kept, e.pos);
}

/// Nesting depth ceiling for `(...)` forms. Chosen well above anything a
/// real, hand-written `.wat`/`.wast` file plausibly needs, but far below
/// what would exhaust a normal thread's call stack — an adversarially
/// deep input hits [TooDeeplyNested] instead of a hard, uncatchable stack
/// overflow.
const int maxNestingDepth = 512;

List<SExpr> parseSexprs(List<SpannedToken> tokens) {
  final out = <SExpr>[];
  var i = 0;
  while (i < tokens.length) {
    final parsed = _parseOne(tokens, i, 0);
    out.add(parsed.$1);
    i = parsed.$2;
  }
  return out;
}

(SExpr, int) _parseOne(List<SpannedToken> tokens, int i, int depth) {
  if (i < 0 || i >= tokens.length) throw const UnexpectedEof();
  final tok = tokens[i];
  return switch (tok.token) {
    LParen() => _parseList(tokens, i, depth, tok.pos),
    RParen() =>
      throw UnexpectedToken(tok.pos, ')', "an atom, string, or '('"),
    Atom(:final value) => (SExprAtom(value, tok.pos), i + 1),
    Str(:final bytes) => (SExprStr(bytes, tok.pos), i + 1),
  };
}

(SExpr, int) _parseList(
    List<SpannedToken> tokens, int i, int depth, int pos) {
  if (depth >= maxNestingDepth) {
    throw TooDeeplyNested(pos);
  }
  final items = <SExpr>[];
  var j = i + 1;
  while (true) {
    if (j < 0 || j >= tokens.length) throw const UnexpectedEof();
    final t = tokens[j];
    if (t.token is RParen) {
      j += 1;
      break;
    }
    final child = _parseOne(tokens, j, depth + 1);
    items.add(child.$1);
    j = child.$2;
  }
  return (SExprList(items, pos), j);
}
