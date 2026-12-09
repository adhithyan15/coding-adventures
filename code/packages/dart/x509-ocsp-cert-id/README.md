# coding_adventures_x509_ocsp_cert_id

A Dart port of the `x509-ocsp-cert-id` Rust crate: RFC 6960
OCSP certificate identifiers.

The package decodes one exact `CertID` SEQUENCE — hash
algorithm, issuer-name hash, issuer-key hash, and serial
number — borrowing every value from the caller input. Hash
lengths stay uninterpreted; the serial number follows the
strict RFC 5280 primitive. Failures are redacted to a stable
category plus a byte offset.

```dart
import 'package:coding_adventures_x509_ocsp_cert_id/x509_ocsp_cert_id.dart';

final decoder = Asn1Decoder();
final value = decodeX509OcspCertId(
  decoder,
  decoder.decodeExact(encoded),
);
final serial = value.serialNumber;
```

Bound failures throw a redacted `X509OcspCertIdError`.
