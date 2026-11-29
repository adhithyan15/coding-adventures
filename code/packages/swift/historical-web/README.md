# Historical Web (Swift)

`HistoricalWeb` is a small, pure Swift implementation of the independent
`http-0.9` and `html-tags-1992` teaching profiles defined in HWEB00. It does
not perform network or file I/O and does not implement HTML 2.0.

HTTP functions take and return `[UInt8]`, so protocol offsets refer directly
to the original octets. `parseHtmlTags1992` accepts a valid Swift `String`,
normalizes CRLF to LF, and returns immutable flat node and attribute arrays.
See [HWEB19](../../../specs/HWEB19-historical-web-swift.md) for the contract.

```swift
import HistoricalWeb

let wire = try encodeHttp09Request(Array("/index.html".utf8))
let address = try parseHttp09Request(wire)
let document = parseHtmlTags1992("<h1>Hello</h1>")
let first = document.node(at: document.firstRoot)
```

Build with `swift build` from this directory.
