library;

// SPDX-License-Identifier: Apache-2.0
//
// Allocation-free RFC 5280 subject key identifier decoding:
// validates the 2.5.29.14 extension identifier, requires the
// value to be one exact non-empty OCTET STRING under a
// caller-owned byte ceiling.

export 'src/subject_key_identifier.dart';
