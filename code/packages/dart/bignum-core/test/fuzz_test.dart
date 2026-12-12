/// Hostile-input fuzz campaign for the bignum-core lane over the in-lane
/// `fuzz` package: raw bytes decode (malformed sequences become U+FFFD) and
/// drive all four parse paths plus arithmetic. Only the typed parse errors
/// may escape; every successful parse must be deterministic and must
/// round-trip through its own display (within the parse digit budget —
/// over-budget displays must refuse instead). Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

/// Count of ASCII digit characters in a display string (signs, dots,
/// and slashes excluded) — the quantity the parse budget measures.
int _digitCount(String s) {
  var n = 0;
  for (var i = 0; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (c >= 0x30 && c <= 0x39) n++;
  }
  return n;
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  cov.recordEdge(text.length % 64);

  BigInteger? i1, i2;
  try {
    i1 = BigInteger.parse(text);
    cov.recordEdge(100);
  } on ParseBigIntError {
    i1 = null;
  }
  try {
    i2 = BigInteger.parse(text);
  } on ParseBigIntError {
    i2 = null;
  }
  if (i1 != i2) {
    return const OutcomeCrash('model-divergence', ['int-nondeterministic']);
  }
  if (i1 != null) {
    cov.recordEdge(101);
    final display = i1.toString();
    BigInteger? rt;
    try {
      rt = BigInteger.parse(display);
    } on ParseBigIntError {
      rt = null;
    }
    if (rt != null) {
      if (rt != i1) {
        return const OutcomeCrash('model-divergence', ['int-roundtrip']);
      }
    } else if (_digitCount(display) <= BigInteger.defaultMaxParseDigits) {
      // A re-parse may only refuse an over-budget display.
      return const OutcomeCrash('model-divergence', ['int-roundtrip-refused']);
    }
    // Arithmetic on hostile-but-valid values must stay consistent.
    final doubled = i1.add(i1);
    if (doubled.sub(i1) != i1) {
      return const OutcomeCrash('model-divergence', ['int-add-sub']);
    }
    if (!i1.isZero) {
      final (q, r) = doubled.divRem(i1);
      if (q.mul(i1).add(r) != doubled) {
        return const OutcomeCrash('model-divergence', ['int-divrem']);
      }
    }
  }

  BigRational? r1, r2;
  try {
    r1 = BigRational.parse(text);
    cov.recordEdge(102);
  } on ParseRatioError {
    r1 = null;
  }
  try {
    r2 = BigRational.parse(text);
  } on ParseRatioError {
    r2 = null;
  }
  if (r1 != r2) {
    return const OutcomeCrash('model-divergence', ['ratio-nondeterministic']);
  }
  if (r1 != null) {
    final display = r1.toString();
    BigRational? rt;
    try {
      rt = BigRational.parse(display);
    } on ParseRatioError {
      rt = null;
    }
    if (rt != null) {
      if (rt != r1) {
        return const OutcomeCrash('model-divergence', ['ratio-roundtrip']);
      }
    } else if (display
        .split('/')
        .every((p) => _digitCount(p) <= BigInteger.defaultMaxParseDigits)) {
      // A re-parse may only refuse an over-budget display.
      return const OutcomeCrash(
          'model-divergence', ['ratio-roundtrip-refused']);
    }
    if (r1.add(r1).sub(r1) != r1) {
      return const OutcomeCrash('model-divergence', ['ratio-add-sub']);
    }
  }

  BigDecimal? d1, d2;
  try {
    d1 = BigDecimal.parse(text);
    cov.recordEdge(103);
  } on ParseDecimalError {
    d1 = null;
  }
  try {
    d2 = BigDecimal.parse(text);
  } on ParseDecimalError {
    d2 = null;
  }
  if (d1 != d2) {
    return const OutcomeCrash('model-divergence', ['decimal-nondeterministic']);
  }
  if (d1 != null) {
    final display = d1.toString();
    BigDecimal? rt;
    try {
      rt = BigDecimal.parse(display);
    } on ParseDecimalError {
      rt = null;
    }
    if (rt != null) {
      if (rt != d1) {
        return const OutcomeCrash('model-divergence', ['decimal-roundtrip']);
      }
    } else if (_digitCount(display) <= BigInteger.defaultMaxParseDigits) {
      // A re-parse may only refuse an over-budget display.
      return const OutcomeCrash(
          'model-divergence', ['decimal-roundtrip-refused']);
    }
    if (d1.add(d1).sub(d1) != d1) {
      return const OutcomeCrash('model-divergence', ['decimal-add-sub']);
    }
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final corpus = <Uint8List>[
      Uint8List.fromList('0'.codeUnits),
      Uint8List.fromList('-123.45e6'.codeUnits),
      Uint8List.fromList('1/2/3'.codeUnits),
      Uint8List.fromList('99999999999999999999999999'.codeUnits),
      Uint8List.fromList([0, 255, 128, 200]),
      Uint8List.fromList('1e2000000000'.codeUnits),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 2000, seed: BigInt.from(2718), maxInputLen: 64),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(2000));
  });
}
