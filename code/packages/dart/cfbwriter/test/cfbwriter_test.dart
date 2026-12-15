/// Reference mirrors and edge census for `coding_adventures_cfbwriter`.
///
/// The `ref/` group transcribes the 22 Rust `#[test]`s. The source
/// proves its output through the sibling `cfb` reader crate, which
/// has no Dart lane, so this file carries a minimal test-only reader
/// ([TestCompoundFile]) that walks the directory, follows FAT and
/// mini-FAT chains, and extracts streams — every round-trip mirror
/// reopens our bytes through it, exactly like the source does.
library;

import 'dart:io';

import 'package:coding_adventures_cfbwriter/cfbwriter.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

int _u16(List<int> b, int off) => b[off] | (b[off + 1] << 8);

int _u32(List<int> b, int off) =>
    b[off] | (b[off + 1] << 8) | (b[off + 2] << 16) | (b[off + 3] << 24);

int _u64(List<int> b, int off) {
  var v = 0;
  for (var i = 7; i >= 0; i--) {
    v = v * 256 + b[off + i];
  }
  return v;
}

bool listsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// One parsed directory entry.
class _TestEntry {
  const _TestEntry({
    required this.name,
    required this.objectType,
    required this.right,
    required this.child,
    required this.start,
    required this.size,
  });

  final String name;
  final int objectType;
  final int right;
  final int child;
  final int start;
  final int size;
}

/// Minimal test-only CFB reader: opens writer output the way the
/// sibling `cfb` reader crate does (directory walk, FAT chains,
/// mini-FAT dispatch, case-insensitive lookup).
class TestCompoundFile {
  TestCompoundFile(this.bytes) {
    for (var i = 0; i < 8; i++) {
      if (bytes[i] != [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1][i]) {
        throw StateError('bad CFB signature');
      }
    }
    final fatSectorIds = <int>[];
    for (var i = 0; i < 109; i++) {
      final sid = _u32(bytes, 76 + i * 4);
      if (sid == 0xFFFFFFFF) break;
      fatSectorIds.add(sid);
    }
    fat = <int>[];
    for (final sid in fatSectorIds) {
      final base = 512 + sid * 512;
      for (var i = 0; i < 128; i++) {
        fat.add(_u32(bytes, base + i * 4));
      }
    }
    final firstDir = _u32(bytes, 48);
    final dirBytes = followChain(firstDir, fat);
    entries = <_TestEntry>[];
    for (var off = 0; off + 128 <= dirBytes.length; off += 128) {
      final type = dirBytes[off + 66];
      if (type == 0) continue; // unused padding entry
      final nameLen = _u16(dirBytes, off + 64);
      final units = <int>[];
      for (var i = 0; i < nameLen - 2; i += 2) {
        units.add(_u16(dirBytes, off + i));
      }
      entries.add(_TestEntry(
        name: String.fromCharCodes(units),
        objectType: type,
        right: _u32(dirBytes, off + 72),
        child: _u32(dirBytes, off + 76),
        start: _u32(dirBytes, off + 116),
        size: _u64(dirBytes, off + 120),
      ));
    }
    final firstMinifat = _u32(bytes, 60);
    minifat = firstMinifat == 0xFFFFFFFE
        ? <int>[]
        : _parseFat(followChain(firstMinifat, fat));
    final rootStart = entries[0].start;
    miniStream =
        rootStart == 0xFFFFFFFE ? <int>[] : followChain(rootStart, fat);
  }

  final List<int> bytes;
  late final List<int> fat;
  late final List<_TestEntry> entries;
  late final List<int> minifat;
  late final List<int> miniStream;

  static List<int> _parseFat(List<int> raw) {
    final out = <int>[];
    for (var off = 0; off + 4 <= raw.length; off += 4) {
      out.add(_u32(raw, off));
    }
    return out;
  }

