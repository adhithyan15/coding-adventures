/// Seeded properties for `coding_adventures_display`, on the
/// in-lane `pbt` engine: clear semantics, cursor bounds, the
/// putCharAt single-cell + cursor-stable model, scroll movement,
/// snapshot consistency, and memory sharing — all fixed-seed.
library;

import 'dart:io';

import 'package:coding_adventures_display/display.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

DisplayDriver freshCompact() {
  final config = DisplayConfig.compact();
  return DisplayDriver(
      config, List.filled(config.columns * config.rows * bytesPerCell, 0));
}

/// Random op: 0 = putChar(byte), 1 = putCharAt, 2 = setCursor,
/// 3 = clear, 4 = scroll, 5 = puts(short ascii).
Gen<(int, List<int>)> genOp() => Gen.tuple2(
      Gen.u8().map((b) => b % 6),
      Gen.list(0, 6, Gen.u8()),
    );

void applyOp(DisplayDriver d, (int, List<int>) op) {
  int at(int i) => i < op.$2.length ? op.$2[i] : 0;
  switch (op.$1) {
    case 0:
      d.putChar(at(0));
    case 1:
      d.putCharAt(at(0) % 12, at(1) % 44, at(2), at(3));
    case 2:
      d.setCursor(at(0) % 12, at(1) % 44);
    case 3:
      d.clear();
    case 4:
      d.scroll();
    default:
      d.puts(String.fromCharCodes(op.$2.map((b) => 32 + (b % 95)).toList()));
  }
}

bool cellsEqual(DisplayDriver d, List<int> memory) {
  if (d.memory.length != memory.length) return false;
  for (var i = 0; i < memory.length; i++) {
    if (d.memory[i] != memory[i]) return false;
  }
  return true;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/clear-model', (_) {
      assertProperty(
        Gen.list(0, 30, genOp()),
        (ops) {
          final d = freshCompact();
          for (final op in ops) {
            applyOp(d, op);
          }
          d.clear();
          for (var row = 0; row < d.config.rows; row++) {
            for (var col = 0; col < d.config.columns; col++) {
              final cell = d.getCell(row, col);
              if (cell.character != 0x20) return false;
              if (cell.attribute != defaultAttribute) return false;
            }
          }
          return d.getCursor() == const CursorPosition(row: 0, col: 0);
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22401)),
      );
      return const Pass();
    })
    ..add('props/cursor-bounds', (_) {
      assertProperty(
        Gen.list(0, 40, genOp()),
        (ops) {
          final d = freshCompact();
          for (final op in ops) {
            applyOp(d, op);
            final c = d.getCursor();
            if (c.row < 0 ||
                c.col < 0 ||
                c.row >= d.config.rows ||
                c.col >= d.config.columns) {
              return false;
            }
          }
          return true;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22402)),
      );
      return const Pass();
    })
    ..add('props/putcharat-model', (_) {
      assertProperty(
        Gen.tuple3(
            Gen.integer(BigInt.zero, BigInt.from(9)).map((b) => b.toInt()),
            Gen.integer(BigInt.zero, BigInt.from(39)).map((b) => b.toInt()),
            Gen.tuple2(Gen.u8(), Gen.u8())),
        (t) {
          final d = freshCompact();
          final before = [...d.memory];
          final cursorBefore = d.getCursor();
          d.putCharAt(t.$1, t.$2, t.$3.$1, t.$3.$2);
          final off = (t.$1 * d.config.columns + t.$2) * bytesPerCell;
          // At most the 2 target bytes change (fewer, when
          // the write matches what was there).
          var changed = 0;
          for (var i = 0; i < before.length; i++) {
            if (d.memory[i] != before[i]) {
              if (i != off && i != off + 1) return false;
              changed++;
            }
          }
          if (changed > 2) return false;
          if (d.memory[off] != t.$3.$1) return false;
          if (d.memory[off + 1] != t.$3.$2) return false;
          return d.getCursor() == cursorBefore;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(22403)),
      );
      return const Pass();
    })
    ..add('props/scroll-model', (_) {
      assertProperty(
        Gen.integer(BigInt.from(1), BigInt.from(15)).map((b) => b.toInt()),
        (n) {
          final d = freshCompact();
          // Distinct marker per row.
          for (var row = 0; row < d.config.rows; row++) {
            d.putCharAt(row, 0, 65 + row, defaultAttribute);
          }
          for (var i = 0; i < n; i++) {
            d.scroll();
          }
          for (var row = 0; row < d.config.rows; row++) {
            final want = row + n < d.config.rows ? 65 + row + n : 0x20;
            if (d.getCell(row, 0).character != want) return false;
          }
          return d.getCursor() ==
              CursorPosition(row: d.config.rows - 1, col: 0);
        },
        PbtOptions(numTests: 50, seed: BigInt.from(22404)),
      );
      return const Pass();
    })
    ..add('props/snapshot-model', (_) {
      assertProperty(
        Gen.list(0, 30, genOp()),
        (ops) {
          final d = freshCompact();
          for (final op in ops) {
            applyOp(d, op);
          }
          final snap = d.snapshot();
          if (snap.lines.length != d.config.rows) return false;
          if (snap.rows != d.config.rows) return false;
          if (snap.columns != d.config.columns) return false;
          if (snap.cursor != d.getCursor()) return false;
          for (final line in snap.lines) {
            if (line.length > d.config.columns) return false;
          }
          final padded = snap.toStringPadded().split('\n');
          if (padded.length != d.config.rows) return false;
          for (var i = 0; i < padded.length; i++) {
            if (padded[i].length != d.config.columns) return false;
            if (!padded[i].startsWith(snap.lines[i])) return false;
          }
          return true;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22405)),
      );
      return const Pass();
    })
    ..add('props/memory-sharing', (_) {
      assertProperty(
        Gen.list(0, 20, genOp()),
        (ops) {
          final config = DisplayConfig.compact();
          final memory =
              List.filled(config.columns * config.rows * bytesPerCell, 0);
          final d = DisplayDriver(config, memory);
          if (!identical(d.memory, memory)) return false;
          for (final op in ops) {
            applyOp(d, op);
            if (!cellsEqual(d, memory)) return false;
          }
          return true;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22406)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
