/// VGA text-mode framebuffer simulation.
///
/// The Dart lane of the Rust `display` crate: an 80x25 (or
/// custom-size) wall of character cells over caller-provided
/// memory, with cursor handling, scrolling, and snapshots.
///
/// The [DisplayDriver] mutates the caller's [DisplayDriver.memory]
/// list in place, mirroring the source's `&mut [u8]` borrow.
/// Bytes the source types as `u8` (characters, attributes) are
/// [int]s here; values outside 0–255 throw [RangeError] before
/// any domain check runs (fail-loud representability policy).
/// Negative row/column arguments behave as out-of-bounds (the
/// domain default), matching the source's bounds checks;
/// [DisplayDriver.setCursor] clamps into range per its docs.
import 'dart:convert';

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Each cell is 2 bytes: byte 0 = character, byte 1 = attribute.
const int bytesPerCell = 2;

/// Standard VGA text mode width.
const int defaultColumns = 80;

/// Standard VGA text mode height.
const int defaultRows = 25;

/// Memory-mapped base address (avoids program memory; real VGA
/// hardware lives at 0xB8000).
const int defaultFramebufferBase = 0xFFFB0000;

/// Light gray on black (0x07). The classic terminal appearance.
const int defaultAttribute = _defaultAttributeValue;

// Private alias: the [DisplayConfig.defaultAttribute] field
// shadows the same-named constant in initializer scope.
const int _defaultAttributeValue = 0x07;

/// VGA palette: black.
const int colorBlack = 0;

/// VGA palette: blue.
const int colorBlue = 1;

/// VGA palette: green.
const int colorGreen = 2;

/// VGA palette: cyan.
const int colorCyan = 3;

/// VGA palette: red.
const int colorRed = 4;

/// VGA palette: magenta.
const int colorMagenta = 5;

/// VGA palette: brown.
const int colorBrown = 6;

/// VGA palette: light gray.
const int colorLightGray = 7;

/// VGA palette: dark gray.
const int colorDarkGray = 8;

/// VGA palette: light blue.
const int colorLightBlue = 9;

/// VGA palette: light green.
const int colorLightGreen = 10;

/// VGA palette: light cyan.
const int colorLightCyan = 11;

/// VGA palette: light red.
const int colorLightRed = 12;

/// VGA palette: light magenta.
const int colorLightMagenta = 13;

/// VGA palette: yellow.
const int colorYellow = 14;

/// VGA palette: white.
const int colorWhite = 15;

/// Combine foreground and background colors into an attribute
/// byte: foreground in the low 4 bits, background in bits 4–6
/// (masked to 3 bits, mirroring the source).
int makeAttribute(int fg, int bg) {
  _checkU8(fg, 'fg');
  _checkU8(bg, 'bg');
  return ((bg & 0x07) << 4) | (fg & 0x0F);
}

void _checkU8(int v, String field) {
  if (v < 0 || v > 255) {
    throw RangeError('$field $v outside the u8 range');
  }
}

void _checkBytes(List<int> bytes) {
  for (final b in bytes) {
    if (b < 0 || b > 255) {
      throw RangeError('byte $b outside the u8 range');
    }
  }
}

/// `v - 1`, throwing where the source's `usize` subtraction
/// underflows (a zero dimension). Message mirrors the Rust panic.
int _sub1(int v) {
  if (v == 0) {
    throw StateError('attempt to subtract with overflow');
  }
  return v - 1;
}

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

/// A single character position in the framebuffer.
final class Cell {
  const Cell({required this.character, required this.attribute});

  /// Character byte (0–255).
  final int character;

  /// Color attribute byte.
  final int attribute;

  @override
  bool operator ==(Object other) =>
      other is Cell &&
      other.character == character &&
      other.attribute == attribute;

  @override
  int get hashCode => Object.hash(character, attribute);

  @override
  String toString() => 'Cell($character, 0x${attribute.toRadixString(16)})';
}

/// The row and column of the cursor.
final class CursorPosition {
  const CursorPosition({required this.row, required this.col});

  final int row;
  final int col;

  @override
  bool operator ==(Object other) =>
      other is CursorPosition && other.row == row && other.col == col;

  @override
  int get hashCode => Object.hash(row, col);

  @override
  String toString() => 'CursorPosition($row, $col)';
}

/// Display dimensions and memory mapping. The default values
/// mirror the source's `Default` impl.
final class DisplayConfig {
  const DisplayConfig(
      {this.columns = defaultColumns,
      this.rows = defaultRows,
      this.framebufferBase = defaultFramebufferBase,
      this.defaultAttribute = _defaultAttributeValue});

  /// Compact 40x10 config for testing.
  factory DisplayConfig.compact() => const DisplayConfig(
      columns: 40,
      rows: 10,
      framebufferBase: defaultFramebufferBase,
      defaultAttribute: _defaultAttributeValue);