  /// Follow a FAT chain from [start], concatenating sector bytes.
  List<int> followChain(int start, List<int> fatTable) {
    final out = <int>[];
    var s = start;
    var guard = 0;
    while (s != 0xFFFFFFFE) {
      if (s == 0xFFFFFFFF || s >= fatTable.length) {
        throw StateError('broken chain at $s');
      }
      out.addAll(bytes.sublist(512 + s * 512, 512 + s * 512 + 512));
      s = fatTable[s];
      guard++;
      if (guard > fatTable.length + 1) {
        throw StateError('FAT cycle');
      }
    }
    return out;
  }

  /// Stream names via the root's right-sibling chain, like the reader.
  List<String> streamNames() {
    final names = <String>[];
    var id = entries[0].child;
    var guard = 0;
    while (id != 0xFFFFFFFF) {
      names.add(entries[id].name);
      id = entries[id].right;
      guard++;
      if (guard > entries.length) throw StateError('sibling cycle');
    }
    return names;
  }

  /// Read a stream by name (case-insensitive, like the reader).
  List<int>? readStream(String name) {
    final want = name.toLowerCase();
    _TestEntry? found;
    for (final e in entries) {
      if (e.objectType == 0x02 && e.name.toLowerCase() == want) {
        found = e;
        break;
      }
    }
    if (found == null) return null;
    if (found.size == 0) return <int>[];
    if (found.size >= 4096) {
      return followChain(found.start, fat).sublist(0, found.size);
    }
    final out = <int>[];
    var m = found.start;
    var guard = 0;
    while (m != 0xFFFFFFFE) {
      out.addAll(miniStream.sublist(m * 64, m * 64 + 64));
      m = minifat[m];
      guard++;
      if (guard > minifat.length + 1) {
        throw StateError('mini-FAT cycle');
      }
    }
    return out.sublist(0, found.size);
  }
}

