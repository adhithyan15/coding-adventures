# HWEB30 — HTTP/1.0 header block (1996)

HWEB30 defines the Python profile `http-1.0-header-block-1996`:

```python
parse_http10_header_block(wire: bytes) -> tuple[Http10HeaderFieldLine, ...]
```

The parser accepts only an exact built-in `bytes` object. It returns the
ordered field-line values from HWEB29 as a tuple. Type mismatches raise
`TypeError`. Malformed or incomplete blocks raise `ValueError`. A failure
returns no partial fields.

## Exact block grammar

The complete input is zero or more HWEB29 field lines followed by one empty
line, with no bytes afterward:

```text
*( field-name ":" field-value CRLF ) CRLF
```

The final CRLF is required and terminates the block. The empty block is
exactly `b"\r\n"` and returns `()`. An empty byte string is incomplete and
raises `ValueError`. A nonempty block contains zero or more complete field
lines before the final empty line. Each field line is parsed by the HWEB29
`parse_http10_header_field_line` contract, including its exact token and
opaque-value octet rules.

The first empty line ends the block. Any bytes after it are invalid, including
another CRLF, a body, or another header line. A whitespace-only line is not an
empty line and is rejected as a malformed field line. A folded continuation,
a line without its CRLF, or any other malformed field line is invalid. The
parser consumes the entire input and returns the tuple only after finding
the block terminator at EOF.

## Result preservation and algorithm

The tuple preserves input order, duplicate field names, original name case,
and every field value byte. HWEB30 performs no field-name comparison,
semantic interpretation, whitespace normalization, duplicate combination,
or line folding. The values are opaque HWEB29 field-line records.

The parser advances one cursor from left to right. It locates each CRLF,
passes that complete line to HWEB29, and returns at the required final empty
line only when that terminator is the end of the input. The cursor never moves
backward and each byte is inspected a bounded number of times, for linear
time in the block length. The returned tuple is detached from the input buffer
through the immutable HWEB29 records.

## RFC 1945 context and scope

RFC 1945 section 4.1 defines a Full-Request and Full-Response as a start line,
zero or more header fields, and a blank line before an optional entity body.
Section 4.2 defines the HTTP header field line grammar. HWEB30 parses only the
field block and its required terminating empty line. It does not parse or
validate a request/status start line or any body bytes.

RFC 1945 section 4.2 describes field-name case-insensitivity and conditions
for semantically combining repeated field names. HWEB30 preserves all lines
structurally and leaves those decisions to future profiles. It does not parse
Content-Length or other framing fields, decide body length, handle transfer
semantics, access sockets or files, or provide a command-line interface. See
[RFC 1945](https://www.rfc-editor.org/rfc/rfc1945), sections 4.1 and 4.2.

HWEB29 is the parser for each individual field line. HWEB23 parses one
HTTP/1.0 status line. HWEB30 composes field-line parsing into a bounded block
without changing either earlier profile.

## Verification goals

Check the empty block, one and multiple fields, field order, duplicates,
original name case, opaque byte values, and the exact final blank line.
Reject empty input, incomplete fields, malformed fields, whitespace-only
lines, folded lines, early blank lines with trailing data, extra empty lines,
body bytes after the terminator, and non-exact wire types. Verify that any
error exposes no partial tuple. Compare field records directly with HWEB29's
public parser for every line in accepted block fixtures.
