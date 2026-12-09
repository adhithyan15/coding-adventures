library;

// SPDX-License-Identifier: Apache-2.0
//
// Exact TLS 1.3 `CertificateVerify` signed-input framing:
// the role context, 64 space bytes, one zero byte, and the
// handshake transcript hash, written into caller memory.

export 'src/tls13_certificate_verify_input.dart';
