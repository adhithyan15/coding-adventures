# historical-web

A pure Haskell implementation of the CERN-era HTTP/0.9 wire profile and the
November 1992 HTML Tags profile described in [HWEB00](../../../specs/HWEB00-historical-web.md).

`HistoricalWeb` exposes strict `ByteString` request and response functions and
an HTML parser over `String`. Functions return typed `Either` errors with
zero-based byte or Haskell `Char` offsets. HTML results use an immutable flat
`Array Int` arena, so callers can inspect deeply nested input without recursive
node traversal. A successful call forces its detached result payload before
constructing `Right`; the HTML arena does not retain the parser state or source
array. The library performs no I/O or network access.

Character scanning takes a bounded number of passes, with each open element
pushed and popped once. `Data.Sequence` and `IntMap` updates make worst-case
structural construction O(n log n) in the number of nodes. Scanner and close
operations use tail recursion on the pinned GHC toolchain; constant stack use
across compilers is not promised.

```haskell
import HistoricalWeb
import qualified Data.ByteString.Char8 as B

main :: IO ()
main = print (encodeHttp09Request (B.pack "/index.html"))
```

Build and test with `cabal test all`. The native build recipes then enforce at
least 95% official HPC expression coverage for the production `HistoricalWeb`
module, using only the package-local coverage setting and GHC's `hpc` tool.

The `spec` suite replays every HWEB00 request, response, exchange, and HTML
tree vector. It also checks all 131,586 byte frames of lengths zero through
two under both LF and CRLF framing (131,586 request wires), all 65,793 raw
response bodies of lengths zero through two, each octet as an address and response,
900 seeded arbitrary request wires, 900 framed request wires, 900 response
bodies, and 900 accepted-address round trips, every Unicode scalar and surrogate
code point, typed framing offsets, malformed recovery, and deep and wide arena
links.

Three isolated test executables run deterministic 2,500-iteration SplitMix64
mutation campaigns for request parsing, response decoding, and HTML parsing.
They use GHC's built-in HPC tick counters through `Trace.Hpc.Reflect`, retain
mutations only when they hit a previously unseen production-module tick, and
bound each corpus to 64 inputs and each candidate to 128 bytes. Separate
processes keep each target's initial counters clean. The HTTP targets compare
every outcome to an independent byte oracle; the HTML target validates arena
links and bounds. A positive parser coverage control and a zero-discovery
failure control pin the coverage gate.

These campaigns are test-only parser assurance. They do not port VER06's
general fuzz engine, shared `fuzz-v1` mutation corpus, crash database,
minimizer, or resource-limit reporting API.
