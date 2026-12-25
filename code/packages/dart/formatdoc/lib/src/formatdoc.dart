/// Wadler-style document algebra for pretty-printers.
///
/// Dart lane of the Rust `format-doc` crate (itself a port of
/// P2D03, the TypeScript `@coding-adventures/format-doc`): the
/// semantic IR every formatter builds. Language-specific formatters
/// compile AST + trivia + rules to [Doc]; [layoutDoc] realises it to
/// a [DocLayoutTree]; [renderText] flattens a tree to a plain dump.
///
/// Naming follows Dart conventions (camelCase): `layout_doc` is
/// [layoutDoc], `render_text` is [renderText], `if_break` is
/// [ifBreak], `print_width` is [LayoutOptions.printWidth], and so on.
/// Error text uses the Dart names. Behaviour — including builder
/// normalisation, group fitting, span coalescing, and the
/// zero-width error — mirrors the crate exactly.
///
/// Two deliberate representation notes:
///
/// * Rust counts widths in Unicode scalar values (`chars().count()`).
///   Dart's [String.length] counts UTF-16 code units, so every width
///   here uses [String.runes] length instead.
/// * [Doc] intentionally has no `==`, mirroring the crate (whose
///   `Doc` derives only `Debug` + `Clone`): structural assertions in
///   tests match on the variants. The layout types do implement
///   `==`/hashCode — the crate derives `PartialEq` for them.
library;

/// Package version. Kept in source for cross-package smoke tests.
const String version = '0.1.0';

/// Default indent width (columns added per indent level).
const int defaultIndentWidth = 2;

/// Default line height (rows added per logical line).
const int defaultLineHeight = 1;

// ---------------------------------------------------------------------------
// Annotations
// ---------------------------------------------------------------------------

/// Metadata attached to emitted spans by [annotate].
///
/// The crate marks this `#[non_exhaustive]`; no other variants exist,
/// so the Dart lane seals the hierarchy. Switches over it are
/// exhaustive here.
sealed class DocAnnotation {
  const DocAnnotation();
}

/// String annotation (token kind, semantic-token name, etc.).
final class DocAnnotationStr extends DocAnnotation {
  const DocAnnotationStr(this.value);
  final String value;

  @override
  bool operator ==(Object other) =>
      other is DocAnnotationStr && other.value == value;

  @override
  int get hashCode => Object.hash(DocAnnotationStr, value);

  @override
  String toString() => 'DocAnnotation.str($value)';
}

/// Integer annotation (node id, source offset, etc.).
final class DocAnnotationInt extends DocAnnotation {
  const DocAnnotationInt(this.value);
  final int value;

  @override
  bool operator ==(Object other) =>
      other is DocAnnotationInt && other.value == value;

  @override
  int get hashCode => Object.hash(DocAnnotationInt, value);

  @override
  String toString() => 'DocAnnotation.int($value)';
}

/// Boolean annotation (toggle metadata).
final class DocAnnotationBool extends DocAnnotation {
  const DocAnnotationBool(this.value);
  final bool value;

  @override
  bool operator ==(Object other) =>
      other is DocAnnotationBool && other.value == value;

  @override
  int get hashCode => Object.hash(DocAnnotationBool, value);

  @override
  String toString() => 'DocAnnotation.bool($value)';
}

/// Null / absent annotation (used as a deliberate placeholder).
final class DocAnnotationNull extends DocAnnotation {
  const DocAnnotationNull();

  @override
  bool operator ==(Object other) => other is DocAnnotationNull;

  @override
  int get hashCode => runtimeType.hashCode;

  @override
  String toString() => 'DocAnnotation.null()';
}

// ---------------------------------------------------------------------------
// Doc
// ---------------------------------------------------------------------------

/// Line-break semantics — see [line] / [softline] / [hardline].
enum LineMode {
  /// Empty when flat, newline when broken.
  soft,

  /// Single space when flat, newline when broken.
  normal,

  /// Always a newline (forces the enclosing group to break).
  hard,
}

/// A backend-neutral pretty-printing document.
///
/// The crate shares subtrees via `Arc`; Dart shares by reference —
/// docs are immutable by convention (never mutate a [DocConcat.parts]
/// list after construction).
///
/// Like the crate's `#[non_exhaustive]` enum, no `==` is provided:
/// match on the variants instead.
sealed class Doc {
  const Doc();
}

/// The empty document — neutral element of [concat].
final class DocNil extends Doc {
  const DocNil();
}

