/// Property tests for
/// `coding_adventures_tls13_extension_context_policy`, using
/// the in-lane `pbt` package: the placement oracle over an
/// independently coded table, and the offer-binding model.
/// Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _encodedBlock(List<int> types) {
  final bytes = <int>[0, 0];
  for (final type in types) {
    bytes.addAll([(type >> 8) & 0xff, type & 0xff, 0, 0]);
  }
  final payloadLength = types.length * 4;
  bytes[0] = (payloadLength >> 8) & 0xff;
  bytes[1] = payloadLength & 0xff;
  return Uint8List.fromList(bytes);
}

ExtensionBlock _decode(Uint8List encoded) => decodeExtensionBlock(
      encoded,
      ExtensionBlockLimits(0xffff, 64),
    );

// Independent oracle table, transcribed from the RFC 8446
// section 4.2 numbers (not copied from the lane): extension
// type to allowed context indices (CH SH EE CT CR NST HRR).
const Map<int, Set<int>> _oracleTable = {
  0: {0, 2},
  1: {0, 2},
  5: {0, 4, 3},
  10: {0, 2},
  13: {0, 4},
  14: {0, 2},
  15: {0, 2},
  16: {0, 2},
  18: {0, 4, 3},
  19: {0, 2},
  20: {0, 2},
  21: {0},
  51: {0, 1, 6},
  41: {0, 1},
  45: {0},
  42: {0, 2, 5},
  44: {0, 6},
  43: {0, 1, 6},
  47: {0, 4},
  48: {4},
  49: {0},
  50: {0, 4},
};

