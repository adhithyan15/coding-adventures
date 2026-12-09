// SPDX-License-Identifier: Apache-2.0
//
// Data-driven X.509 Name attribute-value policy: validated
// attribute-type OIDs bound to repository-owned comparison
// rules. This removes executable value callbacks from later
// certificate-link callers without embedding an attribute
// registry or claiming complete RFC 5280 Name equality.

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_directory_string/x509_directory_string.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:coding_adventures_x509_name_comparison/x509_name_comparison.dart';

/// Maximum number of attribute-type rules in one policy.
const int maxX509NameValuePolicyEntries = 64;

/// One repository-owned value-comparison rule selected by policy data.
enum X509NameValueComparisonRule {
  /// Require the complete canonical DER elements to be byte-for-byte equal.
  exactDer,

  /// Decode both values as DirectoryString and compare exact Unicode scalars.
  directoryStringScalar,
}

/// One caller-supplied attribute-type rule.
final class X509NameValuePolicyEntry {
  /// Copy the caller-supplied arcs into immutable policy data.
  ///
  /// Validation happens in [X509NameValuePolicy.new]; this
  /// constructor accepts any arcs, mirroring the reference's
  /// validation-free `new`.
  factory X509NameValuePolicyEntry(
    List<BigInt> attributeType,
    X509NameValueComparisonRule rule,
  ) =>
      X509NameValuePolicyEntry._(
        List.unmodifiable(attributeType),
        rule,
      );

  const X509NameValuePolicyEntry._(this.attributeType, this.rule);

  final List<BigInt> attributeType;
  final X509NameValueComparisonRule rule;

  @override
  bool operator ==(Object other) =>
      other is X509NameValuePolicyEntry &&
      other.rule == rule &&
      _arcsEqual(other.attributeType, attributeType);

  @override
  int get hashCode => Object.hash(Object.hashAll(attributeType), rule);

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() =>
      'X509NameValuePolicyEntry { attribute_type: [${attributeType.join(', ')}], '
      'rule: ${_ruleDebug(rule)} }';

  static String _ruleDebug(X509NameValueComparisonRule rule) => switch (rule) {
        X509NameValueComparisonRule.exactDer => 'ExactDer',
        X509NameValueComparisonRule.directoryStringScalar =>
          'DirectoryStringScalar',
      };
}

/// Stable policy-definition failures. No category retains OID arcs.
sealed class X509NameValuePolicyDefinitionErrorKind {
  const X509NameValuePolicyDefinitionErrorKind();
}

final class TooManyEntries extends X509NameValuePolicyDefinitionErrorKind {
  const TooManyEntries();

  @override
  bool operator ==(Object other) => other is TooManyEntries;

  @override
  int get hashCode => 0;
}

final class InvalidAttributeType
    extends X509NameValuePolicyDefinitionErrorKind {
  const InvalidAttributeType();

  @override
  bool operator ==(Object other) => other is InvalidAttributeType;

  @override
  int get hashCode => 1;
}

final class DuplicateAttributeType
    extends X509NameValuePolicyDefinitionErrorKind {
  const DuplicateAttributeType();

  @override
  bool operator ==(Object other) => other is DuplicateAttributeType;

  @override
  int get hashCode => 2;
}

String _definitionDebug(X509NameValuePolicyDefinitionErrorKind kind) =>
    switch (kind) {
      TooManyEntries() => 'TooManyEntries',
      InvalidAttributeType() => 'InvalidAttributeType',
      DuplicateAttributeType() => 'DuplicateAttributeType',
    };

/// A payload-free invalid-policy error.
final class X509NameValuePolicyDefinitionError implements Exception {
  const X509NameValuePolicyDefinitionError(this.kind);

  final X509NameValuePolicyDefinitionErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is X509NameValuePolicyDefinitionError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind).
  @override
  String toString() =>
      'X.509 Name value policy definition error ${_definitionDebug(kind)}';
}

/// Stable comparison failures. No category retains certificate or OID data.
sealed class X509NameValueComparisonErrorKind {
  const X509NameValueComparisonErrorKind();
}

final class UnconfiguredAttributeType extends X509NameValueComparisonErrorKind {
  const UnconfiguredAttributeType();

  @override
  bool operator ==(Object other) => other is UnconfiguredAttributeType;

  @override
  int get hashCode => 0;
}

final class InvalidDirectoryString extends X509NameValueComparisonErrorKind {
  const InvalidDirectoryString();

  @override
  bool operator ==(Object other) => other is InvalidDirectoryString;

  @override
  int get hashCode => 1;
}

final class ComparisonUnsupportedTeletexString
    extends X509NameValueComparisonErrorKind {
  const ComparisonUnsupportedTeletexString();

  @override
  bool operator ==(Object other) => other is ComparisonUnsupportedTeletexString;

  @override
  int get hashCode => 2;
}

String _comparisonDebug(X509NameValueComparisonErrorKind kind) =>
    switch (kind) {
      UnconfiguredAttributeType() => 'UnconfiguredAttributeType',
      InvalidDirectoryString() => 'InvalidDirectoryString',
      ComparisonUnsupportedTeletexString() => 'UnsupportedTeletexString',
    };

