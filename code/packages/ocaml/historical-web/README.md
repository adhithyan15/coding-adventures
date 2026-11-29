# historical-web

This pure OCaml library implements two early Web profiles from HWEB00:
HTTP/0.9 request formatting, request parsing, and response decoding; and the
November 1992 HTML Tags vocabulary with deterministic malformed-markup recovery.
It exposes a flat immutable arena so large or deeply nested documents do not
require recursive tree traversal.

## Install

From this directory, run `opam install .`. The package has no runtime
dependencies beyond OCaml's standard library.

## Example

```ocaml
open Coding_adventures_historical_web

let request = encode_http09_request "/index.html"
(* Ok "GET /index.html\r\n" *)

let document = parse_html_tags1992 "<TITLE>Early &amp; Web</TITLE>"
```

HTTP values are OCaml strings used as octet buffers. HTML input is validated as
UTF-8 before CRLF normalization. See [HWEB00](../../../specs/HWEB00-historical-web.md)
and [HWEB20](../../../specs/HWEB20-historical-web-ocaml.md) for full behavior,
the public API, error offsets, and arena layout.

The library performs no I/O, networking, URL resolution, DTD or external
entity processing, or rendering.

## Native verification

Run `BUILD` on Unix or `BUILD_windows` on Windows. The scripts install the
test-only sibling `test-bootstrap` dependency, run the exhaustive native
assurance suite, execute 2,750 coverage-guided mutations per parser target, and
require at least 95% Bisect coverage of the OCaml implementation. The test
bootstrap engine is not a runtime dependency.
The test, mutation, and coverage scope is documented in
[`verification/NATIVE_ASSURANCE.md`](verification/NATIVE_ASSURANCE.md).
