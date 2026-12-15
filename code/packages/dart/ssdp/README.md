# coding_adventures_ssdp (Dart)

Strict bounded SSDP M-SEARCH request and response framing.
The Dart lane of the Rust `ssdp-protocol` crate: search requests encode
to canonical `M-SEARCH` datagrams, responses decode only when every
header, the USN shape, the target correlation, and the `max-age` bound
check out — anything else is a typed [SsdpError], never a guess.

```dart
import 'package:coding_adventures_ssdp/ssdp.dart';

final datagram = encodeMSearch(SearchRequest.defaults());
final response = decodeSearchResponse(bytes, 'ssdp:all');
print(response.location);
print(response.maxAgeSeconds);
```

## API

- `encodeMSearch(request)` renders a canonical `M-SEARCH` datagram or
  throws a [SsdpError].
- `decodeSearchResponse(bytes, requestedTarget)` parses one response and
  correlates it against the requested search target.
- `SearchRequest` carries the search target, the MX wait (1–5 seconds),
  and the user agent; `SearchRequest.defaults()` is the `ssdp:all` probe.
- `SearchResponse` carries location, server, search target, the
  USN/UDN pair with the optional USN target, `max-age`, and the
  optional BOOTID/CONFIGID.
- [SsdpError] has 19 variants covering invalid request fields, search
  targets, and MX waits; oversized/non-ASCII/unterminated datagrams;
  bodies; status-line, header-count, header-length, header-shape, and
  duplicate/missing-header violations; EXT, CACHE-CONTROL, unsigned
  integer, and USN/UDN shape violations; and search-target/USN-target
  correlation mismatches.
