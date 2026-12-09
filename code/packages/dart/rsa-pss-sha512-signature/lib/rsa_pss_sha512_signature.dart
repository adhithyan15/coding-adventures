library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded SHA-512 RSASSA-PSS signatures: compose the
// repository-owned RSA public operation with the fixed
// SHA-512, MGF1-SHA-512, 64-byte-salt EMSA-PSS validator.

export 'src/rsa_pss_sha512_signature.dart';