void main() {
  group('properties', () {
    test('placement oracle over types and contexts', () {
      // (extension type, context index). Types range over the
      // table neighborhood plus gaps and private values.
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(27)),
        Gen.integer(_b(0), _b(6)),
      );
      const types = [
        0, 1, 5, 10, 13, 14, 15, 16, 18, 19, 20, 21, 51, 41, 45, 42,
        // Gaps and private values (unrecognized by the table).
        2, 3, 4, 6, 22, 40, 46, 52, 100, 255, 256, 0xff01,
      ];
      final policy = ExtensionContextPolicy(standardTls13ExtensionRules);
      _check(
        'placement',
        checkProperty<(BigInt, BigInt)>(
          _b(15901),
          PbtOptions(numTests: 400, seed: _b(15901)),
          (rng) => gen.sample(rng),
          (t) {
            final type = types[t.$1.toInt()];
            final context = ExtensionContext.values[t.$2.toInt()];
            final expected = _oracleTable[type];
            // Drive placement through a singleton client block
            // for CH, else through a matching server context.
            if (context == ExtensionContext.clientHello) {
              try {
                policy.validateClientHello(_decode(_encodedBlock([type])));
                return expected != null && expected.contains(0);
              } on ExtensionContextPolicyError catch (error) {
                if (expected == null) {
                  return error ==
                      ExtensionContextPolicyError.unrecognizedExtension;
                }
                if (!expected.contains(0)) {
                  return error == ExtensionContextPolicyError.forbiddenContext;
                }
                return false;
              }
            }
            // Map the context to its server-side counterpart
            // (HRR uses the SH wire shape but its own context).
            final serverContext = switch (context) {
              ExtensionContext.serverHello =>
                ServerExtensionContext.serverHello,
              ExtensionContext.encryptedExtensions =>
                ServerExtensionContext.encryptedExtensions,
              ExtensionContext.certificate =>
                ServerExtensionContext.certificate,
              ExtensionContext.certificateRequest =>
                ServerExtensionContext.certificateRequest,
              ExtensionContext.newSessionTicket =>
                ServerExtensionContext.newSessionTicket,
              ExtensionContext.helloRetryRequest =>
                ServerExtensionContext.helloRetryRequest,
              ExtensionContext.clientHello => throw StateError('unreachable'),
            };
            try {
              policy.validateServerMessage(
                serverContext,
                _decode(_encodedBlock([type])),
                _decode(_encodedBlock([type])),
              );
              // Offered, so both placements decide (the offer
              // always runs under ClientHello).
              return expected != null &&
                  expected.contains(0) &&
                  expected.contains(context.index);
            } on ExtensionContextPolicyError catch (error) {
              if (expected == null) {
                // Unknown in BOTH the offer and the server
                // block; the offer check runs first.
                return error ==
                    ExtensionContextPolicyError.unrecognizedExtension;
              }
              // The offer validates CH here, so any other
              // failure is the server block's placement.
              return !expected.contains(context.index) &&
                  error == ExtensionContextPolicyError.forbiddenContext;
            }
          },
        ),
      );
    });

    test('offer binding model over small universes', () {
      // (server context, server types bits, offer types bits).
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(5)),
        Gen.integer(_b(0), _b(63)),
        Gen.integer(_b(0), _b(63)),
      );
      // Six representative types: EE-allowed, CH-only,
      // cookie, psk, and two gaps.
      const universe = [0, 21, 44, 41, 2, 100];
      final policy = ExtensionContextPolicy(standardTls13ExtensionRules);
      _check(
        'offer binding',
        checkProperty<(BigInt, BigInt, BigInt)>(
          _b(15902),
          PbtOptions(numTests: 400, seed: _b(15902)),
          (rng) => gen.sample(rng),
          (t) {
            final serverContext = ServerExtensionContext.values[t.$1.toInt()];
            List<int> bitsToTypes(BigInt bits) => [
                  for (var i = 0; i < universe.length; i++)
                    if ((bits.toInt() >> i) & 1 == 1) universe[i],
                ];
            final serverTypes = bitsToTypes(t.$2);
            final offerTypes = bitsToTypes(t.$3);
            ExtensionContextPolicyError? run() {
              try {
                policy.validateServerMessage(
                  serverContext,
                  _decode(_encodedBlock(serverTypes)),
                  _decode(_encodedBlock(offerTypes)),
                );
                return null;
              } on ExtensionContextPolicyError catch (error) {
                return error;
              }
            }

            final actual = run();
            // Independent model: offer placement, then server
            // placement, then offer binding with the HRR-cookie
            // exception.
            ExtensionContextPolicyError? modelOffer() {
              for (final type in offerTypes) {
                final allowed = _oracleTable[type];
                if (allowed == null) {
                  return ExtensionContextPolicyError.unrecognizedExtension;
                }
                if (!allowed.contains(0)) {
                  return ExtensionContextPolicyError.forbiddenContext;
                }
              }
              if (offerTypes.contains(41) && offerTypes.last != 41) {
                return ExtensionContextPolicyError.preSharedKeyNotLast;
              }
              return null;
            }

            final offerError = modelOffer();
            if (offerError != null) {
              return actual == offerError;
            }
            final placement = switch (serverContext) {
              ServerExtensionContext.serverHello => 1,
              ServerExtensionContext.encryptedExtensions => 2,
              ServerExtensionContext.helloRetryRequest => 6,
              ServerExtensionContext.certificate => 3,
              ServerExtensionContext.certificateRequest => 4,
              ServerExtensionContext.newSessionTicket => 5,
            };
            for (final type in serverTypes) {
              final allowed = _oracleTable[type];
              if (allowed == null) {
                return actual ==
                    ExtensionContextPolicyError.unrecognizedExtension;
              }
              if (!allowed.contains(placement)) {
                return actual == ExtensionContextPolicyError.forbiddenContext;
              }
            }
            final isResponse =
                serverContext != ServerExtensionContext.certificateRequest &&
                    serverContext != ServerExtensionContext.newSessionTicket;
            if (isResponse) {
              for (final type in serverTypes) {
                final isRetryCookie =
                    serverContext == ServerExtensionContext.helloRetryRequest &&
                        type == 44;
                if (!isRetryCookie && !offerTypes.contains(type)) {
                  return actual ==
                      ExtensionContextPolicyError.unsolicitedExtension;
                }
              }
            }
            return actual == null;
          },
        ),
      );
    });
  });
}
