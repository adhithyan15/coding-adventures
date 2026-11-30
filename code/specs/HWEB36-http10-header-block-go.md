# HWEB36 — HTTP/1.0 header block in Go

This profile ports HWEB30's `http-1.0-header-block-1996` to the Go
historical-web package. It parses one exact header block in memory and leaves
request/status start lines and entity bodies to other profiles.

## API and result

```go
func ParseHTTP10HeaderBlock(wire []byte) ([]HTTP10HeaderFieldLine, error)
```

On success, the result preserves field order, duplicate names, original name
case, and opaque value bytes. Its strings are detached from the mutable input
slice. The empty block `[]byte("\r\n")` returns a non-nil zero-length field
slice. Any malformed or incomplete input returns a nil slice and a non-nil
`ErrInvalidHTTP10HeaderBlock`. No partial list escapes and this profile has no
encoder.

## Exact block grammar

The complete input is zero or more HWEB35 field lines followed by exactly one
empty line:

```text
*( field-name ":" field-value CRLF ) CRLF
```

The final CRLF is required and ends the block. Empty input is incomplete. A
whitespace-only line is not empty and fails field-line validation. The first
empty line is the block terminator and is valid only when its CRLF ends the
input. An extra CRLF, body byte, or another field after that terminator is
invalid. Folded continuation lines and every malformed field line are also
invalid. Each nonempty line follows [HWEB35](HWEB35-http10-header-field-line-go.md),
including its RFC token name and opaque value octets.

## Parsing behavior

The parser advances one cursor from the beginning of the input. It locates a
CRLF from that cursor, forms the complete line only after confirming the
relative match fits in the remaining input, and delegates nonempty lines to
`ParseHTTP10HeaderFieldLine`. It returns the ordered slice only when it finds
the first empty line at the exact end of input. Any error returns nil instead
of accumulated fields.

The cursor only advances. The CRLF searches cover disjoint ranges, and each
field parser examines only its own line, so total scanning is linear in input
length. The returned field strings own their bytes through HWEB35's parser.
HWEB36 does not compare field names, normalize whitespace, combine duplicates,
interpret known fields, parse Content-Length, determine message framing, or
inspect a body.

## RFC 1945 context and scope

RFC 1945 section 4.1 defines a full request or response as a start line, zero
or more header fields, a blank line, and an optional entity body. Section 4.2
defines the field-line grammar. HWEB36 implements just the field block and
required terminating empty line. It does not parse the start line or body.
Section 4.2's semantics for field-name comparison and combining repeated
fields remain outside this structural profile. See
[RFC 1945](https://www.rfc-editor.org/rfc/rfc1945), sections 4.1 and 4.2.

The canonical vectors are
[`fixtures/historical-web-http10-header-block-v1/vectors.json`](fixtures/historical-web-http10-header-block-v1/vectors.json).
HWEB30 is the Python reference. HWEB35 parses each individual Go field line,
and HWEB34 parses the Go status line. HWEB36 composes field-line parsing
without changing those earlier profiles.
