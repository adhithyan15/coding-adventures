/// Property tests for
/// `coding_adventures_tls13_certificate_request_message`,
/// using the in-lane `pbt` package: framing round-trips,
/// check order, and rendering redaction — all with fixed
/// seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_certificate_request_message/tls13_certificate_request_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

bool _equal(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

Uint8List _encodeBlock(List<(int, Uint8List)> entries) {
  final out = <int>[0, 0];
  for (final (type, data) in entries) {
    out.addAll([
      (type >> 8) & 0xff,
      type & 0xff,
      (data.length >> 8) & 0xff,
      data.length & 0xff,
      ...data,
    ]);
  }
  final payload = out.length - 2;
  out[0] = (payload >> 8) & 0xff;
  out[1] = payload & 0xff;
  return Uint8List.fromList(out);
}

void main() {
  group('properties', () {
    test('framed bodies round-trip exactly', () {
      final gen = Gen.tuple3(
        Gen.bytes(0, 32),
        Gen.integer(_b(0), _b(0xffff)),
        Gen.bytes(0, 16),
      );
      _check(
        'round-trip',
        checkProperty<(Uint8List, BigInt, Uint8List)>(
          _b(14001),
          PbtOptions(numTests: 400, seed: _b(14001)),
          (rng) => gen.sample(rng),
          (t) {
            final type = t.$2.toInt();
            final block = _encodeBlock([(type, t.$3)]);
            final input = Uint8List.fromList([t.$1.length, ...t.$1, ...block]);
            final request = decodeCertificateRequest(
              input,
              CertificateRequestLimits(
                255,
                ExtensionBlockLimits(65535, 64),
              ),
            );
            if (!_equal(request.context, t.$1) ||
                !identical(request.encodedBody, input)) {
              return false;
            }
            final entries = request.extensions.entries;
            return entries.length == 1 &&
                entries[0].extensionType.wireValue == type &&
                _equal(entries[0].data, t.$3);
          },
        ),
      );
    });

    test('checks run in declaration order', () {
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(300)),
        Gen.integer(_b(0), _b(260)),
        Gen.integer(_b(0), _b(8)),
      );
      _check(
        'check order',
        checkProperty<(BigInt, BigInt, BigInt)>(
          _b(14002),
          PbtOptions(numTests: 400, seed: _b(14002)),
          (rng) => gen.sample(rng),
          (t) {
            final declared = t.$1.toInt() % 256;
            final have = t.$2.toInt();
            final ceiling = t.$3.toInt() % 256;
            // Input: declared length + `have` bytes + one
            // minimal valid extension iff room allows.
            final input = Uint8List.fromList([
              declared,
              for (var i = 0; i < have; i++) 0x42,
            ]);
            CertificateRequestErrorKind? run() {
              try {
                decodeCertificateRequest(
                  input,
                  CertificateRequestLimits(
                    ceiling,
                    ExtensionBlockLimits(65535, 64),
                  ),
                );
                return null;
              } on CertificateRequestError catch (e) {
                return e.kind;
              }
            }

            final kind = run();
            if (declared > ceiling) {
              return kind is ContextTooLong;
            }
            if (1 + declared > input.length) {
              return kind is TruncatedContext;
            }
            // Framing survived: the verdict comes from the
            // extension block (valid or any wrapped failure).
            if (kind == null) {
              return true;
            }
            return kind is Extensions || kind is EmptyExtensions;
          },
        ),
      );
    });

    test('renderings hide context bytes', () {
      final gen = Gen.tuple2(Gen.bytes(1, 32), Gen.bytes(0, 16));
      _check(
        'redaction',
        checkProperty<(Uint8List, Uint8List)>(
          _b(14003),
          PbtOptions(numTests: 400, seed: _b(14003)),
          (rng) => gen.sample(rng),
          (t) {
            String renderWith(int Function(int) fill) {
              final context = Uint8List.fromList(
                [for (var i = 0; i < t.$1.length; i++) fill(i)],
              );
              final block = _encodeBlock([(43, t.$2)]);
              final input = Uint8List.fromList(
                [context.length, ...context, ...block],
              );
              final request = decodeCertificateRequest(
                input,
                CertificateRequestLimits(
                  255,
                  ExtensionBlockLimits(65535, 64),
                ),
              );
              return '$request';
            }

            final a = renderWith((_) => 0x00);
            final b = renderWith((_) => 0xff);
            final c = renderWith((i) => (i * 37 + 11) & 0xff);
            return a == b &&
                b == c &&
                a.contains('[OPAQUE]') &&
                a.contains('context_length: ${t.$1.length}');
          },
        ),
      );
    });
  });
}
