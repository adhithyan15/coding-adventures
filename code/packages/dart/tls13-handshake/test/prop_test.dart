/// Property tests for `coding_adventures_tls13_handshake`,
/// using the in-lane `pbt` package: the encode/decode
/// agreement model and the decode check-order model. Fixed
/// seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

const List<int> _wireValues = [1, 2, 4, 5, 8, 11, 13, 15, 20, 24];

void main() {
  group('properties', () {
    test('encode decode agreement model', () {
      // (type index, body length, body fill, output extra,
      // policy max, policy allows type).
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(0), _b(9)),
          Gen.integer(_b(0), _b(6)),
          Gen.integer(_b(0), _b(255)),
        ),
        Gen.tuple3(
          Gen.integer(_b(0), _b(3)),
          Gen.integer(_b(0), _b(6)),
          Gen.integer(_b(0), _b(1)),
        ),
      );
      const bodyLengths = [0, 1, 2, 3, 15, 16, 17];
      const outputExtras = [-1, 0, 1, 8];
      const policyMaxes = [0, 2, 3, 15, 16, 17, 0xffffff];
      _check(
        'agreement',
        checkProperty<((BigInt, BigInt, BigInt), (BigInt, BigInt, BigInt))>(
          _b(15301),
          PbtOptions(numTests: 400, seed: _b(15301)),
          (rng) => gen.sample(rng),
          (t) {
            final type = Tls13HandshakeType.values[t.$1.$1.toInt()];
            final bodyLength = bodyLengths[t.$1.$2.toInt()];
            final fill = t.$1.$3.toInt();
            final outputLength = tls13HandshakeHeaderLength +
                bodyLength +
                outputExtras[t.$2.$1.toInt()];
            final policyMax = policyMaxes[t.$2.$2.toInt()];
            final allowsType = t.$2.$3.toInt() == 1;
            final policy = Tls13HandshakePolicy(
              allowsType ? [type] : _otherTypes(type),
              policyMax,
            );
            final body = Uint8List.fromList(
              List<int>.generate(bodyLength, (i) => (fill + i) & 0xff),
            );
            final output = Uint8List.fromList(
              List<int>.filled(outputLength, 0xa5),
            );
            try {
              final used = encodeTls13Handshake(policy, type, body, output);
              if (!allowsType || bodyLength > policyMax) {
                return false;
              }
              if (outputLength < tls13HandshakeHeaderLength + bodyLength) {
                return false;
              }
              if (used != tls13HandshakeHeaderLength + bodyLength) {
                return false;
              }
              // The exact prefix decodes back to the same type
              // and body; the tail (if any) is preserved.
              final (:message, :remainder) = decodeTls13HandshakePrefix(
                policy,
                output,
              );
              if (message.handshakeType != type ||
                  message.body.length != bodyLength) {
                return false;
              }
              for (var i = 0; i < bodyLength; i++) {
                if (message.body[i] != body[i]) {
                  return false;
                }
              }
              final expectedTail = outputLength - used;
              if (remainder.length != expectedTail) {
                return false;
              }
              for (var i = 0; i < expectedTail; i++) {
                if (remainder[i] != 0xa5) {
                  return false;
                }
              }
              return true;
            } on HandshakeError catch (error) {
              if (!allowsType) {
                return error.kind == HandshakeErrorKind.disallowedHandshakeType;
              }
              if (bodyLength > policyMax) {
                return error.kind == HandshakeErrorKind.bodyTooLong;
              }
              if (outputLength < tls13HandshakeHeaderLength + bodyLength) {
                return error.kind == HandshakeErrorKind.outputTooSmall;
              }
              return false;
            }
          },
        ),
      );
    });

    test('decode check order model', () {
      // (type byte, declared length, actual body, policy max,
      // policy allows type).
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(0), _b(255)),
          Gen.integer(_b(0), _b(5)),
          Gen.integer(_b(0), _b(5)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(4)),
          Gen.integer(_b(0), _b(1)),
        ),
      );
      const lengths = [0, 1, 2, 3, 4, 16];
      const policyMaxes = [0, 2, 3, 4, 16];
      _check(
        'check order',
        checkProperty<((BigInt, BigInt, BigInt), (BigInt, BigInt))>(
          _b(15302),
          PbtOptions(numTests: 400, seed: _b(15302)),
          (rng) => gen.sample(rng),
          (t) {
            final typeByte = t.$1.$1.toInt();
            final declared = lengths[t.$1.$2.toInt()];
            final actual = lengths[t.$1.$3.toInt()];
            final policyMax = policyMaxes[t.$2.$1.toInt()];
            final allowsType = t.$2.$2.toInt() == 1;
            final header = Uint8List.fromList([
              typeByte,
              (declared >> 16) & 0xff,
              (declared >> 8) & 0xff,
              declared & 0xff,
            ]);
            final input = Uint8List.fromList([
              ...header,
              ...List<int>.filled(actual, 0x5a),
            ]);
            final typeIndex = _wireValues.indexOf(typeByte);
            Tls13HandshakeType? knownType;
            if (typeIndex >= 0) {
              knownType = Tls13HandshakeType.values[typeIndex];
            }
            final policy = Tls13HandshakePolicy(
              knownType == null || !allowsType
                  ? _otherTypes(knownType ?? Tls13HandshakeType.finished)
                  : [knownType],
              policyMax,
            );
            try {
              final message = decodeTls13Handshake(policy, input);
              if (typeIndex < 0 || !allowsType) {
                return false;
              }
              if (declared > policyMax || actual < declared) {
                return false;
              }
              if (actual != declared) {
                return false;
              }
              return message.handshakeType == knownType &&
                  message.body.length == declared;
            } on HandshakeError catch (error) {
              if (typeIndex < 0) {
                return error.kind == HandshakeErrorKind.unknownHandshakeType;
              }
              if (!allowsType) {
                return error.kind == HandshakeErrorKind.disallowedHandshakeType;
              }
              if (declared > policyMax) {
                return error.kind == HandshakeErrorKind.bodyTooLong;
              }
              if (actual < declared) {
                return error.kind == HandshakeErrorKind.truncatedBody;
              }
              if (actual != declared) {
                return error.kind == HandshakeErrorKind.trailingData;
              }
              return false;
            }
          },
        ),
      );
    });
  });
}

List<Tls13HandshakeType> _otherTypes(Tls13HandshakeType type) {
  final others = List<Tls13HandshakeType>.from(Tls13HandshakeType.values)
    ..remove(type);
  return others;
}
