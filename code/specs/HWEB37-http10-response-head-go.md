# HWEB37 — HTTP/1.0 response head in Go

This profile ports HWEB31's `http-1.0-response-head-1996` to the Go
historical-web package. It composes one HWEB34 status line and one HWEB36
header block into a single exact in-memory response head.

## API and result

```go
type HTTP10ResponseHead struct {
    StatusLine HTTP10StatusLine
    Headers    []HTTP10HeaderFieldLine
}

func ParseHTTP10ResponseHead(wire []byte) (HTTP10ResponseHead, error)
```

A successful result preserves the status code and raw reason string along with
the ordered header fields. Reason and field strings are owned by the
component parsers. The headers slice is the newly allocated HWEB36 result; a
successful response with no headers has a non-nil, zero-length slice. The
input is not modified.

A malformed or incomplete head returns a zero `HTTP10ResponseHead` and a
non-nil `ErrInvalidHTTP10ResponseHead`. Component errors are reported through
this response-head sentinel and no partial status or headers escape. This
profile has no encoder and performs no network or filesystem I/O.

## Exact response-head boundary

The complete input is one status line including its CRLF, followed by one
complete HWEB36 header block:

```text
Status-Line *( HTTP-header ) CRLF
```

For example, `HTTP/1.0 200 OK\r\n\r\n` is a complete head with no fields. The
header block must include its final empty-line CRLF, and that CRLF must end the
input. A missing status-line CRLF, incomplete header block, malformed field,
body byte, or any suffix is invalid.

The parser locates the first CRLF and divides the input into two adjacent
slices. It passes the prefix through that CRLF to `ParseHTTP10StatusLine` and
all remaining bytes to `ParseHTTP10HeaderBlock`. HWEB34 validates the complete
status line. HWEB36 validates the complete header block and requires its
empty-line terminator at EOF. The response-head parser does not duplicate
those grammars or impose a length cap.

The status reason and field values remain opaque bytes represented by Go
strings. Header order, duplicates, and original field-name spelling are
preserved. No status or header semantics are interpreted.

## RFC 1945 context and scope

RFC 1945 section 4.1 defines a Full-Response as a Status-Line, zero or more
header fields, a blank line, and an optional entity body. Sections 6 and 6.1
define the status-line syntax. HWEB37 consumes the head through the blank line
and requires the supplied input to end there, so entity bytes are outside this
API. The status domain follows HWEB34's teaching range of 100 through 599,
including reserved 1xx syntax and unrecognized three-digit extension codes.

RFC 1945's Simple-Response has no status line or headers and consists only of
an optional entity body. The caller selects HWEB37 explicitly; it does not
infer a response form from the bytes. HWEB37 does not interpret status meaning,
combine duplicate fields, parse Content-Length, determine body framing, or
consume body bytes. See [RFC 1945](https://www.rfc-editor.org/rfc/rfc1945),
sections 4.1, 6, and 6.1.

The canonical vectors are
[`fixtures/historical-web-http10-response-head-v1/vectors.json`](fixtures/historical-web-http10-response-head-v1/vectors.json).
HWEB31 is the Python reference. HWEB34 parses the status line and HWEB36
parses the header block. HWEB37 composes those Go parsers without changing
their contracts.
