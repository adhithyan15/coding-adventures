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

Build and test with `cabal test all`.
