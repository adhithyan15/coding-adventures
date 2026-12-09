library;

// SPDX-License-Identifier: Apache-2.0
//
// Policy-bound TLS 1.3 RSA-PSS signature routing: match the
// CertificateVerify wire ID against an authorized scheme,
// then route the typed digest, key, signature, scratch, and
// limits to the fixed SHA-256, SHA-384, or SHA-512 verifier.

export 'src/tls13_rsa_pss_signature_routing.dart';