/// A payload-free fail-closed comparison error.
final class X509NameValueComparisonError implements Exception {
  const X509NameValueComparisonError(this.kind);

  final X509NameValueComparisonErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is X509NameValueComparisonError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (see
  /// [X509NameValuePolicyDefinitionError.toString] for the
  /// `Display`-over-`Debug` convention).
  @override
  String toString() =>
      'X.509 Name value comparison error ${_comparisonDebug(kind)}';
}

/// One validated, bounded caller-supplied attribute-value policy.
///
/// An empty policy is valid and rejects every non-empty Name as
/// unconfigured.
final class X509NameValuePolicy {
  factory X509NameValuePolicy(List<X509NameValuePolicyEntry> entries) {
    if (entries.length > maxX509NameValuePolicyEntries) {
      throw const X509NameValuePolicyDefinitionError(TooManyEntries());
    }
    for (var index = 0; index < entries.length; index++) {
      if (!_validOidArcs(entries[index].attributeType)) {
        throw const X509NameValuePolicyDefinitionError(InvalidAttributeType());
      }
      for (var earlier = 0; earlier < index; earlier++) {
        if (_arcsEqual(
            entries[earlier].attributeType, entries[index].attributeType)) {
          throw const X509NameValuePolicyDefinitionError(
              DuplicateAttributeType());
        }
      }
    }
    return X509NameValuePolicy._(List.unmodifiable(entries));
  }

  const X509NameValuePolicy._(this.entries);

  final List<X509NameValuePolicyEntry> entries;

  /// Compare two already decoded Names under this exact policy.
  ///
  /// Every attribute in both Names is preflighted before
  /// structural matching. Missing rules fail closed. For
  /// attributes configured with
  /// [X509NameValueComparisonRule.directoryStringScalar],
  /// malformed DirectoryString values and unsupported
  /// TeletexString values also fail closed even when another
  /// structural mismatch would otherwise avoid the value
  /// callback. [X509NameValueComparisonRule.exactDer]
  /// intentionally treats the complete canonical value element
  /// as opaque policy data.
  bool compareNames(X509Name left, X509Name right) {
    _preflightName(left);
    _preflightName(right);
    // No failure capture around the callback: preflight already
    // validated every attribute of both Names (rules exist,
    // DirectoryString values decode, no Teletex), and every
    // compare-time operation below is a pure deterministic
    // function of those same bytes — so it cannot fail here, in
    // the Rust reference either, whose capture only ever holds
    // `None`.
    return compareX509NamesBy(left, right, _compareValues);
  }

  void _preflightName(X509Name name) {
    for (final rdn in name.rdns()) {
      for (final attribute in rdn.iter()) {
        final rule = _ruleFor(attribute.attributeType);
        if (rule == X509NameValueComparisonRule.directoryStringScalar) {
          late final X509DirectoryString value;
          try {
            value = decodeX509DirectoryString(attribute.value);
          } on X509DirectoryStringError {
            throw const X509NameValueComparisonError(InvalidDirectoryString());
          }
          if (value.unicodeScalars() == null) {
            throw const X509NameValueComparisonError(
                ComparisonUnsupportedTeletexString());
          }
        }
      }
    }
  }

  bool _compareValues(
      X509AttributeTypeAndValue left, X509AttributeTypeAndValue right) {
    switch (_ruleFor(left.attributeType)) {
      case X509NameValueComparisonRule.exactDer:
        return _bytesEqual(left.value.encoded, right.value.encoded);
      case X509NameValueComparisonRule.directoryStringScalar:
        // Bare dependency calls: preflight decoded these exact
        // elements successfully, so neither call can fail here.
        final leftString = decodeX509DirectoryString(left.value);
        final rightString = decodeX509DirectoryString(right.value);
        return compareX509DirectoryStringsByScalar(leftString, rightString);
    }
  }

  X509NameValueComparisonRule _ruleFor(ObjectIdentifier attributeType) {
    for (final entry in entries) {
      if (_arcsEqual(attributeType.arcs, entry.attributeType)) {
        return entry.rule;
      }
    }
    throw const X509NameValueComparisonError(UnconfiguredAttributeType());
  }

  @override
  bool operator ==(Object other) =>
      other is X509NameValuePolicy &&
      other.entries.length == entries.length &&
      _entriesEqual(other.entries, entries);

  @override
  int get hashCode => Object.hashAll(entries);

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() => 'X509NameValuePolicy { entries: $entries }';
}

bool _validOidArcs(List<BigInt> arcs) {
  if (arcs.length < 2) {
    return false;
  }
  for (final arc in arcs) {
    // The reference's `u64` domain excludes negatives by type;
    // Dart carries arcs as BigInt, so they are rejected here.
    if (arc.isNegative) {
      return false;
    }
  }
  if (arcs[0] > BigInt.from(2)) {
    return false;
  }
  return arcs[0] == BigInt.from(2) || arcs[1] < BigInt.from(40);
}

bool _arcsEqual(List<BigInt> a, List<BigInt> b) {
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

bool _entriesEqual(
    List<X509NameValuePolicyEntry> a, List<X509NameValuePolicyEntry> b) {
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

bool _bytesEqual(Uint8List a, Uint8List b) {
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
