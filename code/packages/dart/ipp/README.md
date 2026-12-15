# coding_adventures_ipp (Dart)

Strict bounded IPP/1.1 printer status framing.
The Dart lane of the Rust `ipp-protocol` crate: Get-Printer-Attributes
requests encode to exact frames, responses decode only when the
version, status, request id, groups, attributes, and value syntaxes
all check out — anything else is a typed [IppProtocolError], never a
guess.

```dart
import 'package:coding_adventures_ipp/ipp.dart';

final bytes = encodeGetPrinterAttributes(7, 'ipp://127.0.0.1:631/ipp/print');
final attributes = decodeGetPrinterAttributesResponse(responseBytes, 7);
print(attributes.printerName);
```

## API

- `encodeGetPrinterAttributes(requestId, printerUri)` renders the
  Get-Printer-Attributes frame (non-zero request id, bounded
  printable `ipp://` URI).
- `decodeGetPrinterAttributesResponse(bytes, expectedRequestId)`
  parses the correlated [PrinterAttributes]: name, info, location,
  make-and-model, state, state reasons, accepting-jobs, queued-job
  count, and up time.
- [PrinterState] is idle/processing/stopped plus `Unknown(code)` for
  future codes (6 and up); codes below 3 are rejected.
- [IppProtocolError] has 12 variants covering validation,
  truncation, size, version, status, correlation, groups,
  attributes, values, and trailing data.
