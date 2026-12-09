# coding_adventures_x509_ocsp_request

A Dart port of the `x509-ocsp-request` Rust crate: minimal
unsigned RFC 6960 OCSP request framing. It validates one
caller-supplied canonical `CertID` and wraps those exact
bytes in the minimal unsigned, single-request `OCSPRequest`
shape.

```dart
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_ocsp_request/x509_ocsp_request.dart';

final validated = validateX509OcspRequestCertId(bytes, Asn1Limits());
final output = Uint8List(validated.encodedRequestLen);
final encoded = encodeUnsignedX509OcspRequest(validated, output);
```

Refusals throw an `X509OcspRequestError` retaining no caller
bytes. Output shorter than `encodedRequestLen` refuses
without touching the buffer.