/// Open [bytes] or throw a bootstrap failure (mirrors `.expect(...)`).
TestCompoundFile mustOpen(List<int> bytes) {
  try {
    return TestCompoundFile(bytes);
  } catch (e) {
    throw StateError('our own reader must open our output: $e');
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/round-trip-mixed-small-and-large', (_) {
      final bytes = writeCfb([
        ('Workbook', List.filled(5000, 0xAB)),
        ('SmallStream', 'hello mini-stream'.codeUnits),
        ('Another', List.filled(100, 0x01)),
      ]);
      final cf = mustOpen(bytes);
      final names = cf.streamNames()..sort();
      expect(names.any((n) => n == 'Workbook')).toBeTruthy();
      expect(names.any((n) => n == 'SmallStream')).toBeTruthy();
      expect(names.any((n) => n == 'Another')).toBeTruthy();
      expect(listsEqual(cf.readStream('Workbook')!, List.filled(5000, 0xAB)))
          .toBeTruthy();
      expect(listsEqual(
              cf.readStream('SmallStream')!, 'hello mini-stream'.codeUnits))
          .toBeTruthy();
      expect(listsEqual(cf.readStream('Another')!, List.filled(100, 0x01)))
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/header-signature-and-version-fields', (_) {
      final bytes = writeCfb([('Only', 'x'.codeUnits)]);
      expect(bytes.sublist(0, 8))
          .toEqual([0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
      expect(_u16(bytes, 24) == 0x003E).toBeTruthy();
      expect(_u16(bytes, 26) == 0x0003).toBeTruthy();
      expect(_u16(bytes, 30) == 0x0009).toBeTruthy();
      expect(_u16(bytes, 32) == 0x0006).toBeTruthy();
      expect(_u16(bytes, 28) == 0xFFFE).toBeTruthy();
      expect(_u32(bytes, 56) == 4096).toBeTruthy();
      expect((bytes.length - 512) % 512 == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/single-large-stream-round-trips', (_) {
      final data = List.filled(4096, 0x42);
      final bytes = writeCfb([('Big', data)]);
      final cf = mustOpen(bytes);
      expect(listsEqual(cf.readStream('Big')!, data)).toBeTruthy();
      return const Pass();
    })
    ..add('ref/single-small-stream-round-trips', (_) {
      final bytes = writeCfb([('Tiny', 'abc'.codeUnits)]);
      final cf = mustOpen(bytes);
      expect(listsEqual(cf.readStream('Tiny')!, 'abc'.codeUnits)).toBeTruthy();
      return const Pass();
    })
    ..add('ref/empty-stream-round-trips', (_) {
      final bytes = writeCfb([
        ('Nothing', <int>[]),
        ('Something', 'data'.codeUnits),
      ]);
      final cf = mustOpen(bytes);
      expect(cf.readStream('Nothing')!.isEmpty).toBeTruthy();
      expect(listsEqual(cf.readStream('Something')!, 'data'.codeUnits))
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/no-streams-produces-valid-empty-cfb', (_) {
      final bytes = CfbWriter().finish();
      final cf = mustOpen(bytes);
      expect(cf.streamNames().isEmpty).toBeTruthy();
      expect(cf.entries.any((e) => e.objectType == 0x05)).toBeTruthy();
      return const Pass();
    })
    ..add('ref/exactly-cutoff-bytes-is-large', (_) {
      final data = List.filled(4096, 0x7E);
      final bytes = writeCfb([('AtCutoff', data)]);
      final cf = mustOpen(bytes);
      expect(listsEqual(cf.readStream('AtCutoff')!, data)).toBeTruthy();
      final small = List.filled(4095, 0x7E);
      final bytes2 = writeCfb([('JustUnder', small)]);
      final cf2 = mustOpen(bytes2);
      expect(listsEqual(cf2.readStream('JustUnder')!, small)).toBeTruthy();
      return const Pass();
    })
    ..add('ref/many-small-streams-overflow-mini-sectors', (_) {
      final pairs = <(String, List<int>)>[];
      for (var i = 0; i < 50; i++) {
        final len = (i % 200) + 1;
        pairs.add(('s$i', List.filled(len, i & 0xFF)));
      }
      final bytes = writeCfb(pairs);
      final cf = mustOpen(bytes);
      for (final (name, data) in pairs) {
        expect(listsEqual(cf.readStream(name)!, data)).toBeTruthy();
      }
      expect(cf.streamNames().length == 50).toBeTruthy();
      return const Pass();
    })
    ..add('ref/large-stream-spans-multiple-fat-sectors', (_) {
      final data = List.generate(300 * 1024, (i) => i & 0xFF);
      final bytes = writeCfb([('Huge', data)]);
      final cf = mustOpen(bytes);
      expect(listsEqual(cf.readStream('Huge')!, data)).toBeTruthy();
      final numFat = _u32(bytes, 44);
      expect(numFat > 1).toBeTruthy();
      return const Pass();
    })
    ..add('ref/overlong-name-is-truncated-to-31-units', (_) {
      final long = 'A' * 100;
      final bytes = writeCfb([(long, 'payload'.codeUnits)]);
      final cf = mustOpen(bytes);
      final names = cf.streamNames();
      expect(names.length == 1).toBeTruthy();
      expect(names[0].length == 31).toBeTruthy();
      expect(names[0]).toEqual('A' * 31);
      expect(listsEqual(cf.readStream(names[0])!, 'payload'.codeUnits))
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/name-exactly-31-units-is-kept-whole', (_) {
      final name = 'B' * 31;
      final bytes = writeCfb([(name, 'x'.codeUnits)]);
      final cf = mustOpen(bytes);
      expect(listsEqual(cf.readStream(name)!, 'x'.codeUnits)).toBeTruthy();
      return const Pass();
    })
    ..add('ref/control-prefixed-and-unicode-names-round-trip', (_) {
      final bytes = writeCfb([
        ('\u{5}SummaryInformation', 'summary'.codeUnits),
        ('café-Ω', 'unicode'.codeUnits),
      ]);
      final cf = mustOpen(bytes);
      expect(listsEqual(
              cf.readStream('\u{5}SummaryInformation')!, 'summary'.codeUnits))
          .toBeTruthy();
      expect(listsEqual(cf.readStream('café-Ω')!, 'unicode'.codeUnits))
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/builder-and-free-function-agree', (_) {
      final w = CfbWriter();
      w.addStream('One', 'first'.codeUnits);
      w.addStream('Two', 'second'.codeUnits);
      final a = w.finish();
      final b = writeCfb([
        ('One', 'first'.codeUnits),
        ('Two', 'second'.codeUnits),
      ]);
      expect(listsEqual(a, b)).toBeTruthy();
      return const Pass();
    })
    ..add('ref/output-is-deterministic', (_) {
      List<int> mk() => writeCfb([
            ('A', List.filled(5000, 9)),
            ('B', 'tiny'.codeUnits),
          ]);
      expect(listsEqual(mk(), mk())).toBeTruthy();
      return const Pass();
    })
    ..add('ref/mini-stream-spanning-multiple-sectors', (_) {
      final pairs = <(String, List<int>)>[];
      for (var i = 0; i < 20; i++) {
        pairs.add(('m$i', List.filled(200, (i + 1) & 0xFF)));
      }
      final bytes = writeCfb(pairs);
      final cf = mustOpen(bytes);
      for (final (name, data) in pairs) {
        expect(listsEqual(cf.readStream(name)!, data)).toBeTruthy();
      }
      return const Pass();
    })
    ..add('ref/reader-case-insensitive-lookup-on-our-output', (_) {
      final bytes = writeCfb([
        ('Workbook', List.filled(4096, 0)),
      ]);
      final cf = mustOpen(bytes);
      expect(cf.readStream('WORKBOOK') != null).toBeTruthy();
      expect(cf.readStream('workbook') != null).toBeTruthy();
      return const Pass();
    })
    ..add('ref/div-round-up-edges-observable', (_) {
      // (0, 512) -> 0: no small streams means no mini-FAT at all.
      final empty = writeCfb([]);
      expect(_u32(empty, 60) == 0xFFFFFFFE).toBeTruthy();
      expect(_u32(empty, 64) == 0).toBeTruthy();
      expect(_u32(empty, 44) == 1).toBeTruthy();
      // (1, 512) -> 1: one mini-sector needs one mini-FAT sector.
      final one = writeCfb([
        ('a', [7])
      ]);
      expect(_u32(one, 64) == 1).toBeTruthy();
      // 64 mini-sectors still fit one mini-FAT sector (64 <= 128).
      final full = writeCfb([('a', List.filled(4095, 1))]);
      expect(_u32(full, 64) == 1).toBeTruthy();
      // 192 mini-sectors spill into a second mini-FAT sector.
      final spill = writeCfb([
        ('a', List.filled(4095, 1)),
        ('b', List.filled(4095, 2)),
        ('c', List.filled(4095, 3)),
      ]);
      expect(_u32(spill, 64) == 2).toBeTruthy();
      return const Pass();
    })
    ..add('ref/truncate-name-boundaries-observable', (_) {
      final short = mustOpen(writeCfb([
        ('short', [1])
      ]));
      expect(short.streamNames()).toEqual(['short']);
      final long = mustOpen(writeCfb([
        ('z' * 40, [1])
      ]));
      expect(long.streamNames()).toEqual(['z' * 31]);
      final exact = mustOpen(writeCfb([
        ('y' * 31, [1])
      ]));
      expect(exact.streamNames()).toEqual(['y' * 31]);
      return const Pass();
    })
    ..add('ref/encode-fat-like-pads-with-freesect', (_) {
      // One small stream: dir + minifat + mini-stream = 3 data
      // sectors, each a 1-long chain, then 1 FAT sector.
      final cf = mustOpen(writeCfb([
        ('a', [7])
      ]));
      expect(cf.fat.sublist(0, 4))
          .toEqual([0xFFFFFFFE, 0xFFFFFFFE, 0xFFFFFFFE, 0xFFFFFFFD]);
      for (var i = 4; i < 128; i++) {
        expect(cf.fat[i] == 0xFFFFFFFF).toBeTruthy();
      }
      return const Pass();
    })
    ..add('ref/encode-fat-like-empty-is-empty', (_) {
      // No small streams: the mini-FAT stream is absent entirely.
      final bytes = writeCfb([]);
      expect(_u32(bytes, 60) == 0xFFFFFFFE).toBeTruthy();
      expect(_u32(bytes, 64) == 0).toBeTruthy();
      final cf = mustOpen(bytes);
      expect(cf.minifat.isEmpty).toBeTruthy();
      expect(cf.miniStream.isEmpty).toBeTruthy();
      return const Pass();
    })
    ..add('ref/pad-to-sector-rounds-up', (_) {
      // 10 bytes of mini-stream pad with zeros to a full sector.
      final cf = mustOpen(writeCfb([('a', List.filled(10, 1))]));
      expect(cf.miniStream.length == 512).toBeTruthy();
      expect(cf.miniStream.sublist(0, 10)).toEqual(List.filled(10, 1));
      expect(cf.miniStream.sublist(10).every((b) => b == 0)).toBeTruthy();
      // A 512-byte mini-stream is already aligned: no extra sector.
      final aligned = mustOpen(writeCfb([('a', List.filled(512, 2))]));
      expect(aligned.miniStream.length == 512).toBeTruthy();
      expect(aligned.miniStream.every((b) => b == 2)).toBeTruthy();
      // Empty mini-stream stays empty (no zero sector emitted).
      final none = mustOpen(writeCfb([('a', List.filled(4096, 3))]));
      expect(none.miniStream.isEmpty).toBeTruthy();
      return const Pass();
    })
    ..add('ref/encode-directory-is-sector-aligned', (_) {
      final bytes = writeCfb([]);
      final cf = mustOpen(bytes);
      final dirBytes = cf.followChain(_u32(bytes, 48), cf.fat);
      expect(dirBytes.length % 512 == 0).toBeTruthy();
      expect(dirBytes[66] == 0x05).toBeTruthy();
      expect(cf.entries.length == 1).toBeTruthy();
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

      final w = CfbWriter();
      expectRangeError(() => w.addStream('a', [256]));
      expectRangeError(() => w.addStream('a', [-1]));
      expectRangeError(() => w.addStream('a', [1, 2, 300]));
      expectRangeError(() => writeCfb([
            ('a', [256])
          ]));
      expectRangeError(() => writeCfb([
            ('a', [0]),
            ('b', [-5])
          ]));
      // Boundary bytes are fine, as is the empty name.
      final bytes = writeCfb([
        ('', [0, 255])
      ]);
      final cf = mustOpen(bytes);
      expect(cf.streamNames()).toEqual(['']);
      expect(listsEqual(cf.readStream('')!, [0, 255])).toBeTruthy();
      return const Pass();
    })
    ..add('edge/input-is-copied', (_) {
      final data = [1, 2, 3];
      final w = CfbWriter();
      w.addStream('a', data);
      data[0] = 99;
      data.add(4);
      final cf = mustOpen(w.finish());
      expect(listsEqual(cf.readStream('a')!, [1, 2, 3])).toBeTruthy();
      return const Pass();
    })
    ..add('edge/duplicate-names-permitted', (_) {
      final bytes = writeCfb([
        ('dup', [1]),
        ('dup', [2, 2]),
      ]);
      final cf = mustOpen(bytes);
      expect(cf.streamNames()).toEqual(['dup', 'dup']);
      // First match wins, like a directory scan.
      expect(listsEqual(cf.readStream('dup')!, [1])).toBeTruthy();
      return const Pass();
    })
    ..add('edge/surrogate-cut-is-lossy', (_) {
      // 40 astral chars = 80 units; the cut at 31 units splits the
      // 16th pair, and the lone lead degrades to U+FFFD.
      final name = '𝄞' * 40;
      expect(name.codeUnits.length == 80).toBeTruthy();
      final cf = mustOpen(writeCfb([
        (name, [1])
      ]));
      final got = cf.streamNames()[0];
      expect(got).toEqual('${'𝄞' * 15}\u{FFFD}');
      expect(got.codeUnits.length == 31).toBeTruthy();
      return const Pass();
    })
    ..add('edge/root-size-is-unpadded', (_) {
      // Root size is the mini-stream length after mini-sector
      // padding (100 -> 128) but before sector padding (512).
      final cf = mustOpen(writeCfb([('a', List.filled(100, 7))]));
      expect(cf.entries[0].size == 128).toBeTruthy();
      expect(cf.miniStream.length == 512).toBeTruthy();
      final exact = mustOpen(writeCfb([('a', List.filled(64, 7))]));
      expect(exact.entries[0].size == 64).toBeTruthy();
      return const Pass();
    })
    ..add('edge/unused-dir-entries', (_) {
      final bytes = writeCfb([]);
      final cf = mustOpen(bytes);
      final dirBytes = cf.followChain(_u32(bytes, 48), cf.fat);
      expect(dirBytes.length == 512).toBeTruthy();
      // Entries 1..3 are unused: type 0, NOSTREAM triple.
      for (var e = 1; e < 4; e++) {
        final off = e * 128;
        expect(dirBytes[off + 66] == 0).toBeTruthy();
        expect(_u32(dirBytes, off + 68) == 0xFFFFFFFF).toBeTruthy();
        expect(_u32(dirBytes, off + 72) == 0xFFFFFFFF).toBeTruthy();
        expect(_u32(dirBytes, off + 76) == 0xFFFFFFFF).toBeTruthy();
      }
      return const Pass();
    })
    ..add('edge/difat-pad', (_) {
      final bytes = writeCfb([
        ('a', [1])
      ]);
      final numFat = _u32(bytes, 44);
      expect(numFat == 1).toBeTruthy();
      // The FAT sector sits right after the 3 data sectors.
      expect(_u32(bytes, 76) == 3).toBeTruthy();
      for (var i = 1; i < 109; i++) {
        expect(_u32(bytes, 76 + i * 4) == 0xFFFFFFFF).toBeTruthy();
      }
      return const Pass();
    })
    ..add('edge/empty-stream-entry', (_) {
      final cf = mustOpen(writeCfb([('e', <int>[])]));
      final entry = cf.entries[1];
      expect(entry.start == 0xFFFFFFFE).toBeTruthy();
      expect(entry.size == 0).toBeTruthy();
      return const Pass();
    })
    ..add('edge/sibling-chain-shape', (_) {
      final bytes = writeCfb([
        ('a', [1]),
        ('b', [2]),
        ('c', [3]),
      ]);
      final cf = mustOpen(bytes);
      final dirBytes = cf.followChain(_u32(bytes, 48), cf.fat);
      int right(int id) => _u32(dirBytes, id * 128 + 72);
      int left(int id) => _u32(dirBytes, id * 128 + 68);
      int child(int id) => _u32(dirBytes, id * 128 + 76);
      expect(child(0) == 1).toBeTruthy();
      expect(right(0) == 0xFFFFFFFF).toBeTruthy();
      expect(right(1) == 2).toBeTruthy();
      expect(right(2) == 3).toBeTruthy();
      expect(right(3) == 0xFFFFFFFF).toBeTruthy();
      for (var id = 0; id < 4; id++) {
        expect(left(id) == 0xFFFFFFFF).toBeTruthy();
        expect(dirBytes[id * 128 + 67] == 0x01).toBeTruthy();
      }
      for (var id = 1; id < 4; id++) {
        expect(child(id) == 0xFFFFFFFF).toBeTruthy();
        expect(dirBytes[id * 128 + 66] == 0x02).toBeTruthy();
      }
      expect(cf.streamNames()).toEqual(['a', 'b', 'c']);
      return const Pass();
    })
    ..add('edge/large-start-patch', (_) {
      final cf = mustOpen(writeCfb([
        ('big', List.filled(4096, 9)),
        ('tiny', [1]),
      ]));
      // dir(1) + minifat(1) + mini-stream(1) = large starts at 3.
      expect(cf.entries[1].start == 3).toBeTruthy();
      expect(cf.entries[2].start == 0).toBeTruthy();
      expect(cf.entries[0].start == 2).toBeTruthy();
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
