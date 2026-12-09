library;

// SPDX-License-Identifier: Apache-2.0
//
// Bound TLS 1.3 RSA-PSS `CertificateVerify`: hash one exact
// framed signed input under the authorized scheme, then
// verify the decoded signature against only that retained
// hash evidence.

export 'src/tls13_rsa_pss_certificate_verify.dart';
