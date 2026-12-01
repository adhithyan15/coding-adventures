# Historical Web (Go)

Dependency-free Go port of the 1991 CERN HTTP/0.9 and November 1992 HTML Tags
profiles, plus text-only HTML 2.0 `P`/`H1`, `UL`/`OL`, and document-shell slices
from November 1995. It is an in-memory library with no network or filesystem
behavior.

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

`ParseHTML2Lists1995` implements HWEB27's strict, text-only `UL`/`OL` subset.
It requires one root list with a matching explicit end tag and at least one
`LI`. An item end tag may be explicit or omitted before the next item or root
end. The result is one `Element` root with text-only `li` children. It shares
the tree types used by HWEB00 and the existing HWEB06 paragraph profile.

Go strings are scanned as bytes without UTF-8 validation. Item text preserves
all unchanged bytes, including malformed UTF-8. For valid UTF-8 sources,
HWEB27 produces the same tree semantics as the Python HWEB26 profile and
replays its shared [HWEB26 list vectors](../../../specs/fixtures/historical-web-html2-lists-v1/vectors.json).
Unlike Python character indexes, HWEB27 diagnostics use zero-based byte
offsets into the original Go string. CRLF normalization does not change those
coordinates. EOF diagnostics point to `len(source)`.

On failure, `ParseHTML2Lists1995` returns a nil node slice and a non-nil
`*HTML2ListsError`. Its `Kind` is one of `HTML2ListsUnsupportedMarkup`,
`HTML2ListsTextOutsideList`, `HTML2ListsTextOutsideItem`,
`HTML2ListsItemOutsideList`, `HTML2ListsUnmatchedItemEnd`,
`HTML2ListsNestedList`, `HTML2ListsMismatchedListEnd`,
`HTML2ListsUnmatchedListEnd`, `HTML2ListsEmptyList`,
`HTML2ListsMultipleRoots`, or `HTML2ListsUnclosedList`. The `Offset` identifies
the offending tag's `<`, the first invalid text byte, or EOF as defined in
[HWEB27](../../../specs/HWEB27-html2-lists-go.md).

`ParseHTML2DocumentShell1995` implements HWEB32, a text-only HTML 2.0 document
shell with inferred HTML, HEAD, and BODY containers and a required explicit
TITLE, matching the Python HWEB28 profile. It returns one `html` element with
`head/title` and `body` children. The eight exact shell tags are ASCII-case-
insensitive. Attributes, body markup, comments, and other tags are unsupported.
HWEB32 matches HWEB28's tree and text semantics for valid UTF-8 input. Go scans
bytes without UTF-8 validation, preserves arbitrary text bytes apart from CRLF
normalization and one archived entity-decoding pass, and reports zero-based
offsets in the original source bytes. EOF errors use `len(source)`.

The contracts are [HWEB02](../../../specs/HWEB02-historical-web-go.md),
[HWEB22](../../../specs/HWEB22-html2-paragraphs-go.md),
[HWEB27](../../../specs/HWEB27-html2-lists-go.md), and
[HWEB32](../../../specs/HWEB32-html2-document-shell-go.md), with shared
profile definitions in [HWEB00](../../../specs/HWEB00-historical-web.md),
[HWEB06](../../../specs/HWEB06-html2-paragraph-slice.md), and Python
references [HWEB26](../../../specs/HWEB26-html2-lists-1995.md) and
[HWEB28](../../../specs/HWEB28-html2-document-shell-1995.md). Run `BUILD` or
`BUILD_windows` with Go 1.26.

## Runnable list example

Save the following as `/tmp/hweb27-example.go` and run it from this package
directory with `GOTOOLCHAIN=local go run /tmp/hweb27-example.go`:

