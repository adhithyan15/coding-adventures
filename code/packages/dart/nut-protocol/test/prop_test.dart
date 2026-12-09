/// Property tests for `coding_adventures_nut_protocol` over
/// the in-lane `pbt` package: token byte-model agreement,
/// listing round-trips, and truncation refusal. Fixed seeds.
library;

import 'dart:convert';

import 'package:coding_adventures_nut_protocol/nut_protocol.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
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

int _draw(List<int> state, int n) => (_next(state) >> 16) % n;

// Token alphabet plus hostile neighbors.
const _tokenPool = [
  0x61,
  0x5a,
  0x39,
  0x2e,
  0x5f,
  0x2d,
  0x20,
  0x40,
  0x2f,
  0x00,
  0x1f,
  0x7f,
  0x80,
  0xe9,
  0x2603,
  0x22,
  0x5c,
];

String _token(List<int> state) {
  final len = _draw(state, 140);
  return String.fromCharCodes([
    for (var i = 0; i < len; i++) _tokenPool[_draw(state, _tokenPool.length)],
  ]);
}

bool _modelValid(String value) {
  final bytes = utf8.encode(value);
  if (value.isEmpty || bytes.length > maxNameBytes) {
    return false;
  }
  for (final byte in bytes) {
    final alnum = (byte >= 0x30 && byte <= 0x39) ||
        (byte >= 0x41 && byte <= 0x5a) ||
        (byte >= 0x61 && byte <= 0x7a);
    if (!alnum && byte != 0x2e && byte != 0x5f && byte != 0x2d) {
      return false;
    }
  }
  return true;
}

bool _probeValid(void Function(String) f, String value) {
  try {
    f(value);
  } on NutInvalidName {
    return false;
  }
  return true;
}

// Value codepoints: printable ASCII plus escapes plus legal
// non-ASCII (never Cc, never Cn).
const _valuePool = [
  0x61,
  0x62,
  0x20,
  0x22,
  0x5c,
  0xa0,
  0xad,
  0x2028,
  0x2603,
  0x10348,
  0xfeff,
  0xe0001,
  0xfdd0,
  0xfffe,
  0x7e,
  0x21,
];

String _rawValue(List<int> state) {
  final len = _draw(state, 12);
  return String.fromCharCodes([
    for (var i = 0; i < len; i++) _valuePool[_draw(state, _valuePool.length)],
  ]);
}

String _quote(String raw) {
  final out = StringBuffer('"');
  for (final rune in raw.runes) {
    if (rune == 0x22 || rune == 0x5c) {
      out.writeCharCode(0x5c);
    }
    out.writeCharCode(rune);
  }
  out.write('"');
  return out.toString();
}

String _safeName(List<int> state) {
  const alphabet = 'ab19.-_';
  final len = 1 + _draw(state, 8);
  return String.fromCharCodes([
    for (var i = 0; i < len; i++)
      alphabet.codeUnitAt(_draw(state, alphabet.length)),
  ]);
}

void main() {
  group('properties', () {
    test('token validation matches the byte model', () {
      _check(
        'token model',
        checkProperty<BigInt>(
          _b(20101),
          PbtOptions(numTests: 400, seed: _b(20101)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final value = _token(state);
            return _probeValid(validateUpsName, value) == _modelValid(value) &&
                _probeValid(validateVariableName, value) == _modelValid(value);
          },
        ),
      );
    });

    test('listings round-trip exactly', () {
      _check(
        'round trip',
        checkProperty<BigInt>(
          _b(20102),
          PbtOptions(numTests: 200, seed: _b(20102)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final ups = _safeName(state);
            final count = _draw(state, 6);
            final names = <String>[];
            final values = <String>[];
            for (var i = 0; i < count; i++) {
              var name = _safeName(state);
              while (names.contains(name)) {
                name = '${name}x';
              }
              names.add(name);
              values.add(_rawValue(state));
            }
            final text = StringBuffer('BEGIN LIST VAR $ups\n');
            for (var i = 0; i < count; i++) {
              text.writeln('VAR $ups ${names[i]} ${_quote(values[i])}');
            }
            text.writeln('END LIST VAR $ups');
            // Randomize CRLF per line.
            final lines = text.toString().split('\n');
            final withEndings = StringBuffer();
            for (var i = 0; i < lines.length - 1; i++) {
              withEndings.write(lines[i]);
              withEndings.write(_draw(state, 2) == 0 ? '\r\n' : '\n');
            }
            final response = decodeListVarResponse(
              utf8.encode(withEndings.toString()),
              ups,
            );
            if (response.upsName != ups || response.variables.length != count) {
              return false;
            }
            for (var i = 0; i < count; i++) {
              if (response.variables[i].name != names[i] ||
                  response.variables[i].value != values[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('every truncation refuses', () {
      _check(
        'truncation refusal',
        checkProperty<BigInt>(
          _b(20103),
          PbtOptions(numTests: 40, seed: _b(20103)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final ups = _safeName(state);
            final text = 'BEGIN LIST VAR $ups\n'
                'VAR $ups a "1"\n'
                'VAR $ups b "2"\n'
                'END LIST VAR $ups\n';
            final bytes = utf8.encode(text);
            for (var cut = 0; cut < bytes.length; cut++) {
              try {
                decodeListVarResponse(bytes.sublist(0, cut), ups);
              } on NutProtocolError {
                continue;
              }
              return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
