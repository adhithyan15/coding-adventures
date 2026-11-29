# HWEB31 — HTTP/1.0 response head (1996)

HWEB31 defines the Python profile `http-1.0-response-head-1996`:

```python
parse_http10_response_head(wire: bytes) -> Http10ResponseHead

@dataclass(frozen=True, slots=True)
class Http10ResponseHead:
    status_line: Http10StatusLine
    headers: tuple[Http10HeaderFieldLine, ...]
```

The parser accepts only an exact built-in `bytes` object. It returns one
validated HWEB23 status line and the ordered HWEB30 header tuple. Type
mismatches raise `TypeError`; malformed heads raise `ValueError`. A failure
does not expose a partial status or header tuple.

Direct construction of `Http10ResponseHead` accepts only an exact
`Http10StatusLine` for `status_line` and an exact built-in `tuple` for
`headers`. Every tuple member must be an exact `Http10HeaderFieldLine`.
Construction checks all outer field types before checking tuple members.
The nested status and field-line value types already validate their own data.
The result is immutable at each level.

## Exact response-head boundary

The complete input is one Status-Line followed by one complete HWEB30 header
block:

```text
Status-Line *( HTTP-header ) CRLF
```

The status line includes its own CRLF. The header block includes the required
empty-line CRLF, even when it contains no fields. For example,
`b"HTTP/1.0 200 OK\r\n\r\n"` is a complete empty-header response head. No
bytes may follow the final empty line. A body, extra line, or other suffix is
rejected. An absent status-line CRLF or an incomplete header block is also
rejected.

The parser finds the first CRLF and passes the complete prefix through that
CRLF to HWEB23's `parse_http10_status_line`. It passes every remaining byte to
HWEB30's `parse_http10_header_block`, which requires the final empty line at
the end of its input. Both parsers therefore consume the complete response
head. The complete operation is linear in input size and imposes no additional
length cap. HWEB31 does not duplicate either line grammar.

The returned status preserves its original reason bytes. Header records
preserve order, duplicate names, original name spelling, and raw values. No
case folding or semantic interpretation occurs.

## RFC 1945 context and deliberate limit

RFC 1945 section 4.1 defines Full-Response as a Status-Line, zero or more
header fields, a blank line, and an optional Entity-Body. Sections 6 and 6.1
define response status codes and the Status-Line syntax. HWEB31 parses exactly
the head through the blank line and requires the supplied input to end there.
It does not accept or return an entity body. It uses HWEB23's teaching status
range of 100 through 599, including reserved 1xx syntax and unrecognized
three-digit extension codes.

The caller selects this Full-Response-head profile explicitly. RFC 1945's
Simple-Response has no status line or headers and consists only of an optional
entity body. HWEB31 does not infer Simple-Response versus Full-Response from
the bytes.

HWEB31 does not determine status meaning, interpret header fields, combine
duplicates, parse Content-Length, determine body framing, consume body bytes,
access sockets or files, or provide a command-line interface. HWEB23 validates
the status line, and HWEB30 validates the header block. See
[RFC 1945](https://www.rfc-editor.org/rfc/rfc1945), sections 4.1, 6, and 6.1.

## Verification goals

Check a head with no headers, one header, and multiple ordered duplicate
headers. Confirm exact reason and field bytes survive composition. Reject a
missing or malformed status line, missing header terminator, malformed or
folded fields, extra blank lines, body bytes, and any suffix after the block.
Check exact-byte input types and direct result-constructor types, including
tuple member types and type-error precedence. Compare HWEB31 results against
the public HWEB23 and HWEB30 parsers applied to their respective input slices.
