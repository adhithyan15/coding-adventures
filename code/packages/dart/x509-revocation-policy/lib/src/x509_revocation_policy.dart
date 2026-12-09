// SPDX-License-Identifier: Apache-2.0
//
// Fail-closed X.509 revocation-observation policy: one explicit
// caller-supplied status observation at one explicit validated
// time. This library authenticates no observation and reads no
// clock.

import 'package:coding_adventures_x509_time/x509_time.dart';

/// Caller-supplied certificate-status classification.
enum X509RevocationStatus {
  good,
  revoked,
  unknown,
}

/// One unauthenticated caller-supplied revocation observation.
///
/// This value is policy input, not proof that an OCSP responder
/// or CRL issuer produced or signed the status.
final class X509RevocationObservation {
  const X509RevocationObservation(
    this.status,
    this.thisUpdate,
    this.nextUpdate,
  );

  final X509RevocationStatus status;
  final X509Time? thisUpdate;
  final X509Time? nextUpdate;

  @override
  bool operator ==(Object other) =>
      other is X509RevocationObservation &&
      other.status == status &&
      other.thisUpdate == thisUpdate &&
      other.nextUpdate == nextUpdate;

  @override
  int get hashCode => Object.hash(status, thisUpdate, nextUpdate);

  /// Byte-exact with the reference's derived `Debug`, nesting
  /// the time lane's own `Debug` mirror.
  @override
  String toString() =>
      'X509RevocationObservation { status: ${_statusDebug(status)}, '
      'this_update: ${_optionalDebug(thisUpdate)}, '
      'next_update: ${_optionalDebug(nextUpdate)} }';

  static String _statusDebug(X509RevocationStatus status) => switch (status) {
        X509RevocationStatus.good => 'Good',
        X509RevocationStatus.revoked => 'Revoked',
        X509RevocationStatus.unknown => 'Unknown',
      };

  static String _optionalDebug(X509Time? time) =>
      time == null ? 'None' : 'Some($time)';
}

/// Stable payload-free revocation-policy failure categories.
sealed class X509RevocationPolicyErrorKind {
  const X509RevocationPolicyErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [X509RevocationPolicyError] rendering.
  String get _debug;
}

final class MissingObservation extends X509RevocationPolicyErrorKind {
  const MissingObservation();

  @override
  String get _debug => 'MissingObservation';

  @override
  bool operator ==(Object other) => other is MissingObservation;

  @override
  int get hashCode => 0;
}

final class PolicyRevoked extends X509RevocationPolicyErrorKind {
  const PolicyRevoked();

  @override
  String get _debug => 'Revoked';

  @override
  bool operator ==(Object other) => other is PolicyRevoked;

  @override
  int get hashCode => 1;
}

final class PolicyUnknown extends X509RevocationPolicyErrorKind {
  const PolicyUnknown();

  @override
  String get _debug => 'Unknown';

  @override
  bool operator ==(Object other) => other is PolicyUnknown;

  @override
  int get hashCode => 2;
}

final class MissingThisUpdate extends X509RevocationPolicyErrorKind {
  const MissingThisUpdate();

  @override
  String get _debug => 'MissingThisUpdate';

  @override
  bool operator ==(Object other) => other is MissingThisUpdate;

  @override
  int get hashCode => 3;
}

final class MissingNextUpdate extends X509RevocationPolicyErrorKind {
  const MissingNextUpdate();

  @override
  String get _debug => 'MissingNextUpdate';

  @override
  bool operator ==(Object other) => other is MissingNextUpdate;

  @override
  int get hashCode => 4;
}

final class InvertedUpdateRange extends X509RevocationPolicyErrorKind {
  const InvertedUpdateRange();

  @override
  String get _debug => 'InvertedUpdateRange';

  @override
  bool operator ==(Object other) => other is InvertedUpdateRange;

  @override
  int get hashCode => 5;
}

final class FutureThisUpdate extends X509RevocationPolicyErrorKind {
  const FutureThisUpdate();

  @override
  String get _debug => 'FutureThisUpdate';

  @override
  bool operator ==(Object other) => other is FutureThisUpdate;

  @override
  int get hashCode => 6;
}

final class StaleNextUpdate extends X509RevocationPolicyErrorKind {
  const StaleNextUpdate();

  @override
  String get _debug => 'StaleNextUpdate';

  @override
  bool operator ==(Object other) => other is StaleNextUpdate;

  @override
  int get hashCode => 7;
}

/// One payload-free revocation-policy failure.
final class X509RevocationPolicyError implements Exception {
  const X509RevocationPolicyError(this.kind);

  final X509RevocationPolicyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is X509RevocationPolicyError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind).
  @override
  String toString() => 'X.509 revocation policy error ${kind._debug}';
}

/// Non-copyable evidence that one observation passed only this policy gate.
///
/// This result retains the exact caller-owned observation and
/// explicit time. It does not authenticate the status, bind it
/// to a certificate or path, or grant trust, TLS, HTTP, OAuth
/// transport, or network authority.
final class X509RevocationPolicyAcceptance {
  const X509RevocationPolicyAcceptance._({
    required this.observation,
    required this.observationTime,
  });

  final X509RevocationObservation observation;
  final X509Time observationTime;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'X509RevocationPolicyAcceptance';
}

/// Evaluate one observation with strict closed-interval freshness.
///
/// Failure order is stable: presence, status, endpoint
/// presence, interval ordering, then the explicit observation
/// time. `thisUpdate` and `nextUpdate` are inclusive. No
/// tolerance or unbounded-freshness mode exists.
X509RevocationPolicyAcceptance evaluateX509RevocationObservation(
  X509RevocationObservation? observation,
  X509Time observationTime,
) {
  if (observation == null) {
    throw const X509RevocationPolicyError(MissingObservation());
  }
  switch (observation.status) {
    case X509RevocationStatus.good:
      break;
    case X509RevocationStatus.revoked:
      throw const X509RevocationPolicyError(PolicyRevoked());
    case X509RevocationStatus.unknown:
      throw const X509RevocationPolicyError(PolicyUnknown());
  }

  final thisUpdate = observation.thisUpdate;
  if (thisUpdate == null) {
    throw const X509RevocationPolicyError(MissingThisUpdate());
  }
  final nextUpdate = observation.nextUpdate;
  if (nextUpdate == null) {
    throw const X509RevocationPolicyError(MissingNextUpdate());
  }

  if (nextUpdate.compareFields(thisUpdate) < 0) {
    throw const X509RevocationPolicyError(InvertedUpdateRange());
  }
  if (observationTime.compareFields(thisUpdate) < 0) {
    throw const X509RevocationPolicyError(FutureThisUpdate());
  }
  if (observationTime.compareFields(nextUpdate) > 0) {
    throw const X509RevocationPolicyError(StaleNextUpdate());
  }

  return X509RevocationPolicyAcceptance._(
    observation: observation,
    observationTime: observationTime,
  );
}
