/// Property tests for `coding_adventures_vos_thread_contract`
/// over the in-lane `pbt` package: payload Debug round-trips,
/// validation bands, and config distinctness. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_vos_thread_contract/vos_thread_contract.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

void main() {
  group('properties', () {
    test('payload debugs spell every u8 value', () {
      _check(
        'payload debug',
        checkProperty<BigInt>(
          _b(18701),
          PbtOptions(numTests: 300, seed: _b(18701)),
          (rng) => Gen.integer(_b(0), _b(255)).sample(rng),
          (i) =>
              Reply.created(i.toInt()).toString() == 'Created(${i.toInt()})' &&
              RunTarget.slot(i.toInt()).toString() == 'Slot(${i.toInt()})',
        ),
      );
    });

    test('validation accepts exactly 0..255', () {
      _check(
        'validation band',
        checkProperty<BigInt>(
          _b(18702),
          PbtOptions(numTests: 300, seed: _b(18702)),
          (rng) => Gen.integer(_b(-300), _b(600)).sample(rng),
          (i) {
            final v = i.toInt();
            var createdThrew = false;
            var slotThrew = false;
            try {
              Reply.created(v);
            } on ArgumentError {
              createdThrew = true;
            }
            try {
              RunTarget.slot(v);
            } on ArgumentError {
              slotThrew = true;
            }
            final want = v < 0 || v > 255;
            return createdThrew == want && slotThrew == want;
          },
        ),
      );
    });

    test('configs are distinct and self-equal', () {
      _check(
        'config model',
        checkProperty<(BigInt, BigInt)>(
          _b(18703),
          PbtOptions(numTests: 300, seed: _b(18703)),
          (rng) => Gen.tuple2(
            Gen.integer(_b(0), _b(7)),
            Gen.integer(_b(0), _b(7)),
          ).sample(rng),
          (t) {
            Config of(int bits) => Config(
                  high0: bits & 1 != 0,
                  tag0: bits & 2 != 0,
                  tag1: bits & 4 != 0,
                );
            final a = of(t.$1.toInt());
            final b = of(t.$2.toInt());
            return (a == b) == (t.$1 == t.$2);
          },
        ),
      );
    });
  });
}
