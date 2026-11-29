# Historical Web (Go)

Dependency-free Go port of the 1991 CERN HTTP/0.9 and November 1992 HTML Tags
profiles, plus the text-only HTML 2.0 `P`/`H1` slice from November 1995. It is
an in-memory library with no network or filesystem behavior.

```go
request, _ := historicalweb.EncodeHTTP09Request("/index.html")
address, _ := historicalweb.ParseHTTP09Request(request)
body, _ := historicalweb.DecodeHTTP09Response([]byte("<TITLE>Early Web</TITLE>"))
tree, _ := historicalweb.ParseHTMLTags1992(body)
paragraphs, _ := historicalweb.ParseHTML2Paragraphs1995("<P>Early Web<P>history")
_, _, _, _ = request, address, tree, paragraphs
```

`Element.Attributes` uses `*string` so a recognized valueless attribute is
represented by a nil value. The parser uses manual scanning and indexed stack
scope handling, preserving HWEB00's early omission and raw-text behavior.
`ParseHTML2Paragraphs1995` is a separate profile: it returns text-bearing `p`
and `h1` elements, closes paragraphs implicitly, and requires explicit H1
closure. `HTML2ParagraphsError` reports the error kind and original source byte
offset; failures return no partial tree.

The contracts are [HWEB02](../../../specs/HWEB02-historical-web-go.md) and
[HWEB22](../../../specs/HWEB22-html2-paragraphs-go.md), with the shared profile
definitions in [HWEB00](../../../specs/HWEB00-historical-web.md) and
[HWEB06](../../../specs/HWEB06-html2-paragraph-slice.md).
Run `BUILD` (or its commands in `BUILD_windows`) with Go 1.26.
