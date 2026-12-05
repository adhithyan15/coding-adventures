/// Core AST, record, verdict, and closed failure-vocabulary types for TF01e.
///
/// Every testing tool in the verification stack sits above this module, so
/// the types here are intentionally minimal, immutable, and free of any OS
/// or third-party dependencies.
library;

import 'dart:typed_data';

// ─── TFV Typed Value AST (TF01 §2.2) ─────────────────────────────────────────
//
// TFV v1 transports typed values across every host language using eight
// self-describing prefix forms:
//
//   N        → TfvNull   (null)
//   T / F    → TfvBool   (true / false)
//   I<int>   → TfvInt    (arbitrary-precision integer, up to 1,000 digits)
//   D<16hex> → TfvF64    (exact 64-bit IEEE-754 bit pattern)
//   X<hex>   → TfvBytes  (raw byte sequence, distinct from text)
//   S<hex>   → TfvText   (UTF-8 string)
//   L<n> ... → TfvList   (ordered sequence of n values)
//   M<n> ... → TfvMap    (ordered list of n (key, value) pairs; unique keys)

/// Discriminated union of all eight TFV v1 value kinds.
sealed class TfvValue {
  const TfvValue();
}

/// The null value (`N`).
final class TfvNull extends TfvValue {
  /// Creates a TFV null value.
  const TfvNull();

  @override
  String toString() => 'TfvNull()';
}

/// A boolean value (`T` or `F`).
final class TfvBool extends TfvValue {
  /// The boolean payload.
  final bool value;

  /// Creates a TFV boolean value.
  const TfvBool(this.value);

  @override
  String toString() => 'TfvBool($value)';
}

/// An arbitrary-precision integer value (`I<int>`), up to 1,000 decimal digits.
///
/// Stored as a Dart [BigInt] so integers beyond 64 bits (and up to 1,000
/// digits) remain exact on both the Dart VM and compiled JavaScript.
final class TfvInt extends TfvValue {
  /// The exact integer value.
  final BigInt value;

  /// Creates a TFV integer value.
  const TfvInt(this.value);

  @override
  String toString() => 'TfvInt($value)';
}

/// An IEEE-754 64-bit float stored by its raw unsigned 64-bit pattern (`D<16hex>`).
///
/// Storing raw bits rather than a Dart `double` preserves `-0.0` distinct from
/// `+0.0` and keeps every NaN payload intact until `canonicalF64` folds NaNs
/// during equality checks.
final class TfvF64 extends TfvValue {
  /// Unsigned 64-bit IEEE-754 bit pattern (`0 <= bits < 2^64`).
  final BigInt bits;

  /// Creates a TFV float64 value from its raw 64-bit pattern.
  const TfvF64(this.bits);

  @override
  String toString() => 'TfvF64(0x${bits.toRadixString(16).padLeft(16, '0')})';
}

/// A raw byte string (`X<hex>`). Never compares equal to [TfvText].
final class TfvBytes extends TfvValue {
  /// The byte sequence.
  final Uint8List value;

  /// Creates a TFV byte-string value.
  const TfvBytes(this.value);

  @override
  String toString() => 'TfvBytes(len=${value.length})';
}

/// A UTF-8 text string (`S<hex>`). Never compares equal to [TfvBytes].
final class TfvText extends TfvValue {
  /// The Unicode string.
  final String value;

  /// Creates a TFV text value.
  const TfvText(this.value);

  @override
  String toString() => 'TfvText($value)';
}

/// An ordered list of [TfvValue] items (`L<n> ...`).
final class TfvList extends TfvValue {
  /// The ordered elements.
  final List<TfvValue> items;

  /// Creates a TFV list value.
  const TfvList(this.items);

  @override
  String toString() => 'TfvList(len=${items.length})';
}

/// An ordered collection of `(key, value)` pairs (`M<n> ...`).
///
/// Keys can be any [TfvValue] (not only text), and no two keys in a parsed
/// map may be deep-equal. Entry order is preserved by the parser and ignored
/// during `deepEqual`.
final class TfvMap extends TfvValue {
  /// The map entries in wire order.
  final List<(TfvValue, TfvValue)> entries;

  /// Creates a TFV map value.
  const TfvMap(this.entries);

  @override
  String toString() => 'TfvMap(len=${entries.length})';
}

/// One parsed TFV record: a unique [id] and an insertion-ordered map of [fields].
final class TfvRecord {
  /// Record identifier matching `[A-Za-z0-9._/-]+`.
  final String id;

  /// Named fields in wire order (`[a-z][a-z0-9_]*` keys).
  final Map<String, TfvValue> fields;

