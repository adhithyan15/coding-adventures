import 'dart:collection';
import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_logic_gates/coding_adventures_logic_gates.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// A list that lies: reads of `[]` count up, and after [honest] reads every
/// further read returns [lie] instead of the real element.
class LyingList extends ListBase<int> {
  LyingList(this._data, {this.honest = 1 << 30, this.lie = 7});
  final List<int> _data;
  final int honest;
  final int lie;
  int reads = 0;
  final Map<int, int> perIndex = {};

  @override
  int get length => _data.length;
  @override
  set length(int v) => throw UnsupportedError('fixed');

  @override
  int operator [](int i) {
    reads++;
    perIndex[i] = (perIndex[i] ?? 0) + 1;
    return reads > honest ? lie : _data[i];
  }

  @override
  void operator []=(int i, int v) => throw UnsupportedError('fixed');
}

/// Claims a huge length; any element read is a failure.
class HugeList extends ListBase<int> {
  HugeList(this.claimed);
  final int claimed;
  int reads = 0;
  @override
  int get length => claimed;
  @override
  set length(int v) => throw UnsupportedError('fixed');
  @override
  int operator [](int i) {
    reads++;
    return 0;
  }

  @override
  void operator []=(int i, int v) => throw UnsupportedError('fixed');
}

/// Length changes between reads.
class ShrinkingList extends ListBase<int> {
  int lengthReads = 0;
  @override
  int get length => ++lengthReads == 1 ? 4 : 2;
  @override
  set length(int v) => throw UnsupportedError('fixed');
  @override
  int operator [](int i) => i.isEven ? 1 : 0;
  @override
  void operator []=(int i, int v) => throw UnsupportedError('fixed');
}

/// Spies on toString / == / hashCode.
class Spy {
  static int calls = 0;
  @override
  String toString() {
    calls++;
    return 'spy';
  }

  @override
  bool operator ==(Object other) {
    calls++;
    return false;
  }

  @override
  int get hashCode {
    calls++;
    return 0;
  }
}

T _expectThrows<T extends Object>(void Function() body) {
  try {
    body();
  } on T catch (err) {
    return err;
  }
  throw BootstrapAssertionError('expected $T to be thrown');
}

