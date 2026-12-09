/// Property tests for
/// `coding_adventures_tls13_no_psk_server_flight`, using the
/// in-lane `pbt` package: the exhaustive single-step table
/// and the metamorphic sequence laws. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:coding_adventures_tls13_no_psk_server_flight/tls13_no_psk_server_flight.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

/// Canonical prefixes reaching each non-initial state, in
/// [ServerFlightState] order (skipping the initial state,
/// whose prefix is empty).
List<List<Tls13HandshakeType>> _prefixes() => [
      [],
      [Tls13HandshakeType.encryptedExtensions],
      [
        Tls13HandshakeType.encryptedExtensions,
        Tls13HandshakeType.certificateRequest,
      ],
      [
        Tls13HandshakeType.encryptedExtensions,
        Tls13HandshakeType.certificate,
      ],
      [
        Tls13HandshakeType.encryptedExtensions,
        Tls13HandshakeType.certificate,
        Tls13HandshakeType.certificateVerify,
      ],
      [
        Tls13HandshakeType.encryptedExtensions,
        Tls13HandshakeType.certificate,
        Tls13HandshakeType.certificateVerify,
        Tls13HandshakeType.finished,
      ],
    ];

/// Independent transition table: ((state, received)) to
/// expected next state, or null for the error the reference
/// reports from that state.
Map<(ServerFlightState, Tls13HandshakeType), ServerFlightState?> _table() {
  final table = <(ServerFlightState, Tls13HandshakeType), ServerFlightState?>{};
  for (final state in ServerFlightState.values) {
    for (final received in Tls13HandshakeType.values) {
      table[(state, received)] = null;
    }
  }
  table[(
    ServerFlightState.expectEncryptedExtensions,
    Tls13HandshakeType.encryptedExtensions
  )] = ServerFlightState.expectCertificateRequestOrCertificate;
  table[(
    ServerFlightState.expectCertificateRequestOrCertificate,
    Tls13HandshakeType.certificateRequest
  )] = ServerFlightState.expectCertificate;
  table[(
    ServerFlightState.expectCertificateRequestOrCertificate,
    Tls13HandshakeType.certificate
  )] = ServerFlightState.expectCertificateVerify;
  table[(ServerFlightState.expectCertificate, Tls13HandshakeType.certificate)] =
      ServerFlightState.expectCertificateVerify;
  table[(
    ServerFlightState.expectCertificateVerify,
    Tls13HandshakeType.certificateVerify
  )] = ServerFlightState.expectFinished;
  table[(ServerFlightState.expectFinished, Tls13HandshakeType.finished)] =
      ServerFlightState.complete;
  return table;
}

void main() {
  group('properties', () {
    test('exhaustive single step model', () {
      // (state index, received type index).
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(5)),
        Gen.integer(_b(0), _b(9)),
      );
      final table = _table();
      _check(
        'single step',
        checkProperty<(BigInt, BigInt)>(
          _b(15401),
          PbtOptions(numTests: 400, seed: _b(15401)),
          (rng) => gen.sample(rng),
          (t) {
            final state = ServerFlightState.values[t.$1.toInt()];
            final received = Tls13HandshakeType.values[t.$2.toInt()];
            final flight = NoPskServerFlight();
            for (final step in _prefixes()[t.$1.toInt()]) {
              flight.accept(step);
            }
            final expected = table[(state, received)];
            try {
              final next = flight.accept(received);
              return next == expected;
            } on ServerFlightError catch (error) {
              if (expected != null) {
                return false;
              }
              return error.kind ==
                  (state == ServerFlightState.complete
                      ? ServerFlightErrorKind.alreadyComplete
                      : ServerFlightErrorKind.unexpectedMessage);
            }
          },
        ),
      );
    });

    test('metamorphic sequence laws', () {
      // Five received-type indices forming one sequence.
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(0), _b(9)),
          Gen.integer(_b(0), _b(9)),
          Gen.integer(_b(0), _b(9)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(9)),
          Gen.integer(_b(0), _b(9)),
        ),
      );
      _check(
        'sequence laws',
        checkProperty<((BigInt, BigInt, BigInt), (BigInt, BigInt))>(
          _b(15402),
          PbtOptions(numTests: 400, seed: _b(15402)),
          (rng) => gen.sample(rng),
          (t) {
            final sequence = [
              Tls13HandshakeType.values[t.$1.$1.toInt()],
              Tls13HandshakeType.values[t.$1.$2.toInt()],
              Tls13HandshakeType.values[t.$1.$3.toInt()],
              Tls13HandshakeType.values[t.$2.$1.toInt()],
              Tls13HandshakeType.values[t.$2.$2.toInt()],
            ];
            final flight = NoPskServerFlight();
            var flagSeen = false;
            for (final received in sequence) {
              final stateBefore = flight.state;
              final flagBefore = flight.clientAuthenticationRequested;
              if (flagBefore) {
                flagSeen = true;
              }
              try {
                flight.accept(received);
              } on ServerFlightError catch (error) {
                // Errors freeze the flight: the same input
                // errors identically, and completion is terminal.
                if (flight.state != stateBefore ||
                    flight.clientAuthenticationRequested != flagBefore) {
                  return false;
                }
                try {
                  flight.accept(received);
                  return false;
                } on ServerFlightError catch (repeat) {
                  if (repeat.kind != error.kind) {
                    return false;
                  }
                }
                if (stateBefore == ServerFlightState.complete &&
                    error.kind != ServerFlightErrorKind.alreadyComplete) {
                  return false;
                }
              }
              // The flag never clears once set.
              if (flagSeen && !flight.clientAuthenticationRequested) {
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