  /// Creates a parsed TFV record.
  const TfvRecord(this.id, this.fields);
}

// ─── Verdicts & Closed 15-ID Failure Vocabulary (TF01 §3, §5.3) ─────────────
//
// Failure IDs form a closed protocol vocabulary across L0 (bootstrap core),
// L2 (property engine), and L3 (fuzz engine). Grouping failures by stable ID
// lets supervisors distinguish assertion mismatches from panics or malformed
// corpora without ever copying arbitrary inputs into public CI logs.

/// Failure ID when `deepEqual` detects a structural or bitwise mismatch.
const String fidNotDeepEqual = 'not-deep-equal';

/// Failure ID when `errorIs` expected an error ID but none was raised.
const String fidNoError = 'no-error';

/// Failure ID when `errorIs` saw a different error ID than expected.
const String fidWrongError = 'wrong-error';

/// Failure ID when an uncaught exception or error escaped a test body.
const String fidPanic = 'panic';

/// Failure ID when a self-corpus check disagrees with its expected verdict.
const String fidCorpusMismatch = 'corpus-mismatch';

/// Failure ID when a self-corpus record lacks required fields or has wrong types.
const String fidCorpusMalformed = 'corpus-malformed';

/// Failure ID when a VER05 property test finds a falsifying counterexample.
const String fidPropertyCounterexample = 'property-counterexample';

/// Failure ID when a VER05 property filter exhausts its retry budget.
const String fidPropertyExhausted = 'property-exhausted';

/// Failure ID when a VER05 property evaluation exceeds its step budget.
const String fidPropertyTimeout = 'property-timeout';

/// Failure ID when an uncaught exception escapes a VER05 property callback.
const String fidPropertyPanic = 'property-panic';

/// Failure ID when a VER06 fuzz target triggers a crash.
const String fidFuzzCrash = 'fuzz-crash';

/// Failure ID when a VER06 fuzz target exceeds its execution budget.
const String fidFuzzTimeout = 'fuzz-timeout';

/// Failure ID when a VER06 fuzz target triggers an out-of-memory failure.
const String fidFuzzOom = 'fuzz-oom';

/// Failure ID when a VER06 fuzz target detects a memory or resource leak.
const String fidFuzzLeak = 'fuzz-leak';

/// Failure ID when an uncaught exception escapes the VER06 fuzz harness.
const String fidFuzzPanic = 'fuzz-panic';

/// Complete 15-ID closed TF01 §5.3 failure vocabulary.
const List<String> allRegisteredFailureIds = [
  fidNotDeepEqual,
  fidNoError,
  fidWrongError,
  fidPanic,
  fidCorpusMismatch,
  fidCorpusMalformed,
  fidPropertyCounterexample,
  fidPropertyExhausted,
  fidPropertyTimeout,
  fidPropertyPanic,
  fidFuzzCrash,
  fidFuzzTimeout,
  fidFuzzOom,
  fidFuzzLeak,
  fidFuzzPanic,
];

const Set<String> _registeredFailureIdSet = {
  fidNotDeepEqual,
  fidNoError,
  fidWrongError,
  fidPanic,
  fidCorpusMismatch,
  fidCorpusMalformed,
  fidPropertyCounterexample,
  fidPropertyExhausted,
  fidPropertyTimeout,
  fidPropertyPanic,
  fidFuzzCrash,
  fidFuzzTimeout,
  fidFuzzOom,
  fidFuzzLeak,
  fidFuzzPanic,
};

/// Returns `true` iff [id] is a member of the closed 15-ID failure vocabulary.
///
/// The comparison is exact (case-sensitive, no trimming, no Unicode folding).
bool isRegisteredFailureId(String id) => _registeredFailureIdSet.contains(id);

/// The outcome of a single test or assertion check: [Pass] or [Fail].
sealed class Verdict {
  const Verdict();
}

/// The check succeeded.
final class Pass extends Verdict {
  /// Creates a passing verdict.
  const Pass();

  @override
  bool operator ==(Object other) => other is Pass;

  @override
  int get hashCode => (Pass).hashCode;

  @override
  String toString() => 'Pass()';
}

/// The check failed with a registered [failureId] and human-readable [message].
final class Fail extends Verdict {
  /// Stable failure identifier from [allRegisteredFailureIds].
  final String failureId;

  /// Diagnostic detail formatted for TAP YAML output.
  final String message;

  /// Creates a failing verdict.
  const Fail(this.failureId, this.message);

  @override
  bool operator ==(Object other) =>
      other is Fail && other.failureId == failureId && other.message == message;

  @override
  int get hashCode => Object.hash(failureId, message);

  @override
  String toString() => 'Fail($failureId, $message)';
}
