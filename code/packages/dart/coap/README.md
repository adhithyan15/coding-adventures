# coding_adventures_coap (Dart)

Strict bounded CoAP GET request and response framing.
The Dart lane of the Rust `coap-protocol` crate: confirmable GETs
encode with URI-Path and Accept options, responses decode only when
the version, code class, token, message id, options, and payload
shape all check out — anything else is a typed [CoapError], never a
guess.

```dart
import 'package:coding_adventures_coap/coap.dart';

final context = RequestContext.create(0x7d38, [0x53, 0x19]);
final request =
    GetRequest.create('/sensors/temperature').withAccept(50);
final bytes = encodeConfirmableGet(context, request);
final decoded = decodeResponse(responseBytes, context);
```

## API

- `RequestContext.create(messageId, token)` binds a MID to a 1–8 byte
  token; `GetRequest.create(path)` validates a query-free absolute
  path, with `.withAccept(format)` setting the Accept option.
- `encodeConfirmableGet(context, request)` renders the CON GET;
  `encodeEmptyAck(messageId)` renders the 4-byte ACK.
- `decodeResponse(bytes, context)` correlates one response against the
  request context, yielding [DecodedResponse] (empty ACK or full
  [CoapResponse] with type, MID, code, content format, and payload).
- [CoapError] has 18 variants covering token/path shape violations,
  datagram size bounds, version and code class, empty-message shape,
  option nibble/length/number/value violations, duplicate
  Content-Format, unsupported and unknown-critical options, bare
  payload markers, token/MID correlation mismatches, and peer resets.