/// Literal text. No newlines allowed inside (use [hardline]) —
/// enforced by the [text] builder, not the constructor (mirroring
/// the crate's public variant).
final class DocText extends Doc {
  const DocText(this.value);
  final String value;
}

/// Sequence of child docs, emitted in order.
final class DocConcat extends Doc {
  const DocConcat(this.parts);
  final List<Doc> parts;
}

/// Mark a subtree as a unit that should stay flat if it fits.
final class DocGroup extends Doc {
  const DocGroup(this.content);
  final Doc content;
}

/// Increase indentation by [levels] for broken lines inside [content].
final class DocIndent extends Doc {
  const DocIndent({required this.levels, required this.content});

  /// Indent levels added on top of the surrounding context.
  final int levels;

  /// Wrapped content.
  final Doc content;
}

/// A line break with mode-dependent flat / broken behaviour —
/// see [LineMode].
final class DocLine extends Doc {
  const DocLine(this.mode);
  final LineMode mode;
}

/// Emit [broken] in broken mode, otherwise [flat].
final class DocIfBreak extends Doc {
  const DocIfBreak({required this.broken, required this.flat});

  /// Doc emitted in broken mode.
  final Doc broken;

  /// Doc emitted in flat mode.
  final Doc flat;
}

/// Attach metadata to the spans emitted by [content].
final class DocAnnotate extends Doc {
  const DocAnnotate({required this.annotation, required this.content});

  /// Annotation pinned onto every emitted span inside.
  final DocAnnotation annotation;

  /// Wrapped content.
  final Doc content;
}

// ---------------------------------------------------------------------------
// Builders
// ---------------------------------------------------------------------------

/// Return the empty document. Useful as the neutral element of [concat].
Doc nil() => const DocNil();

/// Wrap literal text. Empty strings collapse to [nil] to keep doc
/// trees tidy.
///
/// Embedded `\n` characters are auto-split into a sequence of
/// [text] / [hardline] / [text] / … so spans always remain
/// single-line. `\r` / `\r\n` line endings are normalised to `\n`.
Doc text(String value) {
  if (value.isEmpty) {
    return const DocNil();
  }
  if (!value.contains('\n') && !value.contains('\r')) {
    return DocText(value);
  }
  // Normalise CRLF / CR to LF, then split. Any embedded line break
  // becomes a hardline; adjacent text fragments stay text. Dart's
  // split yields empty pieces for adjacent/trailing separators exactly
  // like Rust's, so the shape matches piece for piece.
  final normalised = value.replaceAll('\r\n', '\n').replaceAll('\r', '\n');
  final parts = <Doc>[];
  var first = true;
  for (final piece in normalised.split('\n')) {
    if (!first) {
      parts.add(hardline());
    }
    first = false;
    if (piece.isNotEmpty) {
      parts.add(DocText(piece));
    }
  }
  return concat(parts);
}

/// Concatenate docs in order.
///
/// Flattens nested concats one level and drops [DocNil] children so
/// printers can compose without producing deeply-nested noise. A
/// single surviving child unwraps; empty input yields [nil].
Doc concat(Iterable<Doc> parts) {
  final flat = <Doc>[];
  for (final part in parts) {
    switch (part) {
      case DocNil():
        break;
      case DocConcat(:final parts):
        for (final nested in parts) {
          if (nested is! DocNil) {
            flat.add(nested);
          }
        }
      default:
        flat.add(part);
    }
  }
  return switch (flat.length) {
    0 => const DocNil(),
    1 => flat[0],
    _ => DocConcat(flat),
  };
}

/// Join docs with a separator document. Returns [nil] for empty input.
Doc join(Doc separator, Iterable<Doc> parts) {
  final collected = parts.toList();
  if (collected.isEmpty) {
    return const DocNil();
  }
  final out = <Doc>[];
  for (var i = 0; i < collected.length; i++) {
    if (i > 0) {
      out.add(separator);
    }
    out.add(collected[i]);
  }
  return concat(out);
}

/// Mark a subtree as a unit that should stay flat if it fits.
Doc group(Doc content) => DocGroup(content);

/// Increase indentation by [levels] for broken lines inside
/// [content]. Pass `0` to be a no-op.
///
/// Throws a [RangeError] for negative [levels]: the crate's `usize`
/// cannot express them.
Doc indent(Doc content, int levels) {
  if (levels < 0) {
    throw RangeError('indent requires levels >= 0');
  }
  if (levels == 0) {
    return content;
  }
  return DocIndent(levels: levels, content: content);
}