void registerHardeningTests(Suite suite) {
  suite
    ..add('hardening/snapshots/muxN-never-returns-non-bit', (ctx) {
      for (var honest = 0; honest < 12; honest++) {
        final list = LyingList([0, 1, 0, 1], honest: honest);
        Object? result;
        try {
          result = muxN(list, [1, 1]);
        } on ArgumentError {
          result = null;
        }
        expect(result == null || result == 0 || result == 1).toBeTruthy();
      }
      return const Pass();
    })
    ..add('hardening/snapshots/muxN-lying-list-rejects-or-stays-bit', (ctx) {
      final list = LyingList([0, 1, 0, 1], honest: 4);
      expect(muxN(list, [1, 1])).toBe(1);
      expect(list.reads).toBe(4);
      expect(list.perIndex.values.every((n) => n == 1)).toBeTruthy();
      return const Pass();
    })
    ..add('hardening/snapshots/lying-after-first-read-invalid-bit', (ctx) {
      final list = LyingList([0, 1, 0, 1], honest: 1);
      _expectThrows<InvalidBitError>(() => muxN(list, [0, 0]));
      return const Pass();
    })
    ..add('hardening/snapshots/every-list-entry-reads-index-once', (ctx) {
      final lists = <String, void Function(LyingList)>{
        'andN': andN,
        'orN': orN,
        'xorN': xorN,
        'encoder': (l) => encoder(l),
        'priorityEncoder': (l) => priorityEncoder(l),
        'decoder': (l) => decoder(l),
        'muxN': (l) => muxN(l, [0, 1]),
        'mux4sel': (l) => mux4(0, 1, 0, 1, l),
        'demux': (l) => demux(1, l),
        'register': (l) => register(l, 1),
      };
      lists.forEach((name, call) {
        final l = LyingList([0, 1, 0, 0]);
        try {
          call(l);
        } on ArgumentError {
          // shape errors are fine; reads are what we count
        }
        expect(l.perIndex.values.every((n) => n <= 1)).toBeTruthy();
      });
      return const Pass();
    })
    ..add('hardening/snapshots/length-read-once', (ctx) {
      final l = ShrinkingList();
      expect(xorN(l)).toBe(0);
      expect(l.lengthReads).toBe(1);
      return const Pass();
    })
    ..add('hardening/snapshots/caller-mutation-cannot-affect-result', (ctx) {
      final list = [0, 1, 0, 1];
      final result = muxN(list, [1, 0]);
      list[1] = 0;
      expect(result).toBe(1);
      return const Pass();
    })
    ..add('hardening/snapshots/mux8-rejects-wrong-size-without-reads', (ctx) {
      final h = HugeList(1099511627776);
      _expectThrows<ArgumentError>(() => mux8(h, [0, 0, 0]));
      expect(h.reads).toBe(0);
      return const Pass();
    })
    ..add('hardening/caps/huge-lists-rejected-without-reads', (ctx) {
      final h = HugeList(1099511627776);
      for (final call in <void Function()>[
        () => andN(h),
        () => orN(h),
        () => xorN(h),
        () => muxN(h, [0]),
        () => encoder(h),
        () => priorityEncoder(h),
        () => decoder(h),
        () => demux(1, h),
        () => register(h, 1),
        () => mux4(0, 0, 0, 0, h),
      ]) {
        _expectThrows<ArgumentError>(call);
      }
      expect(h.reads).toBe(0);
      return const Pass();
    })
    ..add('hardening/caps/negative-claimed-length-throws', (ctx) {
      _expectThrows<ArgumentError>(() => xorN(HugeList(-1)));
      return const Pass();
    })
    ..add('hardening/caps/n-ary-and-mux-65536-boundary', (ctx) {
      final ok = List<Bit>.filled(65536, 1);
      expect(andN(ok)).toBe(1);
      expect(orN(ok)).toBe(1);
      expect(xorN(ok)).toBe(0);
      final tooMany = List<Bit>.filled(65537, 1);
      _expectThrows<ArgumentError>(() => andN(tooMany));
      _expectThrows<ArgumentError>(() => orN(tooMany));
      _expectThrows<ArgumentError>(() => xorN(tooMany));
      _expectThrows<ArgumentError>(() => encoder(tooMany));
      _expectThrows<ArgumentError>(() => priorityEncoder(tooMany));
      expect(muxN(List<Bit>.filled(65536, 1), List<Bit>.filled(16, 0))).toBe(1);
      _expectThrows<ArgumentError>(
        () => muxN(List<Bit>.filled(131072, 1), List<Bit>.filled(17, 0)),
      );
      return const Pass();
    })
    ..add('hardening/caps/decoder-16-17-63-64-select-bits', (ctx) {
      expect(decoder(List<Bit>.filled(16, 0)).length).toBe(65536);
      for (final n in [17, 63, 64, 65]) {
        final err =
            _expectThrows<ArgumentError>(() => decoder(List<Bit>.filled(n, 0)));
        expect(err is RangeError).toBeFalsy();
      }
      return const Pass();
    })
    ..add('hardening/caps/demux-select-and-output-count-cap', (ctx) {
      expect(demux(1, List<Bit>.filled(16, 0)).length).toBe(65536);
      for (final n in [17, 63, 64]) {
        _expectThrows<ArgumentError>(() => demux(1, List<Bit>.filled(n, 0)));
      }
      _expectThrows<ArgumentError>(() => demux(1, [0], 4503599627370496));
      return const Pass();
    })
    ..add('hardening/caps/register-shift-register-counter-widths', (ctx) {
      expect(register(List<Bit>.filled(65536, 0), 1).$1.length).toBe(65536);
      _expectThrows<ArgumentError>(
        () => register(List<Bit>.filled(65537, 0), 1),
      );
      _expectThrows<ArgumentError>(
        () => shiftRegister(0, 1, width: 65537),
      );
      _expectThrows<ArgumentError>(
        () => shiftRegister(0, 1, width: 1099511627776),
      );
      expect(counter(1, width: 64).$1.length).toBe(64);
      _expectThrows<ArgumentError>(() => counter(1, width: 65));
      _expectThrows<ArgumentError>(() => counter(1, width: 1099511627776));
      _expectThrows<ArgumentError>(
        () => CounterState(value: HugeList(1099511627776), ffState: const []),
      );
      _expectThrows<ArgumentError>(
        () => register(
          [0, 1],
          1,
          state: List.filled(70000, const FlipFlopState()),
        ),
      );
      return const Pass();
    })
    ..add('hardening/no-caller-code/spy-objects-never-stringified', (ctx) {
      Spy.calls = 0;
      final spyList = <Object?>[Spy(), 1];
      var caught = false;
      try {
        andN(spyList.cast<int>().toList(growable: false));
      } on InvalidBitError {
        caught = true;
      } on TypeError {
        caught = true;
      }
      expect(caught).toBeTruthy();
      expect(Spy.calls).toBe(0);
      return const Pass();
    })
    ..add('hardening/no-caller-code/invalid-bit-error-sanitises-non-int',
        (ctx) {
      Spy.calls = 0;
      final e = InvalidBitError(Spy(), 'a');
      expect(e.toString()).toContain('non-integer value');
      expect(e.invalidValue).toBe('non-integer value');
      expect(Spy.calls).toBe(0);
      _expectThrows<InvalidBitError>(() => validateBit(Spy(), 'x'));
      _expectThrows<InvalidBitError>(() => validateBit(1.5, 'x'));
      _expectThrows<InvalidBitError>(() => validateBit('1', 'x'));
      _expectThrows<InvalidBitError>(() => validateBit(null, 'x'));
      expect(Spy.calls).toBe(0);
      return const Pass();
    })
    ..add('hardening/no-caller-code/shape-errors-never-embed-list', (ctx) {
      final err = _expectThrows<ArgumentError>(() => encoder([1, 1]));
      expect(err.toString()).not.toContain('[1, 1]');
      return const Pass();
    })
    ..add('hardening/no-caller-code/error-names-built-from-index', (ctx) {
      final err = _expectThrows<InvalidBitError>(() => andN([1, 0, 3]));
      expect(err.name).toBe('inputs[2]');
      expect(err.invalidValue).toBe(3);
      return const Pass();
    })
    ..add('hardening/hostile-shapes/one-element-lying-list', (ctx) {
      _expectThrows<InvalidBitError>(
        () => xorN(LyingList([1], honest: 0)),
      );
      expect(xorN(LyingList([1]))).toBe(1);
      _expectThrows<ArgumentError>(
        () => andN(LyingList([1], honest: 0)),
      );
      return const Pass();
    })
    ..add('hardening/hostile-shapes/growing-list-cannot-loop-forever', (ctx) {
      final g = GrowingList();
      expect(xorN(g)).toBe(0);
      expect(g.lengthReads).toBe(1);
      expect(andN(GrowingList())).toBe(0);
      return const Pass();
    })
    ..add('hardening/hostile-shapes/decoder-demux-45-62-before-alloc', (ctx) {
      for (final n in [45, 62]) {
        _expectThrows<ArgumentError>(() => decoder(List<Bit>.filled(n, 0)));
        _expectThrows<ArgumentError>(() => demux(1, List<Bit>.filled(n, 0)));
      }
      return const Pass();
    })
    ..add('hardening/hostile-shapes/invalid-bit-error-is-error-not-exception',
        (ctx) {
      final e = InvalidBitError(2, 'a');
      expect(e).toBeInstanceOf<Error>();
      expect(e is Exception).toBeFalsy();
      expect(e).toBeInstanceOf<ArgumentError>();
      return const Pass();
    })
    ..add('hardening/hostile-shapes/shape-errors-retain-no-caller-ref', (ctx) {
      final err = _expectThrows<ArgumentError>(() => andN([1]));
      expect(err.invalidValue).toBeInstanceOf<int>();
      return const Pass();
    })
    ..add('hardening/hostile-shapes/list-dynamic-from-json-decode-fails',
        (ctx) {
      final Object? decoded = jsonDecode('[1, 0]');
      _expectThrows<TypeError>(() => Function.apply(andN, [decoded]));
      final cast = (decoded! as List<dynamic>).cast<int>().toList();
      expect(andN(cast)).toBe(0);
      final bad = (jsonDecode('[1, "x"]') as List<dynamic>).cast<int>();
      _expectThrows<TypeError>(() => andN(bad.toList()));
      return const Pass();
    });

  if (identical(1, 1.0)) {
    registerWebCanonicalTests(suite);
  }
}

