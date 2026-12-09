library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded SHA-256 RSASSA-PSS signatures: compose the
// repository-owned RSA public operation with the fixed
// SHA-256, MGF1-SHA-256, 32-byte-salt EMSA-PSS validator.

export 'src/rsa_pss_sha256_signature.dart';
