library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded SHA-384 RSASSA-PSS signatures: compose the
// repository-owned RSA public operation with the fixed
// SHA-384, MGF1-SHA-384, 48-byte-salt EMSA-PSS validator.

export 'src/rsa_pss_sha384_signature.dart';
