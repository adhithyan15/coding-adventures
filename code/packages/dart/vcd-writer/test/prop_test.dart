/// Property tests for `coding_adventures_vcd_writer` over
/// the in-lane `pbt` package: twin-run determinism with
/// output-shape invariants, id allocation, no-duplicate
/// filtering against a model, attach routing against a map
/// model, and Debug hygiene over hostile strings. Fixed
/// seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_vcd_writer/vcd_writer.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

/// Small printable names plus hostile scalars (never
/// unassigned Cn: the documented escape-table boundary).
String _name(List<int> state) {
  const pool = [
    0x61,
    0x62,
    0x63,
    0x22,
    0x5c,
    0x0a,
    0x00,
    0x01,
    0x7f,
    0x80,
    0xa0,
    0xad,
    0x2028,
    0x2603,
    0x10348,
    0xfeff,
    0xe0001,
    0xfdd0,
    0xfffe,
  ];
  final len = (_next(state) >> 16) % 4;
  return String.fromCharCodes([
    for (var i = 0; i < len; i++) pool[(_next(state) >> 16) % pool.length],
  ]);
}

/// Drives one writer from [seed]; returns the finished text.
String _run(int seed) {
  final state = [seed + 1];
  int draw(int n) => (_next(state) >> 16) % n;
  final vcd = VcdWriter(draw(2) == 0 ? '1ps' : '1ns');
  final ids = <String>[];
  var ended = false;
  final ops = 4 + draw(24);
  for (var i = 0; i < ops; i++) {
    switch (draw(8)) {
      case 0:
        vcd.openScope(_name(state));
      case 1:
        vcd.closeScope();
      case 2:
        const widths = [0, 1, 2, 4, 8, 32, 63, 64, 65, 128];
        const kinds = ['wire', 'reg', 'real', 'x'];
        ids.add(
          vcd.declare(
            _name(state),
            widths[draw(widths.length)],
            kinds[draw(kinds.length)],
          ),
        );
      case 3:
        vcd.endDefinitions();
        ended = true;
      case 4:
        vcd.time(draw(30));
      case 5:
        if (ids.isNotEmpty) {
          const vals = [0, 1, 2, 3, -1, -5, 255, 0x7fffffff];
          vcd.valueChange(ids[draw(ids.length)], vals[draw(vals.length)]);
        }
      case 6:
        if (ids.isNotEmpty) {
          vcd.valueChangeAt(draw(30), ids[draw(ids.length)], draw(9) - 4);
        }
      case 7:
        if (ended) {
          vcd.dumpInitial({
            for (final id in ids)
              if (draw(2) == 0) id: draw(5) - 2,
          });
        }
    }
  }
  return vcd.finish();
}

bool _wellFormed(String text) {
  final lines = text.split('\n');
  // Trailing newline leaves one empty tail.
  if (lines.isEmpty || lines.last.isNotEmpty) {
    return false;
  }
  final stamp = RegExp(r'^#[0-9]+$');
  for (final line in lines) {
    if (line.isEmpty) {
      continue;
    }
    if (line.startsWith('#') && !stamp.hasMatch(line)) {
      return false;
    }
  }
  return text.startsWith('\$date 2026-06-13 00:00:00 UTC \$end\n') &&
      text.contains('\$version Silicon-Stack VCD Writer 0.1.0 \$end\n');
}

void main() {
  group('properties', () {
    test('twin runs agree with well-formed output', () {
      _check(
        'run determinism',
        checkProperty<BigInt>(
          _b(18501),
          PbtOptions(numTests: 200, seed: _b(18501)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final a = _run(seed.toInt());
            final b = _run(seed.toInt());
            return a == b && _wellFormed(a);
          },
        ),
      );
    });

    test('allocated ids are unique with single-char prefix order', () {
      _check(
        'id allocation',
        checkProperty<BigInt>(
          _b(18502),
          PbtOptions(numTests: 100, seed: _b(18502)),
          (rng) => Gen.integer(_b(1), _b(300)).sample(rng),
          (n) {
            final vcd = VcdWriter('1ps');
            final ids = [
              for (var i = 0; i < n.toInt(); i++) vcd.declare('s$i', 1, 'wire'),
            ];
            if (ids.toSet().length != ids.length) {
              return false;
            }
            for (var i = 0; i < ids.length && i < 94; i++) {
              if (ids[i].length != 1 || ids[i].codeUnitAt(0) != 0x21 + i) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('no-duplicate filter matches a last-value model', () {
      _check(
        'dedup model',
        checkProperty<BigInt>(
          _b(18503),
          PbtOptions(numTests: 200, seed: _b(18503)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) => (_next(state) >> 16) % n;
            final vcd = VcdWriter('1ps');
            final ids = [
              vcd.declare('a', 1, 'wire'),
              vcd.declare('b', 4, 'wire'),
            ];
            vcd.endDefinitions();
            vcd.time(0);
            // Model: counts value lines the reference must emit.
            final last = <String, int>{};
            var expectedLines = 0;
            final ops = 4 + draw(20);
            for (var i = 0; i < ops; i++) {
              final id = ids[draw(2)];
              const vals = [0, 1, 2, 3];
              final v = vals[draw(vals.length)];
              if (last[id] != v) {
                last[id] = v;
                expectedLines++;
              }
              vcd.valueChange(id, v);
            }
            final body = vcd.finish().split('#0\n').last;
            final valueLines = body
                .split('\n')
                .where((l) =>
                    l.startsWith('0') || l.startsWith('1') || l.startsWith('b'))
                .length;
            return valueLines == expectedLines;
          },
        ),
      );
    });

    test('attach agrees with the map model', () {
      _check(
        'attach model',
        checkProperty<BigInt>(
          _b(18504),
          PbtOptions(numTests: 200, seed: _b(18504)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) => (_next(state) >> 16) % n;
            final map = {
              for (var i = 0; i < draw(5); i++) 'sig$i': 'id$i',
            };
            final router = attach(map);
            for (var i = 0; i < 8; i++) {
              final name = draw(2) == 0 ? 'sig${draw(6)}' : _name(state);
              final ev = SignalEvent(
                  time: draw(50), signal: name, newValue: draw(9) - 4);
              final got = router(ev);
              final want = map[name];
              if (want == null
                  ? got != null
                  : got != (ev.time, want, ev.newValue)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('VarDef debug never leaks raw controls', () {
      _check(
        'debug hygiene',
        checkProperty<BigInt>(
          _b(18505),
          PbtOptions(numTests: 300, seed: _b(18505)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final def = VarDef(
              name: _name(state),
              width: (_next(state) >> 16) % 70,
              varId: _name(state),
              kind: _name(state),
            );
            for (final r in def.toString().runes) {
              if (r < 0x20 || (r >= 0x7f && r <= 0x9f)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
