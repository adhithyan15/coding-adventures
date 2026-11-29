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

## Native assurance

`bash BUILD` (or the Windows `BUILD_windows` recipe) runs the local Swift
`TestBootstrap` package, the assurance suite, and an LLVM line coverage gate
over only `Sources/HistoricalWeb`. The gate requires executable source lines,
rejects missing or out-of-scope data, and enforces at least 95% native line
coverage. Its negative control proves that a 94% fixture and an empty production
file set are rejected. These compiler line counts are separate from the fuzz
engine's caller-reported edge tier.

The assurance suite replays every `historical-web-v1` fixture and full tree,
compares request framing and response decoding with an independent byte oracle,
checks 131,586 framed short requests, all 65,793 byte strings of length zero
through two as responses, and each of the 256 octet values. It also checks
UTF-8 bytes for every Unicode scalar value (with the CRLF pair separated to
respect the profile's normalization), detached returned values, and deep and
wide 12,000-item arenas.

Native property tests execute 2,700 generated cases through the public HTTP and
HTML exports: arbitrary request bytes against the oracle, valid address
round-trips with exact wire bytes, and hostile UTF-8-decoded HTML with arena
invariants. A deliberate always-false property confirms the runner reports a
counterexample. The fuzz campaign asserts 2,750 completed mutations, collected
caller-reported edges, and a clean result. These are bounded regression and
campaign receipts; they do not claim unbounded parser correctness or compiler
coverage-guided fuzzing.
