/// Reference mirrors and edge census for `coding_adventures_display`.
///
/// The `ref/` group transcribes all 55 Rust `#[test]`s one by
/// one (same fixtures, same vectors, same loops). The `edge/`
/// groups pin the RangeError boundaries, negative-index domain
/// behavior, zero-dimension failures, short-memory behavior,
/// the untested `wrap` constructor, unicode `puts`, snapshot
/// frozenness, and the value semantics of every type.
library;

import 'dart:io';

import 'package:coding_adventures_display/display.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

DisplayDriver newTestDriver() {
  final config = DisplayConfig.compact();
  return DisplayDriver(
      config, List.filled(config.columns * config.rows * bytesPerCell, 0));
}

DisplayDriver newStandardDriver() {
  const config = DisplayConfig();
  return DisplayDriver(
      config, List.filled(config.columns * config.rows * bytesPerCell, 0));
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/default-config', (_) {
      const config = DisplayConfig();
      expect(config.columns == 80).toBeTruthy();
      expect(config.rows == 25).toBeTruthy();
      expect(config.framebufferBase == 0xFFFB0000).toBeTruthy();
      expect(config.defaultAttribute == 0x07).toBeTruthy();
      return const Pass();
    })
    ..add('ref/make-attribute-white-on-blue', (_) {
      expect(makeAttribute(colorWhite, colorBlue) == 0x1F).toBeTruthy();
      return const Pass();
    })
    ..add('ref/make-attribute-default', (_) {
      expect(makeAttribute(colorLightGray, colorBlack) == 0x07).toBeTruthy();
      return const Pass();
    })
    ..add('ref/make-attribute-white-on-red', (_) {
      expect(makeAttribute(colorWhite, colorRed) == 0x4F).toBeTruthy();
      return const Pass();
    })
    ..add('ref/make-attribute-green-on-black', (_) {
      expect(makeAttribute(colorGreen, colorBlack) == 0x02).toBeTruthy();
      return const Pass();
    })
    ..add('ref/compact-config', (_) {
      final config = DisplayConfig.compact();
      expect(config.columns == 40).toBeTruthy();
      expect(config.rows == 10).toBeTruthy();
      return const Pass();
    })
    ..add('ref/clears-screen', (_) {
      final d = newTestDriver();
      for (var row = 0; row < d.config.rows; row++) {
        for (var col = 0; col < d.config.columns; col++) {
          final cell = d.getCell(row, col);
          expect(cell.character == 0x20).toBeTruthy();
          expect(cell.attribute == defaultAttribute).toBeTruthy();
        }
      }
      return const Pass();
    })
    ..add('ref/cursor-at-origin', (_) {
      final d = newTestDriver();
      final pos = d.getCursor();
      expect(pos.row == 0).toBeTruthy();
      expect(pos.col == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/put-char-basic', (_) {
      final d = newTestDriver();
      d.putChar(65);
      final cell = d.getCell(0, 0);
      expect(cell.character == 65).toBeTruthy();
      expect(cell.attribute == defaultAttribute).toBeTruthy();
      return const Pass();
    })
    ..add('ref/put-char-cursor-advance', (_) {
      final d = newTestDriver();
      d.putChar(65);
      final pos = d.getCursor();
      expect(pos.row == 0).toBeTruthy();
      expect(pos.col == 1).toBeTruthy();
      return const Pass();
    })
    ..add('ref/put-char-multiple', (_) {
      final d = newTestDriver();
      d.putChar(72);
      d.putChar(105);
      expect(d.getCell(0, 0).character == 72).toBeTruthy();
      expect(d.getCell(0, 1).character == 105).toBeTruthy();
      expect(d.getCursor().col == 2).toBeTruthy();
      return const Pass();
    })
    ..add('ref/put-char-newline', (_) {
      final d = newTestDriver();
      d.putChar(65);
      d.putChar(10);
      final pos = d.getCursor();
      expect(pos.row == 1).toBeTruthy();
      expect(pos.col == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/put-char-carriage-return', (_) {
      final d = newTestDriver();
      for (var i = 0; i < 5; i++) {
        d.putChar(120);
      }
      d.putChar(13);
      final pos = d.getCursor();
      expect(pos.row == 0).toBeTruthy();
      expect(pos.col == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/put-char-tab', (_) {
      final d = newTestDriver();
      d.putChar(9);
      expect(d.getCursor().col == 8).toBeTruthy();
      return const Pass();
    })
    ..add('ref/put-char-tab-from-col-1', (_) {
      final d = newTestDriver();
      d.putChar(120);
      d.putChar(9);
      expect(d.getCursor().col == 8).toBeTruthy();
      return const Pass();
    })
    ..add('ref/put-char-backspace', (_) {
      final d = newTestDriver();
      d.putChar(65);
      d.putChar(66);
      d.putChar(0x08);
      expect(d.getCursor().col == 1).toBeTruthy();
      return const Pass();
    })
    ..add('ref/put-char-backspace-at-col-zero', (_) {
      final d = newTestDriver();
      d.putChar(0x08);
      expect(d.getCursor().col == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/put-char-at-basic', (_) {
      final d = newTestDriver();
      d.putCharAt(5, 10, 88, 0x0F);
      final cell = d.getCell(5, 10);
      expect(cell.character == 88).toBeTruthy();
      expect(cell.attribute == 0x0F).toBeTruthy();
      return const Pass();
    })
    ..add('ref/put-char-at-does-not-move-cursor', (_) {
      final d = newTestDriver();
      d.setCursor(0, 0);
      d.putCharAt(5, 10, 88, 0x07);
      final pos = d.getCursor();
      expect(pos.row == 0).toBeTruthy();
      expect(pos.col == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/put-char-at-out-of-bounds', (_) {
      final d = newTestDriver();
      // Must not throw.
      d.putCharAt(30, 0, 88, 0x07);
      d.putCharAt(0, 100, 88, 0x07);
      return const Pass();
    })
    ..add('ref/puts-simple', (_) {
      final d = newTestDriver();
      d.puts('Hello');
      const want = [72, 101, 108, 108, 111];
      for (var i = 0; i < want.length; i++) {
        expect(d.getCell(0, i).character == want[i]).toBeTruthy();
      }
      expect(d.getCursor().col == 5).toBeTruthy();
      return const Pass();
    })
    ..add('ref/puts-with-newline', (_) {
      final d = newTestDriver();
      d.puts('Hi\nBye');
      final snap = d.snapshot();
      expect(snap.lines[0] == 'Hi').toBeTruthy();
      expect(snap.lines[1] == 'Bye').toBeTruthy();
      return const Pass();
    })
    ..add('ref/puts-empty', (_) {
      final d = newTestDriver();
      d.puts('');
      final pos = d.getCursor();
      expect(pos.row == 0).toBeTruthy();
      expect(pos.col == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/line-wrap-at-end-of-row', (_) {
      final d = newTestDriver();
      for (var i = 0; i < d.config.columns; i++) {
        d.putChar(65);
      }
      final pos = d.getCursor();
      expect(pos.row == 1).toBeTruthy();
      expect(pos.col == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/line-wrap-next-char', (_) {
      final d = newTestDriver();
      for (var i = 0; i < d.config.columns; i++) {
        d.putChar(65);
      }
      d.putChar(66);
      expect(d.getCell(1, 0).character == 66).toBeTruthy();
      return const Pass();
    })
    ..add('ref/multi-line-wrap', (_) {
      final d = newTestDriver();
      final total = d.config.columns * 2 + 1;
      for (var i = 0; i < total; i++) {
        d.putChar(120);
      }
      final pos = d.getCursor();
      expect(pos.row == 2).toBeTruthy();
      expect(pos.col == 1).toBeTruthy();
      return const Pass();
    })
    ..add('ref/scroll-trigger', (_) {
      final d = newTestDriver();
      for (var row = 0; row < d.config.rows; row++) {
        d.putCharAt(row, 0, 65 + row, defaultAttribute);
      }
      final row1Char = d.getCell(1, 0).character;
      d.setCursor(d.config.rows - 1, 0);
      d.putChar(10);
      expect(d.getCell(0, 0).character == row1Char).toBeTruthy();
      return const Pass();
    })
    ..add('ref/scroll-last-row-cleared', (_) {
      final d = newTestDriver();
      for (var row = 0; row < d.config.rows; row++) {
        for (var col = 0; col < d.config.columns; col++) {
          d.putCharAt(row, col, 88, defaultAttribute);
        }
      }
      d.setCursor(d.config.rows - 1, 0);
      d.putChar(10);
      for (var col = 0; col < d.config.columns; col++) {
        expect(d.getCell(d.config.rows - 1, col).character == 0x20)
            .toBeTruthy();
      }
      return const Pass();
    })
    ..add('ref/scroll-cursor-position', (_) {
      final d = newTestDriver();
      d.setCursor(d.config.rows - 1, 0);
      d.putChar(10);
      final pos = d.getCursor();
      expect(pos.row == d.config.rows - 1).toBeTruthy();
      expect(pos.col == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/multiple-scrolls', (_) {
      final d = newTestDriver();
      for (var i = 0; i < 30; i++) {
        d.puts('Line');
        d.putChar(10);
      }
      final snap = d.snapshot();
      expect(snap.contains('Line')).toBeTruthy();
      return const Pass();
    })
    ..add('ref/scroll-preserves-attributes', (_) {
      final d = newTestDriver();
      final customAttr = makeAttribute(colorWhite, colorBlue);
      d.putCharAt(1, 0, 90, customAttr);
      d.setCursor(d.config.rows - 1, 0);
      d.putChar(10);
      final cell = d.getCell(0, 0);
      expect(cell.character == 90).toBeTruthy();
      expect(cell.attribute == customAttr).toBeTruthy();
      return const Pass();
    })
    ..add('ref/clear-display', (_) {
      final d = newTestDriver();
      d.puts('Hello World');
      d.clear();
      for (var row = 0; row < d.config.rows; row++) {
        for (var col = 0; col < d.config.columns; col++) {
          final cell = d.getCell(row, col);
          expect(cell.character == 0x20).toBeTruthy();
          expect(cell.attribute == defaultAttribute).toBeTruthy();
        }
      }
      return const Pass();
    })
    ..add('ref/clear-resets-cursor', (_) {
      final d = newTestDriver();
      d.puts('Hello');
      d.clear();
      final pos = d.getCursor();
      expect(pos.row == 0).toBeTruthy();
      expect(pos.col == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/snapshot-basic', (_) {
      final d = newTestDriver();
      d.puts('Test');
      final snap = d.snapshot();
      expect(snap.lines[0] == 'Test').toBeTruthy();
      expect(snap.rows == d.config.rows).toBeTruthy();
      expect(snap.columns == d.config.columns).toBeTruthy();
      return const Pass();
    })
    ..add('ref/snapshot-trailing-trimmed', (_) {
      final d = newTestDriver();
      d.puts('Short');
      final snap = d.snapshot();
      expect(snap.lines[0] == 'Short').toBeTruthy();
      return const Pass();
    })
    ..add('ref/snapshot-empty-lines', (_) {
      final d = newTestDriver();
      final snap = d.snapshot();
      for (var i = 0; i < d.config.rows; i++) {
        expect(snap.lines[i] == '').toBeTruthy();
      }
      return const Pass();
    })
    ..add('ref/snapshot-contains-positive', (_) {
      final d = newTestDriver();
      d.puts('Hello World');
      expect(d.snapshot().contains('World')).toBeTruthy();
      return const Pass();
    })
    ..add('ref/snapshot-contains-negative', (_) {
      final d = newTestDriver();
      d.puts('Hello');
      expect(d.snapshot().contains('Goodbye')).toEqual(false);
      return const Pass();
    })
    ..add('ref/snapshot-contains-partial', (_) {
      final d = newTestDriver();
      d.puts('Testing');
      final snap = d.snapshot();
      expect(snap.contains('est')).toBeTruthy();
      expect(snap.contains('Testing123')).toEqual(false);
      return const Pass();
    })
    ..add('ref/snapshot-string-output', (_) {
      final d = newTestDriver();
      d.puts('AB');
      final padded = d.snapshot().toStringPadded();
      final firstLine = padded.split('\n')[0];
      expect(firstLine.length == d.config.columns).toBeTruthy();
      expect(firstLine.startsWith('AB')).toBeTruthy();
      return const Pass();
    })
    ..add('ref/snapshot-cursor', (_) {
      final d = newTestDriver();
      d.puts('Hi');
      final snap = d.snapshot();
      expect(snap.cursor.row == 0).toBeTruthy();
      expect(snap.cursor.col == 2).toBeTruthy();
      return const Pass();
    })
    ..add('ref/snapshot-line-at', (_) {
      final d = newTestDriver();
      d.puts('Row0\nRow1');
      final snap = d.snapshot();
      expect(snap.lineAt(0) == 'Row0').toBeTruthy();
      expect(snap.lineAt(1) == 'Row1').toBeTruthy();
      expect(snap.lineAt(99) == '').toBeTruthy();
      return const Pass();
    })
    ..add('ref/snapshot-rows-and-columns', (_) {
      final d = newTestDriver();
      final snap = d.snapshot();
      expect(snap.rows == 10).toBeTruthy();
      expect(snap.columns == 40).toBeTruthy();
      expect(snap.lines.length == 10).toBeTruthy();
      return const Pass();
    })
    ..add('ref/default-attribute', (_) {
      final d = newTestDriver();
      d.putChar(65);
      expect(d.getCell(0, 0).attribute == 0x07).toBeTruthy();
      return const Pass();
    })
    ..add('ref/custom-attribute', (_) {
      final d = newTestDriver();
      final attr = makeAttribute(colorYellow, colorBlue);
      d.putCharAt(0, 0, 65, attr);
      expect(d.getCell(0, 0).attribute == attr).toBeTruthy();
      return const Pass();
    })
    ..add('ref/set-cursor-clamps-large', (_) {
      final d = newTestDriver();
      d.setCursor(100, 100);
      final pos = d.getCursor();
      expect(pos.row == d.config.rows - 1).toBeTruthy();
      expect(pos.col == d.config.columns - 1).toBeTruthy();
      return const Pass();
    })
    ..add('ref/full-framebuffer', (_) {
      final d = newTestDriver();
      for (var row = 0; row < d.config.rows; row++) {
        for (var col = 0; col < d.config.columns; col++) {
          d.putCharAt(row, col, (row * d.config.columns + col) % 256, 0x07);
        }
      }
      expect(d.getCell(0, 0).character == 0).toBeTruthy();
      expect(d.getCell(0, 1).character == 1).toBeTruthy();
      expect(d.getCell(9, 39).character == (9 * d.config.columns + 39) % 256)
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/rapid-scrolling', (_) {
      final d = newTestDriver();
      for (var i = 0; i < d.config.rows * 5; i++) {
        d.putChar(10);
      }
      final pos = d.getCursor();
      expect(pos.row == d.config.rows - 1).toBeTruthy();
      expect(pos.col == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/null-character', (_) {
      final d = newTestDriver();
      d.putChar(0);
      expect(d.getCell(0, 0).character == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/all-ascii-values', (_) {
      for (var byte = 0; byte < 128; byte++) {
        final dd = newTestDriver();
        dd.putChar(byte);
      }
      return const Pass();
    })
    ..add('ref/get-cell-out-of-bounds', (_) {
      final d = newTestDriver();
      final cell = d.getCell(99, 99);
      expect(cell.character == 0x20).toBeTruthy();
      expect(cell.attribute == defaultAttribute).toBeTruthy();
      return const Pass();
    })
    ..add('ref/tab-wrap-to-next-row', (_) {
      final d = newTestDriver();
      d.setCursor(0, 38);
      d.putChar(9);
      final pos = d.getCursor();
      expect(pos.row == 1).toBeTruthy();
      expect(pos.col == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/standard-put-char', (_) {
      final d = newStandardDriver();
      d.putChar(65);
      expect(d.getCell(0, 0).character == 65).toBeTruthy();
      return const Pass();
    })
    ..add('ref/standard-line-wrap', (_) {
      final d = newStandardDriver();
      for (var i = 0; i < 80; i++) {
        d.putChar(66);
      }
      final pos = d.getCursor();
      expect(pos.row == 1).toBeTruthy();
      expect(pos.col == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/standard-scroll', (_) {
      final d = newStandardDriver();
      d.putCharAt(1, 0, 90, defaultAttribute);
      d.setCursor(24, 0);
      d.putChar(10);
      expect(d.getCell(0, 0).character == 90).toBeTruthy();
      return const Pass();
    })
    ..add('edge/range-errors', (_) {
      void expectRangeError(void Function() fn) {
        try {
          fn();
        } on RangeError {
          return;
        }
        throw StateError('expected RangeError, completed cleanly');
      }

      final d = newTestDriver();
      expectRangeError(() => d.putChar(-1));
      expectRangeError(() => d.putChar(256));
      expectRangeError(() => d.putCharAt(0, 0, -1, 0x07));
      expectRangeError(() => d.putCharAt(0, 0, 65, 256));
      expectRangeError(() => makeAttribute(-1, 0));
      expectRangeError(() => makeAttribute(0, 256));
      // Representability beats domain: bad byte + OOB cell
      // still raises RangeError (checked first).
      expectRangeError(() => d.putCharAt(99, 99, 300, 0x07));

      // Constructor input validation.
      final config = DisplayConfig.compact();
      expectRangeError(
          () => DisplayDriver(config, List.filled(800, 0)..[0] = -1));
      expectRangeError(
          () => DisplayDriver(config, List.filled(800, 0)..[0] = 256));
      expectRangeError(() =>
          DisplayDriver(const DisplayConfig(columns: -1), List.filled(800, 0)));
      expectRangeError(() =>
          DisplayDriver(const DisplayConfig(rows: -1), List.filled(800, 0)));
      expectRangeError(() => DisplayDriver(
          const DisplayConfig(framebufferBase: 0x100000000),
          List.filled(800, 0)));
      expectRangeError(() => DisplayDriver(
          const DisplayConfig(defaultAttribute: 256), List.filled(800, 0)));
      return const Pass();
    })
    ..add('edge/negative-indices', (_) {
      final d = newTestDriver();
      // Negative positions behave as out-of-bounds (domain
      // defaults), mirroring the source's bounds checks.
      final cell = d.getCell(-1, -2);
      expect(cell.character == 0x20).toBeTruthy();
      expect(cell.attribute == defaultAttribute).toBeTruthy();
      d.putCharAt(-1, 0, 88, 0x07); // Silent no-op, must not throw.
      d.putCharAt(0, -1, 88, 0x07);
      expect(d.snapshot().lineAt(-1) == '').toBeTruthy();
      // setCursor clamps negatives to 0 (documented extension).
      d.setCursor(-3, -5);
      expect(d.getCursor() == const CursorPosition(row: 0, col: 0))
          .toBeTruthy();
      return const Pass();
    })
    ..add('edge/zero-dims', (_) {
      void expectStateError(void Function() fn, String message) {
        try {
          fn();
        } on StateError catch (e) {
          expect(e.message == message).toBeTruthy();
          return;
        }
        throw StateError('expected StateError, completed cleanly');
      }

      // Zero rows: the source underflows `rows - 1` / the
      // scroll span (panics); mirrored as StateError.
      final norows = DisplayDriver(
          const DisplayConfig(columns: 40, rows: 0), List.filled(800, 0));
      expectStateError(
          () => norows.setCursor(0, 0), 'attempt to subtract with overflow');
      expectStateError(
          () => norows.scroll(), 'attempt to subtract with overflow');
      // Zero columns is degenerate but defined (no panic on
      // either side): the write lands at offset 0 and wraps.
      final nocols = DisplayDriver(
          const DisplayConfig(columns: 0, rows: 10), List.filled(800, 0));
      nocols.putChar(65);
      expect(nocols.getCursor() == const CursorPosition(row: 1, col: 0))
          .toBeTruthy();
      return const Pass();
    })
    ..add('edge/short-memory', (_) {
      final config = DisplayConfig.compact();
      // Bounded writes cope with short memory (source parity).
      final short = DisplayDriver(config, List.filled(100, 0xFF));
      short.putChar(65);
      expect(short.memory[0] == 65).toBeTruthy();
      short.clear();
      // Direct-index reads throw where the source panics
      // (RangeError vs panic — both untyped).
      final tiny = DisplayDriver(config, List.filled(10, 0));
      var threw = 0;
      try {
        tiny.putCharAt(5, 5, 65, 0x07);
      } on RangeError {
        threw++;
      }
      try {
        tiny.getCell(5, 5);
      } on RangeError {
        threw++;
      }
      try {
        tiny.snapshot();
      } on RangeError {
        threw++;
      }
      expect(threw == 3).toBeTruthy();
      return const Pass();
    })
    ..add('edge/wrap-preserves', (_) {
      // `wrap` has no Rust test; pin its contract directly.
      final config = DisplayConfig.compact();
      final memory =
          List.filled(config.columns * config.rows * bytesPerCell, 0);
      memory[0] = 90;
      memory[1] = 0x1F;
      final d = DisplayDriver.wrap(config, memory);
      final cell = d.getCell(0, 0);
      expect(cell.character == 90).toBeTruthy();
      expect(cell.attribute == 0x1F).toBeTruthy();
      expect(d.getCursor() == const CursorPosition(row: 0, col: 0))
          .toBeTruthy();
      // Wrap shares the caller's list (mirrors the borrow).
      d.putChar(65);
      expect(memory[0] == 65).toBeTruthy();
      return const Pass();
    })
    ..add('edge/puts-unicode', (_) {
      // puts() writes raw UTF-8 bytes (multi-byte chars span
      // cells), exactly like the source's `.bytes()`.
      final d = newTestDriver();
      d.puts('héllo→');
      // h=68, é=C3 A9, llo, →=E2 86 92: 9 bytes, 9 cells.
      const want = [0x68, 0xC3, 0xA9, 0x6C, 0x6C, 0x6F, 0xE2, 0x86, 0x92];
      for (var i = 0; i < want.length; i++) {
        expect(d.getCell(0, i).character == want[i]).toBeTruthy();
      }
      expect(d.getCursor().col == 9).toBeTruthy();
      return const Pass();
    })
    ..add('edge/snapshot-frozen', (_) {
      final d = newTestDriver();
      d.puts('Hi');
      final snap = d.snapshot();
      d.puts('!!!');
      d.setCursor(5, 5);
      expect(snap.lines[0] == 'Hi').toBeTruthy();
      expect(snap.cursor == const CursorPosition(row: 0, col: 2)).toBeTruthy();
      // Mutating the snapshot's list cannot reach the driver.
      snap.lines[0] = 'MUT';
      expect(d.snapshot().lines[0] == 'Hi!!!').toBeTruthy();
      return const Pass();
    })
    ..add('edge/value-semantics', (_) {
      void check<T>(T a, T b, T c) {
        expect(a == b).toBeTruthy();
        expect(a.hashCode == b.hashCode).toBeTruthy();
        expect(a == c).toEqual(false);
        expect(a == Object()).toEqual(false);
        expect(a.toString().isNotEmpty).toBeTruthy();
      }

      expect(bytesPerCell == 2).toBeTruthy();
      expect(defaultColumns == 80).toBeTruthy();
      expect(defaultRows == 25).toBeTruthy();
      expect(defaultFramebufferBase == 0xFFFB0000).toBeTruthy();
      expect(defaultAttribute == 0x07).toBeTruthy();
      const palette = [
        colorBlack,
        colorBlue,
        colorGreen,
        colorCyan,
        colorRed,
        colorMagenta,
        colorBrown,
        colorLightGray,
        colorDarkGray,
        colorLightBlue,
        colorLightGreen,
        colorLightCyan,
        colorLightRed,
        colorLightMagenta,
        colorYellow,
        colorWhite,
      ];
      for (var i = 0; i < 16; i++) {
        expect(palette[i] == i).toBeTruthy();
      }

      // Attribute masking: bg keeps 3 bits, fg keeps 4.
      expect(makeAttribute(0xFF, 0xFF) == 0x7F).toBeTruthy();
      expect(makeAttribute(0, 0) == 0).toBeTruthy();

      check(
          const Cell(character: 65, attribute: 7),
          const Cell(character: 65, attribute: 7),
          const Cell(character: 66, attribute: 7));
      check(
          const CursorPosition(row: 1, col: 2),
          const CursorPosition(row: 1, col: 2),
          const CursorPosition(row: 1, col: 3));
      check(const DisplayConfig(), const DisplayConfig(),
          DisplayConfig.compact());
      final d = newTestDriver();
      d.puts('Hi');
      check(d.snapshot(), d.snapshot(),
          DisplayDriver.wrap(d.config, d.memory).snapshot());
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
