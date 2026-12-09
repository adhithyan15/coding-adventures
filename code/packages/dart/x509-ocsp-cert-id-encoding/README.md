# coding_adventures_x509_ocsp_cert_id_encoding

A Dart port of the `x509-ocsp-cert-id-encoding` Rust crate:
allocation-free RFC 6960 OCSP `CertID` encoding. It validates
exact caller-owned algorithm and serial-number DER, then
frames those bytes with caller-owned issuer hashes as one
`CertID`.

```dart
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_ocsp_cert_id_encoding/x509_ocsp_cert_id_encoding.dart';

final fields = validateX509OcspCertIdFields(
  algorithmDer,
  nameHash,
  keyHash,
  serialDer,
  Asn1Limits(),
);
final output = Uint8List(fields.encodedLen);
final encoded = encodeX509OcspCertId(fields, output);
```

Refusals throw an `X509OcspCertIdEncodingError` retaining no
caller bytes. Output shorter than `encodedLen` refuses
without touching the buffer.