bool _isNegZero(Object? x) => x is num && x == 0 && (1 / x).isNegative;

void registerWebCanonicalTests(Suite suite) {
  // On dart2js `-0.0` and `1.0` pass as bits; outputs must be fresh canonical
  // ints (never the caller's -0.0). VM cannot even express these as `int`.
  // Lazily typed as int: only evaluated inside web-only tests.
  int nzf() => (-0.0 as dynamic) as int;
  int onef() => (1.0 as dynamic) as int;

  suite
    ..add('hardening/web-canonical/srLatch-canonical-0', (ctx) {
      final nz = nzf(), one = onef();
      final r = srLatch(0, 0, q: nz, qBar: one);
      expect(_isNegZero(r.$1)).toBeFalsy();
      expect(r == (0, 1)).toBeTruthy();
      return const Pass();
    })
    ..add('hardening/web-canonical/latches-registers-counters-demux-tristate',
        (ctx) {
      final nz = nzf(), one = onef();
      final d = dLatch(nz, 0, q: nz, qBar: one);
      expect(_isNegZero(d.$1)).toBeFalsy();
      final reg = register([nz, one], 0);
      expect(reg.$1.any(_isNegZero)).toBeFalsy();
      final out = Function.apply(demux, [
        nz,
        [0],
      ]) as List<Bit>;
      expect(out.any(_isNegZero)).toBeFalsy();
      expect(_isNegZero(triState(nz, one))).toBeFalsy();
      expect(
        _isNegZero(
          Function.apply(andN, [
            [nz, one],
          ]),
        ),
      ).toBeFalsy();
      final c = Function.apply(
        counter,
        [0],
        {
          #state: CounterState(
            value: [nz, nz],
            ffState: const [FlipFlopState(), FlipFlopState()],
          ),
          #width: 2,
        },
      ) as (List<Bit>, CounterState);
      expect(c.$2.value.any(_isNegZero)).toBeFalsy();
      return const Pass();
    });
}

/// Reports a growing length on every read after the first.
class GrowingList extends ListBase<int> {
  int lengthReads = 0;
  @override
  int get length => 4 + lengthReads++;
  @override
  set length(int v) => throw UnsupportedError('fixed');
  @override
  int operator [](int i) => i.isEven ? 1 : 0;
  @override
  void operator []=(int i, int v) => throw UnsupportedError('fixed');
}

Future<void> main(List<String> args) async {
  final suite = Suite();
  registerHardeningTests(suite);
  exitCode = await runMain(suite, args);
}