  /// Column count (`usize`; negative values throw [RangeError]).
  final int columns;

  /// Row count (`usize`; negative values throw [RangeError]).
  final int rows;

  /// Memory-mapped base address (`u32`).
  final int framebufferBase;

  /// Attribute for freshly written cells.
  final int defaultAttribute;

  @override
  bool operator ==(Object other) =>
      other is DisplayConfig &&
      other.columns == columns &&
      other.rows == rows &&
      other.framebufferBase == framebufferBase &&
      other.defaultAttribute == defaultAttribute;

  @override
  int get hashCode =>
      Object.hash(columns, rows, framebufferBase, defaultAttribute);

  @override
  String toString() => 'DisplayConfig(${columns}x$rows)';
}

// ---------------------------------------------------------------------------
// DisplayDriver
// ---------------------------------------------------------------------------

/// Manages the framebuffer and cursor state: the software layer
/// between the kernel and raw framebuffer memory.
///
/// All fields are public and mutable, mirroring the source.
/// [memory] is the caller's list, written through in place
/// (mirroring the `&mut [u8]` borrow): it must hold at least
/// `columns * rows * 2` bytes. A short list behaves exactly like
/// the source's short slice — the bounded writes cope, while the
/// direct-index reads throw [RangeError] where the source
/// panics.
final class DisplayDriver {
  /// Create a driver backed by [memory], clearing the screen.
  DisplayDriver(this.config, this.memory)
      : cursor = const CursorPosition(row: 0, col: 0) {
    _checkConfig(config);
    _checkBytes(memory);
    clear();
  }

  /// Wrap an existing framebuffer without clearing it,
  /// preserving whatever content is already there.
  DisplayDriver.wrap(this.config, this.memory)
      : cursor = const CursorPosition(row: 0, col: 0) {
    _checkConfig(config);
    _checkBytes(memory);
  }

  final DisplayConfig config;
  final List<int> memory;
  CursorPosition cursor;

  static void _checkConfig(DisplayConfig config) {
    if (config.columns < 0 || config.rows < 0) {
      throw RangeError(
          'dimensions ${config.columns}x${config.rows} outside the usize range');
    }
    if (config.framebufferBase < 0 || config.framebufferBase > 0xFFFFFFFF) {
      throw RangeError(
          'framebufferBase ${config.framebufferBase} outside the u32 range');
    }
    _checkU8(config.defaultAttribute, 'defaultAttribute');
  }

  /// Write a single byte at the cursor using the default
  /// attribute, then advance. Handles `\n` (next row),
  /// `\r` (column 0), `\t` (next multiple of 8, wrapping),
  /// and backspace (left one, no erase).
  void putChar(int ch) {
    _checkU8(ch, 'ch');
    if (ch == 0x0A) {
      cursor = CursorPosition(row: cursor.row + 1, col: 0);
    } else if (ch == 0x0D) {
      cursor = CursorPosition(row: cursor.row, col: 0);
    } else if (ch == 0x09) {
      var col = (cursor.col ~/ 8 + 1) * 8;
      var row = cursor.row;
      if (col >= config.columns) {
        col = 0;
        row += 1;
      }
      cursor = CursorPosition(row: row, col: col);
    } else if (ch == 0x08) {
      if (cursor.col > 0) {
        cursor = CursorPosition(row: cursor.row, col: cursor.col - 1);
      }
    } else {
      final offset = (cursor.row * config.columns + cursor.col) * bytesPerCell;
      if (offset + 1 < memory.length) {
        memory[offset] = ch;
        memory[offset + 1] = config.defaultAttribute;
      }
      var col = cursor.col + 1;
      var row = cursor.row;
      if (col >= config.columns) {
        col = 0;
        row += 1;
      }
      cursor = CursorPosition(row: row, col: col);
    }
    if (cursor.row >= config.rows) {
      scroll();
    }
  }

  /// Write a byte with an explicit attribute at ([row], [col]).
  /// Moves neither the cursor nor special characters; out of
  /// bounds (including negative) is a silent no-op.
  void putCharAt(int row, int col, int ch, int attr) {
    _checkU8(ch, 'ch');
    _checkU8(attr, 'attr');
    if (row < 0 || col < 0 || row >= config.rows || col >= config.columns) {
      return;
    }
    final offset = (row * config.columns + col) * bytesPerCell;
    memory[offset] = ch;
    memory[offset + 1] = attr;
  }

  /// Write a string one UTF-8 byte at a time.
  void puts(String s) {
    for (final byte in utf8.encode(s)) {
      putChar(byte);
    }
  }

