# Historical Web

Python reference for `http-0.9`, the 1991 CERN wire protocol, the
`http-1.0-request-line-1996` and `http-1.0-status-line-1996` slices, and
`html-tags-1992`, a markup profile based on the archived 1992 HTML Tags
document. The wire codec handles bytes in memory. HTML parsers take characters
and return ordered trees of elements and text. `parse_html2_paragraphs_1995`
adds a separately versioned, text-only HTML 2.0 slice for `P` and `H1`,
following RFC 1866's optional paragraph end tag and required H1 end tag rules.
Unsupported markup raises `ValueError`; it is not a general SGML or browser
parser.

`parse_html2_lists_1995` adds a second, separately versioned HTML 2.0 slice
for one text-only `UL` or `OL` list. The root needs a matching end tag and at
least one `LI`. An item end tag may be explicit or omitted before the next
item or list end. The scanner recognizes only the six fixed UL/OL/LI tag
forms, with ASCII case folding and no tag whitespace or attributes. Items
contain text only, with no nested markup. ASCII separator whitespace outside
the root is discarded. Item text is preserved without trimming or collapsing,
CRLF becomes LF, and the archived `&lt;`, `&gt;`, and `&amp;` references decode
once. Non-string input raises `TypeError`; malformed or unsupported markup
raises `ValueError`. See the
[HWEB26 contract](../../../specs/HWEB26-html2-lists-1995.md) for exact tag
forms, whitespace ownership, and all boundary rules. This narrow profile
follows [RFC 1866](https://www.rfc-editor.org/rfc/rfc1866) §§5.6.1–5.6.2
and §9.1's UL/OL/LI tag-minimization rules without changing HWEB00's 1992
recovery behavior or HWEB06's P/H1 parser.

`parse_html2_document_shell_1995` adds a text-only document-shell profile. It
requires exactly one explicitly written TITLE while inferring omitted HTML,
HEAD, and BODY containers. It returns the `html/head/title` and `html/body`
tree shape, preserves title and body text, normalizes CRLF, and decodes the
archived entities once. This is a narrow shell demonstration, not full SGML
conformance or a general HTML parser. Its tag omission rules follow RFC 1866
[§§5.1–5.3 and §9.1](https://www.rfc-editor.org/rfc/rfc1866).

```python
from historical_web import parse_html2_document_shell_1995, parse_html_tags_1992

source = "<TITLE>Early Web</TITLE>A &amp; B"
document = parse_html2_document_shell_1995(source)
html = document[0]
head, body = html.children
title = head.children[0]
assert (html.tag, head.tag, title.tag, body.tag) == (
    "html",
    "head",
    "title",
    "body",
)
assert title.children == ["Early Web"]
assert body.children == ["A & B"]

# HWEB00 keeps the title and following text at the top level.
legacy = parse_html_tags_1992(source)
assert [(node.tag, node.children) for node in legacy if hasattr(node, "tag")] == [
    ("title", ["Early Web"])
]
assert legacy[-1] == "A & B"

print("shell:", html.tag, head.tag, title.tag, body.tag)
print("title:", title.children[0])
print("body:", body.children[0])
```

Expected output:

```text
shell: html head title body
title: Early Web
body: A & B
```

The source above is accepted by HWEB28, which infers all three containers.
HWEB00 returns `[Element('title', children=['Early Web']), 'A & B']` instead.
XML01 requires explicit, well-formed, matching wrappers: it rejects that
omitted-shell source and accepts
`<html><head><title>Early Web</title></head><body>A &amp; B</body></html>`.
XML01's tree details are distinct from HWEB28's text profile.

```python
from historical_web import (
    Http10RequestLine,
    Http10StatusLine,
    decode_http09_response,
    encode_http09_request,
    encode_http10_request_line,
    encode_http10_status_line,
    parse_html2_lists_1995,
    parse_html2_paragraphs_1995,
    parse_http10_request_line,
    parse_http10_status_line,
    parse_html_tags_1992,
)

request = encode_http09_request("/index.html")
assert request == b"GET /index.html\r\n"

line_bytes = encode_http10_request_line("HEAD", "/index.html")
assert line_bytes == b"HEAD /index.html HTTP/1.0\r\n"
assert parse_http10_request_line(line_bytes) == Http10RequestLine(
    method="HEAD", target="/index.html"
)

status_wire = b"HTTP/1.0 200 OK\r\n"
assert parse_http10_status_line(status_wire) == Http10StatusLine(200, b"OK")
assert encode_http10_status_line(200, b"OK") == status_wire
assert decode_http09_response(b"HTTP/1.0 200 OK\r\n") == "HTTP/1.0 200 OK\r\n"

# In a network client these bytes would be read until the server closes TCP.
response = b"<TITLE>Early Web</TITLE><UL><LI>HTTP<LI>HTML</UL>"
title, topics = parse_html_tags_1992(decode_http09_response(response))
assert title.children == ["Early Web"]
assert [item.children for item in topics.children] == [["HTTP"], ["HTML"]]

paragraphs = parse_html2_paragraphs_1995(
    "<H1>Early Web</H1><P>First paragraph<P>Second paragraph"
)
assert [node.tag for node in paragraphs] == ["h1", "p", "p"]
assert paragraphs[1].children == ["First paragraph"]

# HTML 2.0 lists contain LI elements. Their end tags are optional, but the
# outer UL/OL end tag is required by this profile.
unordered_source = "<UL><LI>One<LI>Two</UL>"
unordered = parse_html2_lists_1995(unordered_source)
assert [item.children for item in unordered[0].children] == [["One"], ["Two"]]

# HWEB00 recognizes UL and implies the first LI's end at the next LI, so this
# supported unordered-list example has the same Element tree in both profiles.
assert unordered == parse_html_tags_1992(unordered_source)

ordered_source = "<OL><LI>One<LI>Two</OL>"
ordered = parse_html2_lists_1995(ordered_source)
assert ordered[0].tag == "ol"
assert [item.children for item in ordered[0].children] == [["One"], ["Two"]]

# HWEB00 does not know OL: it skips that tag and keeps the recognized LI roots.
old_ordered = parse_html_tags_1992(ordered_source)
assert [node.tag for node in old_ordered] == ["li", "li"]

# The archived entity decoder runs once, so `&amp;lt;` remains the text `&lt;`.
entity_list = parse_html2_lists_1995("<UL><LI>A&amp;lt;B</UL>")
assert entity_list[0].children[0].children == ["A&lt;B"]
```

The [HWEB26 list vectors](../../../specs/fixtures/historical-web-html2-lists-v1/vectors.json)
stay separate from the existing
[HWEB00 vectors](../../../specs/fixtures/historical-web-v1/vectors.json).

Omitted item end tags show how HTML used SGML minimization. HWEB06 is P/H1-only
and rejects list markup. Repository [XML01](../../../specs/XML01-xml-parser.md)
requires case-sensitive, matching explicit end tags: it accepts
`<ul><li>One</li><li>Two</li></ul>` but rejects HWEB26's omitted-`</LI>`
example. XML01 also rejects `<ul><LI>One</li></ul>` because the names differ
in case. The
[historical specification](../../../specs/HWEB00-historical-web.md) traces
that relationship and defines the recovery rules for this teaching profile.
The [HTML 2.0 paragraph slice](../../../specs/HWEB06-html2-paragraph-slice.md)
is a separate profile: HTML 2.0 P elements contain text, unlike the 1992
archive's empty paragraph marker. It keeps CRLF normalization and source text
preservation distinct from SGML record handling and display whitespace rules.
The [HTTP/1.0 request-line slice](../../../specs/HWEB08-http10-request-line.md)
accepts only uppercase `GET`, `HEAD`, or `POST`, a restricted ASCII absolute
path, the exact `HTTP/1.0` token, and terminal CRLF. It does not parse headers
or bodies and does not change the earlier HTTP/0.9 API.
The [HTTP/1.0 status-line slice](../../../specs/HWEB23-http10-status-line.md)
parses one exact status line with a required phrase separator and preserves
reason bytes. On the same ASCII bytes, `decode_http09_response` treats the
line as opaque HTTP/0.9 response content while `parse_http10_status_line`
returns status 200 and reason `b"OK"`; profile choice supplies the meaning.

`parse_http10_header_field_line` is a separate, byte-preserving profile for
exactly one HTTP/1.0 header field line. It returns a frozen
`Http10HeaderFieldLine(name: bytes, value: bytes)`. The name is a nonempty
ASCII RFC 1945 token. The value is opaque: permitted whitespace, high bytes,
and inner colons are preserved exactly, with no decoding or trimming. The
complete wire line has one terminal CRLF, and malformed input raises
`ValueError`; non-exact bytes types raise `TypeError`.
The parser and direct value-object construction require exact built-in `bytes`
types. Direct construction applies the same field validation, and the value
object is immutable.

RFC 1945 §§2.2 and 4.2 define the field syntax as `field-name ":"
[field-value] CRLF`. The colon is adjacent to the optional value in the
grammar, so `X:word\r\n` is valid even though §4.2's prose says a space
customarily follows it. If present, the space is data: `X: word\r\n` has the
value `b" word"`. This profile does not interpret fields or define message
framing, header blocks, folding, or sockets.

```python
from historical_web import (
    decode_http09_response,
    parse_http10_header_field_line,
)

# With the 1991 profile, every response byte is opaque body content.
wire = b"X: word\r\n"
assert decode_http09_response(wire) == "X: word\r\n"

# With HWEB29, the same bytes are one HTTP/1.0 field line.
field = parse_http10_header_field_line(wire)
assert (field.name, field.value) == (b"X", b" word")

# Preserve high bytes, HT, trailing whitespace, and colons in the value.
opaque = parse_http10_header_field_line(b"X-Test:\xff:\t \r\n")
assert opaque.name == b"X-Test"
assert opaque.value == b"\xff:\t "
```

The profile follows [RFC 1945 §§2.2 and 4.2](https://www.rfc-editor.org/rfc/rfc1945)
for the one-line grammar and token/octet rules. It does not combine repeated
fields, parse folded lines, or process headers as a message.

`parse_http10_header_block` composes HWEB29 field-line parsing for one complete
HTTP/1.0 header block. It returns an ordered tuple of immutable
`Http10HeaderFieldLine` records. Duplicate names, original name spelling, and
raw value bytes remain separate and unchanged. The block ends at exactly one
empty CRLF line. The empty block is `b"\r\n"`; missing or extra terminators,
malformed lines, and trailing body bytes are rejected atomically. This profile
does not parse a start line or entity body, combine fields, or interpret
message framing.

```python
from historical_web import (
    Http10HeaderFieldLine,
    decode_http09_response,
    parse_http10_header_block,
)

assert parse_http10_header_block(b"\r\n") == ()

block = (
    b"Warning: first\r\n"
    b"warning: second: detail \t\r\n"
    b"\r\n"
)
fields = parse_http10_header_block(block)
assert fields == (
    Http10HeaderFieldLine(b"Warning", b" first"),
    Http10HeaderFieldLine(b"warning", b" second: detail \t"),
)

# HWEB00 treats these exact bytes as an HTTP/0.9 response body.
assert decode_http09_response(block) == block.decode("ascii")
```

RFC 1945 §§4.1–4.2 describe the header block's position after a start line
and before an optional entity body, with each field using its own field-line
grammar. HWEB30 parses only that block and its final empty line. See the
[HWEB30 contract](../../../specs/HWEB30-http10-header-block.md).

`parse_http10_response_head` composes an HWEB23 status line and an HWEB30
header block into a frozen `Http10ResponseHead(status_line, headers)`. Its
headers are the ordered tuple of HWEB29 field records. The input must include
the status-line CRLF and the header block's required final empty CRLF at EOF.
No body bytes are accepted or returned. Errors expose no partial result.

```python
from historical_web import (
    Http10HeaderFieldLine,
    Http10ResponseHead,
    Http10StatusLine,
    decode_http09_response,
    parse_http10_response_head,
)

wire = (
    b"HTTP/1.0 200 OK\r\n"
    b"X-Trace: first\r\n"
    b"X-Trace:second: detail\r\n"
    b"\r\n"
)
head = parse_http10_response_head(wire)
assert head == Http10ResponseHead(
    Http10StatusLine(200, b"OK"),
    (
        Http10HeaderFieldLine(b"X-Trace", b" first"),
        Http10HeaderFieldLine(b"X-Trace", b"second: detail"),
    ),
)

# Profile choice changes how these same ASCII bytes are treated.
assert decode_http09_response(wire) == wire.decode("ascii")
```

The head ends at the empty line. Even though RFC 1945 Full-Response can have
an entity body after it, HWEB31 rejects any bytes after the head. The caller
chooses the response profile explicitly. HWEB31 does not guess whether bytes
are a Simple-Response body or a Full-Response head, interpret status meaning,
combine duplicate headers, or determine body framing. Its composition follows
[RFC 1945 §§4.1, 6, and 6.1](https://www.rfc-editor.org/rfc/rfc1945).

Run `sh BUILD` to check the reference on Unix, or run `BUILD_windows` commands
in `cmd.exe` on Windows. Future ports can replay the same
[language-neutral vectors](../../../specs/fixtures/historical-web-v1/vectors.json).

The BUILD check also runs the bounded VER05c/VER06d assurance suite: independent
wire acceptance/output models, generated omitted-`LI` semantics, and an
instrumented 2,048-iteration campaign over the HWEB00 public exports. Its
contract,
explicit limits, and evidence boundary are recorded in
[HWEB01](../../../specs/HWEB01-historical-web-assurance.md).

## HTTP/1.0 Content-Length value

`parse_http10_content_length` interprets one already-extracted HWEB29 field
value as a nonnegative byte count. It accepts only exact built-in `bytes`.
Only outer SP and HT are removed. The remaining bytes must be one or more ASCII
digits. Leading zeroes are allowed, and the input is not modified. The teaching
range is zero through `2**63 - 1`, inclusive. RFC 1945 allows any nonnegative
value, so this fixed-width ceiling is a profile limit rather than a protocol
limit.

```python
from historical_web import (
    parse_http10_content_length,
    parse_http10_header_field_line,
)

# HWEB29 retains the raw field value, including the surrounding SP and HT.
field = parse_http10_header_field_line(b"Content-Length: \t00042 \t\r\n")
length = parse_http10_content_length(field.value)
assert field.value == b" \t00042 \t"
assert length == 42

maximum = parse_http10_content_length(b"9223372036854775807")
assert maximum == 2**63 - 1
print("content length:", length)
print("teaching maximum:", maximum)
```

Expected output:

```text
content length: 42
teaching maximum: 9223372036854775807
```

RFC 1945 §10.4 describes Content-Length as a decimal octet count and says a
HEAD response's value is the length that would have been sent for the
corresponding GET. HWEB38 only parses a scalar value. It does not identify the
field name, resolve duplicates, validate a header block, compare against a
body, or select request/response framing. Those framing rules belong to later
profiles. See [RFC 1945 §10.4](https://www.rfc-editor.org/rfc/rfc1945) and the
[HWEB38 contract](../../../specs/HWEB38-http10-content-length.md).

## HTTP/1.0 request head

`parse_http10_request_head` composes one complete HWEB08 request line and one
complete HWEB30 header block. The request-line CRLF is followed immediately by
the header block. That block must end in its required blank-line CRLF, which
must also end the input. The frozen result contains the validated request line
and ordered headers. Duplicate names, original spelling, and raw value bytes
remain separate. Body bytes and any other suffix are rejected.

```python
from historical_web import (
    parse_http09_request,
    parse_http10_request_head,
)

# HTTP/0.9 Simple-Request has no version token or headers.
assert parse_http09_request(b"GET /\r\n") == "/"

# HWEB40 explicitly parses the HTTP/1.0 Full-Request head through its blank line.
wire = b"GET / HTTP/1.0\r\nHost:one\r\nhOST:two\r\n\r\n"
head = parse_http10_request_head(wire)
assert (head.request_line.method, head.request_line.target) == ("GET", "/")
assert [(field.name, field.value) for field in head.headers] == [
    (b"Host", b"one"),
    (b"hOST", b"two"),
]

# The head API ends at the blank line. It does not consume a request body.
try:
    parse_http10_request_head(wire + b"body")
except ValueError:
    pass
else:
    raise AssertionError("expected bytes after the head to be rejected")

print("request:", head.request_line.method, head.request_line.target)
print("ordered headers:", len(head.headers))
```

Expected output:

```text
request: GET /
ordered headers: 2
```

RFC 1945 §4.1 distinguishes the headerless HTTP/0.9 Simple-Request from the
versioned Full-Request, which has a request line, headers, a blank line, and
optional entity body. HWEB40 consumes only the head through the blank line.
It does not parse body bytes, determine framing, resolve duplicate fields, or
interpret Content-Length. Its request-line subset follows RFC 1945 §5.1 and
its header structure follows §§4.2 and 5.2. See
[RFC 1945 §§4.1, 4.2, 5.1, and 5.2](https://www.rfc-editor.org/rfc/rfc1945),
the [HWEB40 contract](../../../specs/HWEB40-http10-request-head.md), and the
[canonical vectors](../../../specs/fixtures/historical-web-http10-request-head-v1/vectors.json).
HWEB08 supplies the request-line parser, while HWEB30 supplies the complete
header-block parser.

## HTML 2.0 decimal character references

`decode_html2_decimal_references_1995` is a text transformation based on RFC
1866's HTML document character positions. It recognizes `&#` followed by one
or more ASCII decimal digits. A semicolon is consumed when present. Without a
semicolon, the reference may end only at input end or before a character
outside the SGML name-continuation set `[A-Za-z0-9.-]`. Only assigned positions
9, 10, 13, 32–126, and 160–255 are accepted. All other source text is copied
unchanged. The transform decodes once and does not tokenize markup or normalize
newlines.

```python
from historical_web import decode_html2_decimal_references_1995

source = "&#65 hello | &amp; | &#x41; | &#38;#60;"
result = decode_html2_decimal_references_1995(source)
assert result == "A hello | &amp; | &#x41; | &#60;"
assert decode_html2_decimal_references_1995("&#255;") == "ÿ"

# A letter immediately after a missing semicolon makes the boundary ambiguous.
try:
    decode_html2_decimal_references_1995("&#65x")
except ValueError:
    pass
else:
    raise AssertionError("expected ambiguous reference to be rejected")

print(result)
```

Expected output:

```text
A hello | &amp; | &#x41; | &#60;
```

RFC 1866 §§3.2.1, 9.5, and 13 define numeric-reference recognition, SGML
name continuation, and the assigned HTML document positions. The output from
`&#38;#60;` stays literal `&#60;` because emitted text is not scanned again.
This profile leaves named references such as `&amp;` and hexadecimal-looking
`&#x41;` unchanged. It is a text decoder, not an HTML parser. See
[RFC 1866](https://www.rfc-editor.org/rfc/rfc1866) and the
[HWEB42 contract](../../../specs/HWEB42-html2-decimal-references-1995.md).

The repository XML01 parser follows XML's distinct character-reference
grammar. A checked comparison decodes `&#60;` to `<` in both profiles, while
XML01 also accepts hexadecimal `&#x1F680;` and decimal `&#128640;` as 🚀.
HWEB42 preserves the hexadecimal spelling and rejects 128640 because it is
outside its 1995 document set. At a missing-semicolon boundary, HWEB42 accepts
`&#65 suffix` as `A suffix`, while XML01 rejects it. See
[XML01](../../../specs/XML01-xml-parser.md) for that separate grammar.