```go
package main

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

func main() {
	source := "<UL><LI>One<LI>Two</UL>"
	items, err := historicalweb.ParseHTML2Lists1995(source)
	if err != nil {
		panic(err)
	}
	legacy, err := historicalweb.ParseHTMLTags1992(source)
	if err != nil || !reflect.DeepEqual(items, legacy) {
		panic("HWEB27 unordered-list tree should match the supported HWEB00 tree")
	}
	list := items[0].(historicalweb.Element)
	fmt.Printf("%s: %q, %q (same as HWEB00)\n", list.Tag,
		list.Children[0].(historicalweb.Element).Children[0].(historicalweb.TextNode).Text,
		list.Children[1].(historicalweb.Element).Children[0].(historicalweb.TextNode).Text)

	// A Go string can carry arbitrary bytes. HWEB27 preserves them in item text.
	raw := []byte{0xff}
	byteTree, err := historicalweb.ParseHTML2Lists1995("<UL><LI>" + string(raw) + "</UL>")
	if err != nil {
		panic(err)
	}
	byteList := byteTree[0].(historicalweb.Element)
	byteItem := byteList.Children[0].(historicalweb.Element)
	text := byteItem.Children[0].(historicalweb.TextNode).Text
	if !bytes.Equal([]byte(text), raw) {
		panic("item text bytes changed")
	}
	fmt.Printf("preserved item bytes: %x\n", []byte(text))

	// The unsupported tag starts after an 8-byte prefix and 2-byte UTF-8 é.
	_, err = historicalweb.ParseHTML2Lists1995("<UL><LI>é</BOG></UL>")
	var diagnostic *historicalweb.HTML2ListsError
	if !errors.As(err, &diagnostic) ||
		diagnostic.Kind != historicalweb.HTML2ListsUnsupportedMarkup || diagnostic.Offset != 10 {
		panic("expected an unsupported-markup error at original byte offset 10")
	}
	fmt.Printf("%s at byte %d\n", diagnostic.Kind, diagnostic.Offset)
}
```

Expected output:

```text
ul: "One", "Two" (same as HWEB00)
preserved item bytes: ff
unsupported markup at byte 10
```
## Runnable document-shell example

Save this as `/tmp/hweb32-example.go` and run from this package directory
with `GOTOOLCHAIN=local go run /tmp/hweb32-example.go`:

```go
package main

import (
	"errors"
	"fmt"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

func main() {
	source := "<TITLE>Early Web</TITLE>A &amp; B"
	document, err := historicalweb.ParseHTML2DocumentShell1995(source)
	if err != nil {
		panic(err)
	}
	html := document[0].(historicalweb.Element)
	head := html.Children[0].(historicalweb.Element)
	title := head.Children[0].(historicalweb.Element)
	body := html.Children[1].(historicalweb.Element)
	titleText := title.Children[0].(historicalweb.TextNode).Text
	bodyText := body.Children[0].(historicalweb.TextNode).Text
	fmt.Printf("%s/%s/%s body=%q\n", html.Tag, head.Tag, title.Tag, bodyText)
	fmt.Printf("title=%q\n", titleText)

	// Diagnostics count original UTF-8 bytes.
	bad := "<TITLE>é</TITLE><P>"
	_, err = historicalweb.ParseHTML2DocumentShell1995(bad)
	var diagnostic *historicalweb.HTML2DocumentShellError
	if !errors.As(err, &diagnostic) || diagnostic.Offset != len("<TITLE>é</TITLE>") {
		panic("expected unsupported markup at original byte offset 17")
	}
	fmt.Printf("%s at byte %d\n", diagnostic.Kind, diagnostic.Offset)
}
```

Expected output:

```text
html/head/title body="A & B"
title="Early Web"
unsupported markup at byte 17
```