  /// Fill every cell with space + default attribute and reset
  /// the cursor to (0, 0). Bounded by the memory length, like
  /// the source.
  void clear() {
    final totalBytes = config.columns * config.rows * bytesPerCell;
    var i = 0;
    while (i < totalBytes && i + 1 < memory.length) {
      memory[i] = 0x20;
      memory[i + 1] = config.defaultAttribute;
      i += bytesPerCell;
    }
    cursor = const CursorPosition(row: 0, col: 0);
  }

  /// Shift all rows up one line, clear the last row, and move
  /// the cursor to (last row, 0).
  void scroll() {
    final bytesPerRow = config.columns * bytesPerCell;
    final totalBytes = config.rows * bytesPerRow;
    if (totalBytes < bytesPerRow) {
      // Zero rows: the source underflows `total_bytes -
      // bytes_per_row` here.
      throw StateError('attempt to subtract with overflow');
    }
    for (var i = 0; i < totalBytes - bytesPerRow; i++) {
      memory[i] = memory[i + bytesPerRow];
    }
    final lastRowStart = _sub1(config.rows) * bytesPerRow;
    var i = lastRowStart;
    while (i < totalBytes) {
      memory[i] = 0x20;
      memory[i + 1] = config.defaultAttribute;
      i += bytesPerCell;
    }
    cursor = CursorPosition(row: _sub1(config.rows), col: 0);
  }

  /// Move the cursor, clamped into bounds (negatives clamp to 0,
  /// extending the documented clamping to values the source's
  /// `usize` cannot express).
  void setCursor(int row, int col) {
    final maxRow = _sub1(config.rows);
    final maxCol = _sub1(config.columns);
    int clamp(int v, int max) => v < 0 ? 0 : (v > max ? max : v);
    cursor = CursorPosition(row: clamp(row, maxRow), col: clamp(col, maxCol));
  }

  /// The current cursor position.
  CursorPosition getCursor() => cursor;

  /// The cell at ([row], [col]), or space + default attribute
  /// when out of bounds (including negative).
  Cell getCell(int row, int col) {
    if (row < 0 || col < 0 || row >= config.rows || col >= config.columns) {
      return Cell(character: 0x20, attribute: config.defaultAttribute);
    }
    final offset = (row * config.columns + col) * bytesPerCell;
    return Cell(character: memory[offset], attribute: memory[offset + 1]);
  }

  /// A read-friendly view of the current display state.
  DisplaySnapshot snapshot() {
    final lines = <String>[];
    for (var row = 0; row < config.rows; row++) {
      final chars = <int>[];
      for (var col = 0; col < config.columns; col++) {
        final offset = (row * config.columns + col) * bytesPerCell;
        chars.add(memory[offset]);
      }
      lines.add(_trimEnd(String.fromCharCodes(chars)));
    }
    return DisplaySnapshot(
        lines: lines,
        cursor: cursor,
        rows: config.rows,
        columns: config.columns);
  }
}

/// Rust `str::trim_end` over the byte range: strip trailing
/// ASCII whitespace plus NEL (0x85) and NBSP (0xA0) — exactly
/// `char::is_whitespace` for U+0000–U+00FF.
String _trimEnd(String line) {
  var end = line.length;
  while (end > 0) {
    final c = line.codeUnitAt(end - 1);
    if (c == 0x09 ||
        c == 0x0A ||
        c == 0x0B ||
        c == 0x0C ||
        c == 0x0D ||
        c == 0x20 ||
        c == 0x85 ||
        c == 0xA0) {
      end--;
    } else {
      break;
    }
  }
  return line.substring(0, end);
}

// ---------------------------------------------------------------------------
// DisplaySnapshot
// ---------------------------------------------------------------------------

/// A frozen view of the display's text content.
final class DisplaySnapshot {
  const DisplaySnapshot(
      {required this.lines,
      required this.cursor,
      required this.rows,
      required this.columns});

  /// Row texts, trailing spaces trimmed.
  final List<String> lines;

  /// Cursor position at snapshot time.
  final CursorPosition cursor;

  /// Number of rows.
  final int rows;

  /// Number of columns.
  final int columns;

  /// The full display as a multi-line string, each line padded
  /// to the full column width.
  String toStringPadded() =>
      lines.map((line) => line.padRight(columns)).join('\n');

  /// Whether [text] appears in any row.
  bool contains(String text) => lines.any((line) => line.contains(text));

  /// The trimmed text of [row], or "" when out of bounds
  /// (including negative).
  String lineAt(int row) => (row < 0 || row >= lines.length) ? '' : lines[row];

  @override
  bool operator ==(Object other) =>
      other is DisplaySnapshot &&
      _stringsEqual(other.lines, lines) &&
      other.cursor == cursor &&
      other.rows == rows &&
      other.columns == columns;

  @override
  int get hashCode => Object.hash(Object.hashAll(lines), cursor, rows, columns);

  @override
  String toString() => 'DisplaySnapshot(${lines.length} lines)';
}

bool _stringsEqual(List<String> a, List<String> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