/// Emit a single space when flat, a newline + indentation when broken.
Doc line() => const DocLine(LineMode.normal);

/// Emit nothing when flat, a newline + indentation when broken.
Doc softline() => const DocLine(LineMode.soft);

/// Always emit a newline + indentation, forcing the enclosing group
/// into broken mode.
Doc hardline() => const DocLine(LineMode.hard);

/// Emit [broken] in broken mode and [flat] in flat mode.
///
/// The two-arg form covers most uses; pass [nil] for [flat] when you
/// want "this only when broken."
Doc ifBreak(Doc broken, Doc flat) => DocIfBreak(broken: broken, flat: flat);

/// Attach [annotation] to every span emitted inside [content].
/// Layout decisions are not affected — annotations are pure metadata.
Doc annotate(DocAnnotation annotation, Doc content) =>
    DocAnnotate(annotation: annotation, content: content);

// ---------------------------------------------------------------------------
// Layout types
// ---------------------------------------------------------------------------

/// One realised span of text on a [DocLayoutLine], annotated with the
/// metadata active at emission time.
final class DocLayoutSpan {
  const DocLayoutSpan({
    required this.column,
    required this.text,
    required this.annotations,
  });

  /// 0-based monospace-cell column where the span starts.
  final int column;

  /// The text content (no newlines).
  final String text;

  /// Annotations from every enclosing [annotate], outer-first.
  final List<DocAnnotation> annotations;

  @override
  bool operator ==(Object other) =>
      other is DocLayoutSpan &&
      other.column == column &&
      other.text == text &&
      _annotationsEqual(other.annotations, annotations);

  @override
  int get hashCode => Object.hash(column, text, Object.hashAll(annotations));

  @override
  String toString() =>
      'DocLayoutSpan(column: $column, text: $text, annotations: $annotations)';
}

/// One realised line in the layout tree.
final class DocLayoutLine {
  const DocLayoutLine({
    required this.row,
    required this.indentColumns,
    required this.width,
    required this.spans,
  });

  /// 0-based row index.
  final int row;

  /// Indent in monospace cell columns. All spans on this line start
  /// at or after [indentColumns].
  final int indentColumns;

  /// Total width of the line in cell columns (last span's right edge).
  final int width;

  /// Spans in left-to-right order. Empty for blank lines.
  final List<DocLayoutSpan> spans;

  @override
  bool operator ==(Object other) =>
      other is DocLayoutLine &&
      other.row == row &&
      other.indentColumns == indentColumns &&
      other.width == width &&
      _spansEqual(other.spans, spans);

  @override
  int get hashCode =>
      Object.hash(row, indentColumns, width, Object.hashAll(spans));

  @override
  String toString() =>
      'DocLayoutLine(row: $row, indentColumns: $indentColumns, width: $width, spans: $spans)';
}

/// The backend-neutral result of realising a [Doc].
final class DocLayoutTree {
  const DocLayoutTree({
    required this.printWidth,
    required this.indentWidth,
    required this.lineHeight,
    required this.width,
    required this.height,
    required this.lines,
  });

  /// Width budget that was used.
  final int printWidth;

  /// Indent step (columns per indent level).
  final int indentWidth;

  /// Line height (rows per logical line).
  final int lineHeight;

  /// Maximum column reached across all lines.
  final int width;

  /// `lines.length * lineHeight`.
  final int height;

  /// Lines in order.
  final List<DocLayoutLine> lines;

  @override
  bool operator ==(Object other) =>
      other is DocLayoutTree &&
      other.printWidth == printWidth &&
      other.indentWidth == indentWidth &&
      other.lineHeight == lineHeight &&
      other.width == width &&
      other.height == height &&
      _linesEqual(other.lines, lines);

  @override
  int get hashCode => Object.hash(
    printWidth,
    indentWidth,
    lineHeight,
    width,
    height,
    Object.hashAll(lines),
  );

  @override
  String toString() =>
      'DocLayoutTree(printWidth: $printWidth, width: $width, height: $height, lines: $lines)';
}

/// Configuration for the realisation pass — see [layoutDoc].
final class LayoutOptions {
  const LayoutOptions({
    required this.printWidth,
    this.indentWidth = defaultIndentWidth,
    this.lineHeight = defaultLineHeight,
  });

  /// Width budget; groups try to fit within this column count.
  /// Must be `> 0`.
  final int printWidth;