The canonical shell vectors are
[historical-web-html2-document-shell-v1](../../../specs/fixtures/historical-web-html2-document-shell-v1/vectors.json).
HWEB32 is the bounded, text-only document-shell slice described by
[RFC 1866 §§5.1–5.3 and §9.1](https://www.rfc-editor.org/rfc/rfc1866).

`ParseHTTP10RequestLine` and `EncodeHTTP10RequestLine` implement HWEB33's
HTTP/1.0 request-line slice. The complete wire grammar is exactly
`method SP target SP HTTP/1.0 CRLF`, with one ASCII space at each boundary and
one terminal CRLF. Methods are the case-sensitive `GET`, `HEAD`, or `POST`.
The nonempty target begins with `/` and contains only ASCII letters, digits,
`/`, `.`, `_`, or `-`. Queries, percent escapes, and broader URI syntax are
outside this teaching subset.

Parsing returns the exact method and target in an `HTTP10RequestLine`. Those
Go strings own their bytes independently of the input slice, which is not
modified. Encoding returns a fresh byte slice. Both operations reject
out-of-profile inputs with `ErrInvalidHTTP10RequestLine`, which can be checked
with `errors.Is`.

```go
package main

import (
	"errors"
	"fmt"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

func main() {
	// HWEB00 treats the same line as its older GET request grammar.
	legacy := []byte("GET /index.html\r\n")
	address, err := historicalweb.ParseHTTP09Request(legacy)
	if err != nil || address != "/index.html" {
		panic("expected an HTTP/0.9 request")
	}
	if _, err := historicalweb.ParseHTTP10RequestLine(legacy); !errors.Is(err, historicalweb.ErrInvalidHTTP10RequestLine) {
		panic("HTTP/1.0 requires its version token")
	}

	wire := []byte("GET /index.html HTTP/1.0\r\n")
	line, err := historicalweb.ParseHTTP10RequestLine(wire)
	if err != nil || line != (historicalweb.HTTP10RequestLine{Method: "GET", Target: "/index.html"}) {
		panic("unexpected HTTP/1.0 request fields")
	}
	encoded, err := historicalweb.EncodeHTTP10RequestLine(line.Method, line.Target)
	if err != nil || string(encoded) != string(wire) {
		panic("request-line round trip changed the canonical wire")
	}
	fmt.Printf("%s %s\n", line.Method, line.Target)
	fmt.Printf("%s", encoded)
}
```

Save as `/tmp/hweb33-example.go` and run from this package directory with
`GOTOOLCHAIN=local go run /tmp/hweb33-example.go`. Expected output:

```text
GET /index.html
GET /index.html HTTP/1.0
```

RFC 1945 §5.1 defines the Request-Line structure and its single-space
separators. HWEB33 keeps that framing while restricting methods and target
bytes. The canonical shared vectors are
[historical-web-http10-request-line-v1](../../../specs/fixtures/historical-web-http10-request-line-v1/vectors.json).
See [HWEB33](../../../specs/HWEB33-http10-request-line-go.md) and its Python
reference [HWEB08](../../../specs/HWEB08-http10-request-line.md). This API
consumes one line only. Headers, bodies, responses, sockets, and URI
normalization remain outside its scope.

`ParseHTTP10StatusLine` and `EncodeHTTP10StatusLine` implement HWEB34's strict
HTTP/1.0 status-line slice. The entire line is exactly
`HTTP/1.0 SP 3DIGIT SP reason CRLF`. The status must be between 100 and 599,
inclusive. The second space is required even for an empty reason. Reason
bytes may be HT or `0x20` through `0xff` except DEL and are preserved without
UTF-8 decoding.

The parser returns an `HTTP10StatusLine` whose `Reason` string owns the
original bytes independently of the input slice. Encoding returns a fresh
byte slice. Both operations reject malformed or out-of-profile values with
`ErrInvalidHTTP10StatusLine`, which callers can check with `errors.Is`.
Statuses are parsed as numbers only. HWEB34 does not interpret them or parse
headers and response bodies.

```go
package main

import (
	"errors"
	"fmt"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

func main() {
	// HWEB00 sees this same line as an opaque HTTP/0.9 body.
	wire := []byte("HTTP/1.0 200 OK\r\n")
	body, err := historicalweb.DecodeHTTP09Response(wire)
	if err != nil || body != "HTTP/1.0 200 OK\r\n" {
		panic("unexpected HTTP/0.9 response body")
	}

	status, err := historicalweb.ParseHTTP10StatusLine(wire)
	if err != nil || status != (historicalweb.HTTP10StatusLine{StatusCode: 200, Reason: "OK"}) {
		panic("unexpected HTTP/1.0 status line")
	}
	encoded, err := historicalweb.EncodeHTTP10StatusLine(status.StatusCode, status.Reason)
	if err != nil || string(encoded) != string(wire) {
		panic("status-line round trip changed the wire")
	}

	// The separator remains mandatory when the reason is empty.
	empty, err := historicalweb.ParseHTTP10StatusLine([]byte("HTTP/1.0 204 \r\n"))
	if err != nil || empty.Reason != "" {
		panic("expected an empty reason phrase")
	}
	if _, err := historicalweb.ParseHTTP10StatusLine([]byte("HTTP/1.0 204\r\n")); !errors.Is(err, historicalweb.ErrInvalidHTTP10StatusLine) {
		panic("expected the status/reason separator")
	}

	// High reason octets are preserved as bytes inside the Go string.
	raw := []byte("HTTP/1.0 200 OK\xff\r\n")
	parsed, err := historicalweb.ParseHTTP10StatusLine(raw)
	if err != nil || parsed.Reason != string([]byte{'O', 'K', 0xff}) {
		panic("reason bytes were changed")
	}
	fmt.Printf("HTTP/0.9 body: %q\n", body)
	fmt.Printf("HTTP/1.0 status: %d reason=%q\n", status.StatusCode, status.Reason)
	fmt.Printf("empty reason: %q\n", empty.Reason)
}
```

Save as `/tmp/hweb34-example.go` and run from this package directory with
`GOTOOLCHAIN=local go run /tmp/hweb34-example.go`. Expected output:

```text
HTTP/0.9 body: "HTTP/1.0 200 OK\r\n"
HTTP/1.0 status: 200 reason="OK"
empty reason: ""
```

HWEB34 follows [RFC 1945 §§2.2 and 6.1–6.1.1](https://www.rfc-editor.org/rfc/rfc1945)
with the deliberate 100–599 teaching range and exact single-space grammar.
The shared vectors are
[historical-web-http10-status-line-v1](../../../specs/fixtures/historical-web-http10-status-line-v1/vectors.json).
See [HWEB34](../../../specs/HWEB34-http10-status-line-go.md), its Python
reference [HWEB23](../../../specs/HWEB23-http10-status-line.md), and the
earlier [HTTP/0.9 contract](../../../specs/HWEB00-historical-web.md). This
API consumes one status line only. Headers, body framing, sockets, and
status-code meaning remain outside its scope.

## HWEB35 HTTP/1.0 header field line

`ParseHTTP10HeaderFieldLine` implements HWEB35's one-line HTTP/1.0 field
profile. The first colon separates a nonempty ASCII token name from the value.
The exact terminal CRLF is required. The first value byte immediately follows
the colon, so `X:word\r\n` has value `word`, while the leading space in
`X: word\r\n` belongs to the value. Original name case is retained. Values
are opaque bytes represented in Go strings, including HT, high octets, extra
colons, and trailing whitespace. No UTF-8 decoding or trimming occurs.

Returned name and value strings own their bytes independently of the caller's
mutable input. The parser does not modify that slice. A malformed line returns
the zero `HTTP10HeaderFieldLine` and `ErrInvalidHTTP10HeaderFieldLine`, which
can be checked with `errors.Is`. HWEB35 has no encoder and does not interpret
or compare field names, fold lines, combine fields, or parse header blocks.

```go
package main

import (
	"errors"
	"fmt"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

func main() {
	wire := []byte("X-Trace: one:two\t \xff\r\n")
	field, err := historicalweb.ParseHTTP10HeaderFieldLine(wire)
	if err != nil {
		panic(err)
	}
	if field.Name != "X-Trace" || field.Value != string([]byte{' ', 'o', 'n', 'e', ':', 't', 'w', 'o', '\t', ' ', 0xff}) {
		panic("field bytes changed")
	}

	// Mutating the input cannot change the detached result strings.
	for index := range wire {
		wire[index] = 0
	}
	if field.Name != "X-Trace" || field.Value[len(field.Value)-1] != 0xff {
		panic("parsed fields alias the caller's wire slice")
	}

	empty, err := historicalweb.ParseHTTP10HeaderFieldLine([]byte("X:\r\n"))
	if err != nil || empty.Name != "X" || empty.Value != "" {
		panic("expected an empty field value")
	}
	if _, err := historicalweb.ParseHTTP10HeaderFieldLine([]byte("X:word\n")); !errors.Is(err, historicalweb.ErrInvalidHTTP10HeaderFieldLine) {
		panic("expected the exact CRLF terminator")
	}
	fmt.Printf("name=%q value=%q\n", field.Name, field.Value)
	fmt.Printf("empty value=%q\n", empty.Value)
}
```

Save as `/tmp/hweb35-example.go` and run from this package directory with
`GOTOOLCHAIN=local go run /tmp/hweb35-example.go`. Expected output:

```text
name="X-Trace" value=" one:two\t \xff"
empty value=""
```

The profile follows [RFC 1945 §§2.2 and 4.2](https://www.rfc-editor.org/rfc/rfc1945)
for token and field-value octets. Its canonical shared vectors are
[historical-web-http10-header-field-line-v1](../../../specs/fixtures/historical-web-http10-header-field-line-v1/vectors.json),
which are also used by the Python reference [HWEB29](../../../specs/HWEB29-http10-header-field-line.md).
HWEB34 provides the shared byte predicate. HWEB35 parses one field line only.

## HTTP/1.0 header block

`ParseHTTP10HeaderBlock` implements HWEB36's complete HTTP/1.0 header-block
slice. The input contains zero or more HWEB35 field lines followed by exactly
one empty CRLF line. The final CRLF must be the end of the input. The result
preserves order, duplicate names, name case, and raw value bytes. Empty input,
an extra blank line, or any body or other byte after the terminator is invalid.
Errors return a nil slice, so callers never receive a partial field list.
The exact empty block `\r\n` returns a non-nil empty slice.

```go
package main

import (
	"errors"
	"fmt"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

func main() {
	wire := []byte("Host:one\r\nhOST:two\r\n\r\n")
	fields, err := historicalweb.ParseHTTP10HeaderBlock(wire)
	if err != nil || len(fields) != 2 || fields[0].Name != "Host" || fields[1].Name != "hOST" || fields[0].Value != "one" || fields[1].Value != "two" {
		panic("field order, duplicate names, or spelling changed")
	}
	empty, err := historicalweb.ParseHTTP10HeaderBlock([]byte("\r\n"))
	if err != nil || empty == nil || len(empty) != 0 {
		panic("expected a non-nil empty field slice")
	}
	if _, err := historicalweb.ParseHTTP10HeaderBlock([]byte("Host:one\r\n\r\nbody")); !errors.Is(err, historicalweb.ErrInvalidHTTP10HeaderBlock) {
		panic("expected bytes after the terminator to be rejected")
	}
	fmt.Printf("%s=%s, %s=%s; empty nonnil=%t\n", fields[0].Name, fields[0].Value, fields[1].Name, fields[1].Value, empty != nil)
}
```

Save as `/tmp/hweb36-example.go` and run from this package directory with
`GOTOOLCHAIN=local go run /tmp/hweb36-example.go`. Expected output:

```text
Host=one, hOST=two; empty nonnil=true
```

HWEB36 delegates each nonempty line to HWEB35 and does not normalize or
combine fields. It does not interpret field names, apply HTTP semantics,
determine message framing, or parse a body. Its canonical fixtures are the
HWEB30 byte vectors
[`historical-web-http10-header-block-v1`](../../../specs/fixtures/historical-web-http10-header-block-v1/vectors.json).
For example, `case-and-order-preserved` uses `486f73743a610d0a686f53543a620d0a0d0a`
as the complete wire, with field name and value bytes represented by
`name_hex` and `value_hex`. The contract is
[`HWEB36`](../../../specs/HWEB36-http10-header-block-go.md), based on
[RFC 1945 §§4.1–4.2](https://www.rfc-editor.org/rfc/rfc1945). HWEB36 parses
the field block and its blank-line terminator only.

## HTTP/1.0 response head

`ParseHTTP10ResponseHead` composes one complete HWEB34 status line and one
complete HWEB36 header block. The first CRLF ends the status line. The header
block must then end with its required empty CRLF line, and that line must also
end the input. The returned value contains the numeric status, owned raw reason
string, and ordered header fields. A response with no fields has a non-nil
empty `Headers` slice. Any malformed component or suffix returns the zero
`HTTP10ResponseHead` and `ErrInvalidHTTP10ResponseHead`.

```go
package main

import (
	"errors"
	"fmt"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

func main() {
	wire := []byte("HTTP/1.0 200 OK\r\n\r\n")
	head, err := historicalweb.ParseHTTP10ResponseHead(wire)
	if err != nil || head.StatusLine.StatusCode != 200 || head.StatusLine.Reason != "OK" || head.Headers == nil || len(head.Headers) != 0 {
		panic("expected a successful response head with empty headers")
	}
	if _, err := historicalweb.ParseHTTP10ResponseHead([]byte("HTTP/1.0 200 OK\r\n\r\nbody")); !errors.Is(err, historicalweb.ErrInvalidHTTP10ResponseHead) {
		panic("expected body bytes after the head to be rejected")
	}
	bad, err := historicalweb.ParseHTTP10ResponseHead([]byte("HTTP/1.0 200 OK\r\nX:bad\n\r\n"))
	if !errors.Is(err, historicalweb.ErrInvalidHTTP10ResponseHead) || bad.StatusLine != (historicalweb.HTTP10StatusLine{}) || bad.Headers != nil {
		panic("expected an atomic zero result on malformed input")
	}
	fmt.Printf("HTTP/1.0 %d %s; headers nonnil=%t\n", head.StatusLine.StatusCode, head.StatusLine.Reason, head.Headers != nil)
}
```

Save as `/tmp/hweb37-example.go` and run from this package directory with
`GOTOOLCHAIN=local go run /tmp/hweb37-example.go`. Expected output:

```text
HTTP/1.0 200 OK; headers nonnil=true
```

The canonical shared vectors are the HWEB31 response-head byte fixtures at
[`historical-web-http10-response-head-v1`](../../../specs/fixtures/historical-web-http10-response-head-v1/vectors.json).
For example, `ordered-duplicate-headers` uses wire hex
`485454502f312e3020323030204f4b0d0a486f73743a610d0a686f53543a620d0a0d0a`.
HWEB37 delegates to HWEB34 and HWEB36, preserving the reason and field bytes.
It has no encoder, does not parse a body or metadata, and does not interpret
status or header semantics. The contract is
[`HWEB37`](../../../specs/HWEB37-http10-response-head-go.md), based on
[RFC 1945 §§4.1, 6, and 6.1](https://www.rfc-editor.org/rfc/rfc1945).

## HTTP/1.0 Content-Length value

`ParseHTTP10ContentLength` interprets one already-extracted HWEB35 field value
as a nonnegative byte count. It trims only outer SP and HT bytes, then requires
one or more ASCII digits. Leading zeroes are accepted. Values from zero through
`math.MaxInt64` are in range. RFC 1945 allows any nonnegative Content-Length,
so the signed 64-bit maximum is this profile's explicit teaching limit, not a
protocol limit. Malformed or out-of-range input returns zero and
`ErrInvalidHTTP10ContentLength`.

```go
package main

import (
	"errors"
	"fmt"
	"math"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

func main() {
	field, err := historicalweb.ParseHTTP10HeaderFieldLine([]byte("Content-Length: \t00042 \t\r\n"))
	if err != nil {
		panic(err)
	}
	length, err := historicalweb.ParseHTTP10ContentLength([]byte(field.Value))
	if err != nil || field.Value != " \t00042 \t" || length != 42 {
		panic("expected the raw HWEB35 field value to parse as 42")
	}
	maximum, err := historicalweb.ParseHTTP10ContentLength([]byte("9223372036854775807"))
	if err != nil || maximum != math.MaxInt64 {
		panic("expected the signed 64-bit teaching maximum")
	}
	if _, err := historicalweb.ParseHTTP10ContentLength([]byte("9223372036854775808")); !errors.Is(err, historicalweb.ErrInvalidHTTP10ContentLength) {
		panic("expected the value above the teaching maximum to be rejected")
	}
	fmt.Printf("content length: %d\nteaching maximum: %d\n", length, maximum)
}
```

Save as `/tmp/hweb39-example.go` and run from this package directory with
`GOTOOLCHAIN=local go run /tmp/hweb39-example.go`. Expected output:

```text
content length: 42
teaching maximum: 9223372036854775807
```

RFC 1945 §10.4 defines Content-Length as a decimal octet count and says that a
HEAD response's value is the length that would have been sent for the
corresponding GET. HWEB39 parses one scalar only. It does not identify the
field name, resolve duplicates, validate a complete header block, compare the
value with body bytes, or choose message framing. See
[RFC 1945 §10.4](https://www.rfc-editor.org/rfc/rfc1945), the
[HWEB39 contract](../../../specs/HWEB39-http10-content-length-go.md), and its
[canonical shared vectors](../../../specs/fixtures/historical-web-http10-content-length-v1/vectors.json).
HWEB38 is the Python reference.
