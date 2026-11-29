# historical-web

A pure Haskell implementation of the CERN-era HTTP/0.9 wire profile and the
November 1992 HTML Tags profile described in [HWEB00](../../../specs/HWEB00-historical-web.md).

`HistoricalWeb` exposes strict `ByteString` request and response functions and
an HTML parser over `String`. Functions return typed `Either` errors with
zero-based byte or Haskell `Char` offsets. HTML results use an immutable flat
`Vector` arena, so callers can inspect deeply nested input without recursive
node traversal. The library performs no I/O or network access.

```haskell
import HistoricalWeb
import qualified Data.ByteString.Char8 as B

main :: IO ()
main = print (encodeHttp09Request (B.pack "/index.html"))
```

Build and test with `cabal test all`.