  /// Columns per indent level. Defaults to [defaultIndentWidth].
  final int indentWidth;

  /// Rows per logical line. Defaults to [defaultLineHeight].
  final int lineHeight;

  /// Default options: 80-column budget with default indent/height.
  static const LayoutOptions defaultOptions = LayoutOptions(printWidth: 80);

  @override
  bool operator ==(Object other) =>
      other is LayoutOptions &&
      other.printWidth == printWidth &&
      other.indentWidth == indentWidth &&
      other.lineHeight == lineHeight;

  @override
  int get hashCode => Object.hash(printWidth, indentWidth, lineHeight);

  @override
  String toString() =>
      'LayoutOptions(printWidth: $printWidth, indentWidth: $indentWidth, lineHeight: $lineHeight)';
}

bool _annotationsEqual(List<DocAnnotation> a, List<DocAnnotation> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _spansEqual(List<DocLayoutSpan> a, List<DocLayoutSpan> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _linesEqual(List<DocLayoutLine> a, List<DocLayoutLine> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

// ---------------------------------------------------------------------------
// Realisation interpreter
// ---------------------------------------------------------------------------

enum _Mode { flat, break_ }

class _Command {
  _Command({
    required this.indentLevels,
    required this.mode,
    required this.annotations,
    required this.doc,
  });

  final int indentLevels;
  final _Mode mode;
  final List<DocAnnotation> annotations;
  final Doc doc;
}

class _MutableLine {
  _MutableLine({required this.row, required this.indentColumns});

  final int row;
  final int indentColumns;
  final List<_SpanBuf> spans = [];
}

/// Mutable span buffer: text accumulates in a [StringBuffer]
/// (amortized O(1) append) with incrementally tracked scalar width,
/// mirroring the crate's in-place `push_str`. Materialized once at
/// `run()` end, so the emitted tree is byte-identical to rebuilding
/// the span string on every push (which would be quadratic).
class _SpanBuf {
  _SpanBuf({required this.column, required this.annotations});

  final int column;
  final List<DocAnnotation> annotations;
  final StringBuffer text = StringBuffer();
  int width = 0;
}

/// Realise a [Doc] into a [DocLayoutTree].
///
/// Throws a [RangeError] if `options.printWidth == 0` (the crate
/// panics; both are untyped failures). Negative `indentWidth` /
/// `lineHeight`, and negative levels on a raw [DocIndent], also
/// throw — the crate's `usize` cannot express them
/// (representability-first). All other inputs are accepted; a
/// sufficiently-narrow width may produce a tree where individual
/// lines exceed `printWidth` (atoms that don't fit can't be broken —
/// by design, no layout is "wrong," just over-budget).
///
/// Resource note for embedders: this mirrors the crate's algorithm
/// exactly, including its costs — group fitting rescans flat
/// content, so adversarial group counts cost quadratic time, and
/// huge-but-valid widths allocate accordingly. Cap untrusted input
/// size before calling.
DocLayoutTree layoutDoc(Doc doc, LayoutOptions options) {
  if (options.printWidth <= 0) {
    throw RangeError('layoutDoc requires printWidth > 0');
  }
  if (options.indentWidth < 0) {
    throw RangeError('layoutDoc requires indentWidth >= 0');
  }
  if (options.lineHeight < 0) {
    throw RangeError('layoutDoc requires lineHeight >= 0');
  }
  return _Realiser(options).run(doc);
}

class _Realiser {
  _Realiser(this.options);

  final LayoutOptions options;
  final List<_MutableLine> lines = [_MutableLine(row: 0, indentColumns: 0)];
  int current = 0;
  int column = 0;
  int maxColumn = 0;

  DocLayoutTree run(Doc doc) {
    final stack = <_Command>[
      _Command(indentLevels: 0, mode: _Mode.break_, annotations: [], doc: doc),
    ];
    while (stack.isNotEmpty) {
      final cmd = stack.removeLast();
      final node = cmd.doc;
      switch (node) {
        case DocNil():
          break;
        case DocText(:final value):
          _pushText(value, cmd.annotations);
        case DocConcat(:final parts):
          _pushDocs(stack, cmd, parts);
        case DocGroup(:final content):
          final remaining = options.printWidth - column;
          final pickFlat =
              cmd.mode == _Mode.flat ||
              _fits(
                remaining < 0 ? 0 : remaining,
                stack,
                _Command(
                  indentLevels: cmd.indentLevels,
                  mode: _Mode.flat,
                  annotations: List.of(cmd.annotations),
                  doc: content,
                ),
              );
          stack.add(
            _Command(
              indentLevels: cmd.indentLevels,
              mode: pickFlat ? _Mode.flat : _Mode.break_,
              annotations: List.of(cmd.annotations),
              doc: content,
            ),
          );
        case DocIndent(:final levels, :final content):
          // The crate's `usize` levels cannot be negative; Dart's
          // `int` can (raw constructor), which would drive column
          // math negative and the render gap-fill unbounded — fail
          // loud (representability-first). Huge-but-valid sizes cost
          // what the mirrored algorithm costs (see [layoutDoc]).
          if (levels < 0) {
            throw RangeError('layoutDoc requires indent levels >= 0');
          }
          stack.add(
            _Command(
              indentLevels: cmd.indentLevels + levels,
              mode: cmd.mode,
              annotations: List.of(cmd.annotations),
              doc: content,
            ),
          );
        case DocLine(:final mode):
          switch ((mode, cmd.mode)) {
            case (LineMode.hard, _):
              _pushLineBreak(cmd.indentLevels);
            case (LineMode.normal, _Mode.flat):
              _pushText(' ', cmd.annotations);
            case (LineMode.soft, _Mode.flat):
              // emit nothing
              break;
            case (LineMode.normal || LineMode.soft, _Mode.break_):
              _pushLineBreak(cmd.indentLevels);
          }
        case DocIfBreak(:final broken, :final flat):
          stack.add(
            _Command(
              indentLevels: cmd.indentLevels,
              mode: cmd.mode,
              annotations: List.of(cmd.annotations),
              doc: cmd.mode == _Mode.flat ? flat : broken,
            ),
          );
        case DocAnnotate(:final annotation, :final content):
          stack.add(
            _Command(
              indentLevels: cmd.indentLevels,
              mode: cmd.mode,
              annotations: [...cmd.annotations, annotation],
              doc: content,
            ),
          );
      }
    }

    final linesOut = <DocLayoutLine>[];
    for (final l in lines) {
      final spansOut = <DocLayoutSpan>[];
      for (final s in l.spans) {
        spansOut.add(
          DocLayoutSpan(
            column: s.column,
            text: s.text.toString(),
            annotations: s.annotations,
          ),
        );
      }
      final width = l.spans.isNotEmpty
          ? l.spans.last.column + l.spans.last.width
          : l.indentColumns;
      linesOut.add(
        DocLayoutLine(
          row: l.row,
          indentColumns: l.indentColumns,
          width: width,
          spans: spansOut,
        ),
      );
    }
    return DocLayoutTree(
      printWidth: options.printWidth,
      indentWidth: options.indentWidth,
      lineHeight: options.lineHeight,
      width: maxColumn,
      height: linesOut.length * options.lineHeight,
      lines: linesOut,
    );
  }

  void _pushText(String value, List<DocAnnotation> annotations) {
    if (value.isEmpty) {
      return;
    }
    final line = lines[current];
    // Width is computed once per push (O(value)) and tracked
    // incrementally on the span; never re-scanned, so coalescing N
    // pushes costs O(total text), not O(N^2).
    final w = _visibleWidth(value);
    if (line.spans.isNotEmpty) {
      final last = line.spans.last;
      if (_annotationsEqual(last.annotations, annotations) &&
          last.column + last.width == column) {
        last.text.write(value);
        last.width += w;
        column += w;
        if (column > maxColumn) {
          maxColumn = column;
        }
        return;
      }
    }
    final buf = _SpanBuf(column: column, annotations: List.of(annotations));
    buf.text.write(value);
    buf.width = w;
    line.spans.add(buf);
    column += w;
    if (column > maxColumn) {
      maxColumn = column;
    }
  }

  void _pushLineBreak(int indentLevels) {
    final indentColumns = indentLevels * options.indentWidth;
    final newRow = lines.length;
    lines.add(_MutableLine(row: newRow, indentColumns: indentColumns));
    current = newRow;
    column = indentColumns;
    if (column > maxColumn) {
      maxColumn = column;
    }
  }

  void _pushDocs(List<_Command> stack, _Command base, List<Doc> docs) {
    for (var i = docs.length - 1; i >= 0; i--) {
      stack.add(
        _Command(
          indentLevels: base.indentLevels,
          mode: base.mode,
          annotations: List.of(base.annotations),
          doc: docs[i],
        ),
      );
    }
  }
}

/// Look ahead to see whether the pending document stack can stay on
/// the current line if we continue in flat mode.
///
/// The parent [stack] is read, never structurally modified — only the
/// small local [pending] list grows — keeping look-ahead at `O(work
/// done)` per call rather than `O(stack depth)`.
bool _fits(int remaining, List<_Command> stack, _Command next) {
  var budget = remaining;
  final pending = <_Command>[next];
  var stackIdx = stack.length;

  while (budget >= 0) {
    final _Command cmd;
    if (pending.isNotEmpty) {
      cmd = pending.removeLast();
    } else {
      // No more local descent — walk one step backwards through the
      // parent stack instead of cloning it.
      if (stackIdx == 0) {
        return true;
      }
      stackIdx -= 1;
      final borrowed = stack[stackIdx];
      cmd = _Command(
        indentLevels: borrowed.indentLevels,
        mode: borrowed.mode,
        annotations: List.of(borrowed.annotations),
        doc: borrowed.doc,
      );
    }

    final node = cmd.doc;
    switch (node) {
      case DocNil():
        break;
      case DocText(:final value):
        budget -= _visibleWidth(value);
      case DocConcat(:final parts):
        for (var i = parts.length - 1; i >= 0; i--) {
          pending.add(
            _Command(
              indentLevels: cmd.indentLevels,
              mode: cmd.mode,
              annotations: List.of(cmd.annotations),
              doc: parts[i],
            ),
          );
        }
      case DocGroup(:final content):
        pending.add(
          _Command(
            indentLevels: cmd.indentLevels,
            mode: _Mode.flat,
            annotations: List.of(cmd.annotations),
            doc: content,
          ),
        );
      case DocIndent(:final levels, :final content):
        pending.add(
          _Command(
            indentLevels: cmd.indentLevels + levels,
            mode: cmd.mode,
            annotations: List.of(cmd.annotations),
            doc: content,
          ),
        );
      case DocLine(:final mode):
        switch ((mode, cmd.mode)) {
          case (LineMode.hard, _):
            return false;
          case (LineMode.normal, _Mode.flat):
            budget -= 1;
          case (LineMode.soft, _Mode.flat):
            break;
          case (_, _Mode.break_):
            return true;
        }
      case DocIfBreak(:final broken, :final flat):
        pending.add(
          _Command(
            indentLevels: cmd.indentLevels,
            mode: cmd.mode,
            annotations: List.of(cmd.annotations),
            doc: cmd.mode == _Mode.flat ? flat : broken,
          ),
        );
      case DocAnnotate(:final content):
        pending.add(
          _Command(
            indentLevels: cmd.indentLevels,
            mode: cmd.mode,
            annotations: List.of(cmd.annotations),
            doc: content,
          ),
        );
    }
  }
  return false;
}

/// Monospace-cell width: Unicode scalar count, matching the crate's
/// `chars().count()`. Dart's [String.length] would count UTF-16 code
/// units instead — wrong for astral text.
int _visibleWidth(String s) => s.runes.length;

// ---------------------------------------------------------------------------
// Render helpers
// ---------------------------------------------------------------------------

/// Flatten a [DocLayoutTree] into a plain text dump — useful for
/// formatters that just want a `String`. Each line is
/// `<indent spaces><spans concatenated>`; lines are joined by `\n`.
/// No trailing newline.
///
/// Throws a [RangeError] on negative `indentColumns` / `column`:
/// hand-built trees can carry them (Dart `int`), but the crate's
/// `usize` cannot, and the gap-fill below would scale with their
/// magnitude (representability-first). Trees from [layoutDoc] are
/// provably non-negative.
String renderText(DocLayoutTree layout) {
  final out = StringBuffer();
  for (var i = 0; i < layout.lines.length; i++) {
    if (i > 0) {
      out.write('\n');
    }
    final line = layout.lines[i];
    if (line.indentColumns < 0) {
      throw RangeError('renderText requires indentColumns >= 0');
    }
    for (var s = 0; s < line.indentColumns; s++) {
      out.write(' ');
    }
    var col = line.indentColumns;
    for (final span in line.spans) {
      if (span.column < 0) {
        throw RangeError('renderText requires span column >= 0');
      }
      while (col < span.column) {
        out.write(' ');
        col += 1;
      }
      out.write(span.text);
      col += _visibleWidth(span.text);
    }
  }
  return out.toString();
}
