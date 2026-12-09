// SPDX-License-Identifier: Apache-2.0
//
// Data-driven RFC 5280 distinguished-name comparison: ordered
// RDN sequences of unordered attribute sets with caller-owned
// value semantics. This library decodes nothing itself — both
// names arrive already decoded — and establishes no trust.

import 'dart:typed_data';

import 'package:coding_adventures_x509_name/x509_name.dart';

/// Compare two decoded distinguished names with caller-owned value semantics.
///
/// RDN sequence order is significant. Attribute order within each
/// RDN is not: every left attribute must find one still-unmatched
/// right attribute with the same canonical OID and a value
/// accepted by [valuesEqual]. The callback may therefore run more
/// than once for a left attribute when an RDN repeats an
/// attribute type. It must implement a stable equivalence
/// relation.
bool compareX509NamesBy(
  X509Name left,
  X509Name right,
  bool Function(X509AttributeTypeAndValue, X509AttributeTypeAndValue)
      valuesEqual,
) {
  if (left.rdnCount != right.rdnCount) {
    return false;
  }

  final leftRdns = left.rdns().toList(growable: false);
  final rightRdns = right.rdns().toList(growable: false);
  for (var rdnIndex = 0; rdnIndex < leftRdns.length; rdnIndex++) {
    final leftRdn = leftRdns[rdnIndex];
    final rightRdn = rightRdns[rdnIndex];
    if (leftRdn.length != rightRdn.length) {
      return false;
    }

    // One Name contains at most 64 attributes, so one 64-bit word
    // tracks every possible member of this RDN without
    // allocating from wire data. Bit 63 wraps negative on
    // overflow, which is harmless: only `&`, `|`, and `!= 0`
    // observe these words, and all three are exact under
    // two's-complement wraparound.
    var matchedRight = 0;
    final rightAttributes = rightRdn.iter().toList(growable: false);
    for (final leftAttribute in leftRdn.iter()) {
      var found = false;
      for (var rightIndex = 0;
          rightIndex < rightAttributes.length;
          rightIndex++) {
        final rightMask = 1 << rightIndex;
        final rightAttribute = rightAttributes[rightIndex];
        if (matchedRight & rightMask != 0 ||
            !_bytesEqual(leftAttribute.attributeType.encoded,
                rightAttribute.attributeType.encoded)) {
          continue;
        }
        if (valuesEqual(leftAttribute, rightAttribute)) {
          matchedRight |= rightMask;
          found = true;
          break;
        }
      }
      if (!found) {
        return false;
      }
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
