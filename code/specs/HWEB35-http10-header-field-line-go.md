# HWEB35 — HTTP/1.0 header field-line slice in Go

This profile ports HWEB29's `http-1.0-header-field-line-1996` to the Go
historical-web package. It parses one exact field line in memory. Field
interpretation, header blocks, framing, network access, and filesystem access
remain outside this slice.

## API and result

```go
type HTTP10HeaderFieldLine struct {
    Name  string
    Value string
}

func ParseHTTP10HeaderFieldLine(wire []byte) (HTTP10HeaderFieldLine, error)
```

A successful result preserves the original field-name spelling and every
value byte. The Go strings are detached from the caller's mutable input slice
and may contain non-UTF-8 octets. The parser does not modify the input. A
malformed or out-of-profile line returns a zero `HTTP10HeaderFieldLine` and a
non-nil `ErrInvalidHTTP10HeaderFieldLine`. It returns no partial result and
there is no encoder in this profile.

## Exact line grammar

The complete input is exactly one physical field line:

```text
field-name ":" field-value CRLF
```

The first colon is the delimiter. The name is nonempty. A value may be empty,
so `X:\r\n` is valid. The first value byte is immediately after the colon.
`X:word\r\n` is valid even though RFC 1945 section 4.2 describes a customary
space after the colon. A leading space, tab, or any other accepted value byte
is retained as value data. Additional colons belong to the value.

A field name is a nonempty ASCII RFC 1945 token. Each name byte is in
`0x21..0x7e` and is not an RFC `tspecial`:

```text
( ) < > @ , ; : \\ " / [ ] ? = { }
```

SP and HT are excluded by the byte range. Colon is excluded from a name and
is therefore the unique first delimiter. All remaining name characters,
including original letter case, are preserved exactly. The parser does not
compare or normalize field names.

A value byte is HT (`0x09`) or in `0x20..0xff` except DEL (`0x7f`). This
allows spaces, tabs, trailing whitespace, additional colons, and high bytes.
Other control bytes are rejected. CR and LF cannot occur inside the value.
The only CRLF is the exact terminal pair, and extra lines or trailing bytes
are invalid. Folded continuation lines are not accepted.

The shortest accepted line is four bytes, `X:\r\n`. The parser checks this
minimum width and the terminal CRLF before finding the first colon and
constructing any field slices. It validates name bytes as ASCII token
characters and shares HWEB34's byte-for-byte RFC TEXT predicate for the
opaque value. Scanning is linear in the line length.

## RFC 1945 context and scope

RFC 1945 section 2.2 defines `CHAR`, `CTL`, `TEXT`, `token`, and `tspecials`.
Section 4.2 defines `HTTP-header = field-name ":" [ field-value ] CRLF`,
`field-name = token`, and `field-value = *( field-content | LWS )`. The field
value can be empty and the grammar does not require a space after the colon.
HWEB35 follows that grammar, including the admitted HT and high-octet data,
without implementing optional CRLF folding. See
[RFC 1945](https://www.rfc-editor.org/rfc/rfc1945), sections 2.2 and 4.2.

This profile parses one field line only. It does not interpret known fields,
compare names, combine duplicates, process continuation lines, determine
message framing, or parse a header block. See [HWEB29](HWEB29-http10-header-field-line.md)
for the Python reference and portable vectors, [HWEB34](HWEB34-http10-status-line-go.md)
for the shared Go RFC TEXT predicate, and [HWEB23](HWEB23-http10-status-line.md)
for the earlier status-line profile.
