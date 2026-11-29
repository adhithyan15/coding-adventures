# Historical-web Go verification receipt

The independent test suite replays every shared HWEB00 HTTP, HTML, and
combined-exchange vector. It also exhaustively checks all 256-byte payloads of
length 0, 1, and 2 with both LF and CRLF framing: 131,586 wires. The oracle
checks both acceptance and the exact returned address; it does not call the
production encoder or parser to decide expected results.

The suite's deterministic property loop performs 1,000 printable-address
round trips and checks four malformed-wire negatives. Native Go fuzz targets
were run with the repository's pinned Go toolchain for three seconds each:

| Target | Executions | Result |
| --- | ---: | --- |
| `FuzzHTTP09Parser` | 194,354 | pass |
| `FuzzHTTP09Encoder` | 226,381 | pass |
| `FuzzHTTP09Response` | 181,011 | pass |
| `FuzzHTMLParser` | 132,313 | pass |

The HTML fuzz invariant is iterative: every emitted element has a lowercase,
non-empty tag and every child is a recognized text or element node. These are
bounded conformance and campaign receipts, not source-level proof or claims
about behavior outside the stated domains.

Focused parser regressions also cover CRLF normalization inside quoted
attributes, valueless attributes followed by another attribute, malformed
attribute prefixes, deeply nested trees, and adjacent text around malformed
tags. Run them with `go test -run '^TestHTMLParserRegression' .` from this
package directory.

## HWEB06 HTML 2.0 paragraph slice

The Go assurance suite replays exactly the shared HWEB06 fixture's 9 positive,
12 negative, 2 XML comparison, and 1 historical comparison cases. It compares
the full canonical `p`/`h1` trees, verifies typed failure kind and original
byte offset with no partial tree, confirms the XML distinction, and checks
that `<P>word</P>` still produces the separate HWEB00 1992 empty-marker plus
text result.

An independent mode-transition oracle checks every one of the 19,531 words of
length 0 through 6 over `<P>`, `</P>`, `<H1>`, `</H1>`, and `x`. Seeded
generated checks cover 512 deliberately valid block streams and 512 mixed
valid/invalid token histories. Boundary tests pin all five ASCII outside
separators, reject nearby whitespace and every unsupported tag form, cover
ASCII case-insensitive fixed tags, one-pass entity decoding, CRLF conversion,
UTF-8 and arbitrary invalid Go text bytes, and byte offsets after both CRLF
and multibyte text. Large limits include 30,000 sequential paragraphs, one
MiB of unterminated paragraph text, and a one MiB unclosed heading that must
fail atomically at EOF.

The two built-in Go fuzz targets also use separate independent oracles: the
marker-history target is bounded to 64 input bytes, and the arbitrary source
target to 4,096 bytes. Each BUILD front end runs 2,500 fuzz iterations per
target with one worker, so campaign work is fixed on slower runners. The pinned
Linux run passed both exact iteration budgets. A fresh exploratory two-second
run admitted 40 marker-history and 28 arbitrary-source interesting inputs; the
later fixed-count run used that local corpus and found no additional inputs.
`go test -count=1 ./... -cover` reported 95.9% statement coverage for the
historical-web package, and `go vet ./...` passed.
