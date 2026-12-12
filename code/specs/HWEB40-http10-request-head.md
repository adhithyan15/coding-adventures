# HWEB40 — HTTP/1.0 request head (1996)

HWEB40 defines the Python profile `http-1.0-request-head-1996`. It composes
one HWEB08 HTTP/1.0 request line and one HWEB30 header block. It consumes one
exact request head in memory through the required blank line and excludes any
request body.

## API and result

```python
parse_http10_request_head(wire: bytes) -> Http10RequestHead

@dataclass(frozen=True, slots=True)
class Http10RequestHead:
    request_line: Http10RequestLine
    headers: tuple[Http10HeaderFieldLine, ...]
```

Only an exact built-in `bytes` input is accepted. A type mismatch raises
`TypeError`. Malformed or incomplete input raises `ValueError`, and no partial
request line or headers are returned. Direct construction accepts an exact
`Http10RequestLine`, an exact built-in tuple, and exact
`Http10HeaderFieldLine` members. It also requires the request-line fields to
satisfy HWEB08's closed method and target domains. The frozen result preserves
the validated HWEB08 line and the ordered HWEB30 field records.

## Exact request-head boundary

The complete input is one HWEB08 request line including CRLF, followed by one
complete HWEB30 header block:

```text
Request-Line *( HTTP-header ) CRLF
```

For example, `b"GET / HTTP/1.0\r\n\r\n"` is a complete full-request head with
no fields. The request line must include the exact `HTTP/1.0` token. The
header block must include its final empty-line CRLF, even when there are no
fields, and that CRLF must end the input. Missing line endings, malformed
headers, folded lines, extra blank lines, body bytes, and other suffixes are
rejected.

The parser finds the first CRLF and delegates the complete prefix through it
to `parse_http10_request_line`. It passes every remaining byte to
`parse_http10_header_block`, which requires the blank line at EOF. The request
head is complete only when that final blank-line CRLF is also the end of the
input. Any entity-body bytes or other suffix are rejected. HWEB40 does not
duplicate either component grammar. The parser is linear in the complete
input size and imposes no additional length cap.

The result preserves the request method and target as validated by HWEB08.
Header order, duplicate names, original spelling, and raw opaque value bytes
are preserved by HWEB30. HWEB40 does not compare or combine header names,
interpret fields, normalize whitespace, or expose a partial parse.

## Historical distinction and scope

RFC 1945 section 4.1 distinguishes a Simple-Request from a Full-Request. A
Simple-Request is only `"GET" SP Request-URI CRLF`, contains no headers, and
uses no version field. A Full-Request begins with the section 5.1 versioned
Request-Line, then zero or more headers, a blank line, and an optional entity
body. HWEB40 parses only the request head through its final blank line and
requires that CRLF to be the end of the input.

For example, the earlier HTTP/0.9 line `b"GET /\r\n"` is accepted by HWEB00,
while HWEB40 accepts `b"GET / HTTP/1.0\r\n\r\n"`. The HWEB40 call explicitly
selects the full-request profile; it does not infer a message form from the
bytes. RFC 1945 section 5.1 also defines the case-sensitive method and
Request-URI grammar. HWEB40 inherits HWEB08's deliberate subset of three
uppercase methods and an ASCII path alphabet rather than accepting every RFC
URI form.

RFC 1945 section 5.2 describes request header fields. Section 4.2 gives their
generic field-line grammar and ordering/combination discussion. HWEB40
preserves every HWEB30 header structurally and does not apply those semantics.
Content-Length interpretation, duplicate-field resolution, request body
framing, body bytes, sockets, and filesystem behavior are deferred to other
profiles. See [RFC 1945](https://www.rfc-editor.org/rfc/rfc1945), sections
4.1, 4.2, 5.1, and 5.2.

HWEB08 defines the request-line component and HWEB30 defines each header block.
HWEB29 defines the individual opaque field line. HWEB38's scalar
Content-Length parser does not change this profile's body-free boundary.

## Portable vectors

Vectors use
[`fixtures/historical-web-http10-request-head-v1/vectors.json`](fixtures/historical-web-http10-request-head-v1/vectors.json)
with `format: "historical-web-http10-request-head-v1"` and
`profile: "http-1.0-request-head-1996"`. Each `positive` entry contains an
`id`, complete `wire_hex`, decoded `method`, decoded `target`, and ordered
`headers` with `name_hex` and `value_hex`. Each `negative` entry contains an
`id` and complete `wire_hex`. `type_errors` records non-bytes JSON values for
parser type rejection. Direct-constructor type and member checks are covered
by Python tests because JSON cannot represent those Python classes.

## Verification goals

Check the empty header block, one field, and multiple ordered duplicate fields
with case and opaque bytes preserved. Compare each result component with the
public HWEB08 and HWEB30 parsers applied to the exact two slices. Reject a
HWEB00 Simple-Request, malformed or incomplete request lines, missing header
terminator, malformed or folded fields, an early blank line, a body, and any
suffix. Check exact-bytes input, direct-constructor types and nested domains,
and atomic errors. The first-CRLF split and HWEB30 blank-at-EOF rule should be
the complete composition boundary.
