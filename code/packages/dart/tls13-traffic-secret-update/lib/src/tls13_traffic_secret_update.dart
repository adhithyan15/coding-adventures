// SPDX-License-Identifier: Apache-2.0
//
// Fixed-memory TLS 1.3 traffic-secret update derivation.
//
// RFC 8446 section 7.2 advances an application traffic secret
// with exactly this operation:
///
/// ```text
/// application_traffic_secret_N+1 =
///     HKDF-Expand-Label(application_traffic_secret_N,
///                       "traffic upd", "", Hash.length)
/// ```
///
/// This library fixes the label and empty context inside one
// small composition boundary. The current secret's [HkdfPrk]
// also fixes SHA-256 or SHA-384 and therefore the only
// accepted caller-owned output length. It does not decide
// when an update is authorized or install the result into
// record state.

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';

/// The RFC 8446 section 7.2 label, kept private so callers
/// cannot reinterpret the update operation.
final Uint8List _trafficUpdateLabel =
    Uint8List.fromList('traffic upd'.codeUnits);

/// RFC 8446 fixes the update context to an empty byte string.
final Uint8List _emptyContext = Uint8List(0);

/// Stable, secret-free failures for one traffic-secret update.
///
/// The rendering carries the reference `Display` text (Dart
/// has a single rendering channel).
sealed class TrafficSecretUpdateError implements Exception {
  const TrafficSecretUpdateError();
}

/// Caller-owned output was not exactly the selected hash's
/// output length.
final class UpdateOutputLengthMismatch extends TrafficSecretUpdateError {
  const UpdateOutputLengthMismatch();

  @override
  bool operator ==(Object other) => other is UpdateOutputLengthMismatch;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'TLS 1.3 updated traffic-secret output must match '
      'the selected hash length';
}

/// The fixed-memory expansion failed.
final class UpdateDerivationError extends TrafficSecretUpdateError {
  const UpdateDerivationError(this.error);

  /// The wrapped expansion failure.
  final HkdfExpandLabelError error;

  @override
  bool operator ==(Object other) =>
      other is UpdateDerivationError && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String toString() => 'TLS 1.3 traffic-secret update failed: $error';
}

/// Derive the traffic secret immediately following
/// `currentSecret`.
///
/// The hash algorithm and exact output length travel together
/// in `currentSecret`. This function rejects a shorter or
/// longer output before changing it, then invokes
/// fixed-memory `HKDF-Expand-Label` with the protocol-fixed
/// `"traffic upd"` label and empty context. The current
/// secret is borrowed and remains unchanged. Successful
/// secret bytes stay in caller-owned output storage.
///
/// Callers should place `output` in wipe-on-drop storage,
/// import the successful exact bytes into a fresh [HkdfPrk],
/// and atomically install that owner with fresh record
/// sequence state. This function deliberately performs none
/// of those state transitions.
void deriveNextTrafficSecret(HkdfPrk currentSecret, Uint8List output) {
  if (output.length != currentSecret.algorithm.hashLen) {
    throw const UpdateOutputLengthMismatch();
  }

  // The expansion cannot fail here: the label and context are
  // fixed valid framing, and the output length is gated to
  // exactly Hash.length (nonzero, u16-representable, and far
  // below 255 blocks), so no `Derivation` translation is
  // reachable. The variant still exists for the composed
  // error contract.
  hkdfExpandLabelFixed(
    currentSecret,
    _trafficUpdateLabel,
    _emptyContext,
    output,
  );
}
