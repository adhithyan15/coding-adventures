# Historical Web profiles for Dart

This package implements the early HTTP and HTML profiles in HWEB00: CERN's
HTTP/0.9 request and response conventions and the archived HTML Tags profile
from 1992. It is a pure Dart library with no runtime dependencies, I/O,
network access, or cross-language calls.

## Usage

```dart
import 'dart:typed_data';
import 'package:historical_web/historical_web.dart';

void main() {
  final wire = encodeHttp09Request(Uint8List.fromList('/index.html'.codeUnits));
  print(String.fromCharCodes(wire)); // GET /index.html

  final document = parseHtmlTags1992('<TITLE>Early Web</TITLE><P>Hello');
  for (final node in document.nodes) {
    print('${node.kind}: ${node.tag ?? node.text}');
  }
}
```

HTTP functions operate on octet arrays and return detached byte arrays.
Malformed profile data raises `HistoricalWebException` with a typed
`HistoricalWebErrorKind` and a zero-based byte offset when one applies. HTML
input must contain only Unicode scalar values; isolated UTF-16 surrogates
report their code-unit offset.

`HtmlDocument` stores immutable node and attribute records in a flat arena.
Its root and child sibling links preserve document order. A null attribute
value denotes a valueless attribute; an empty value denotes `name=""`.

See [HWEB00](../../../specs/HWEB00-historical-web.md) for shared profile
semantics and [HWEB17](../../../specs/HWEB17-historical-web-dart.md) for the
Dart API and ownership contract.
