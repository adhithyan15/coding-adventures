# HWEB23 — HTTP/1.0 status-line slice (1996)

This profile adds one complete HTTP/1.0 Status-Line to the Python historical-web
reference. Its identifier is `http-1.0-status-line-1996`. Each call parses or
emits one exact line in memory. Status interpretation belongs to the caller;
header and body handling are future profiles. HWEB00 and HWEB08 retain their
separate contracts.

## Public API and value types

`historical_web` exports the immutable value type and two functions:

```python
parse_http10_status_line(wire: bytes) -> Http10StatusLine
encode_http10_status_line(status_code: int, reason: bytes) -> bytes

@dataclass(frozen=True, slots=True)
class Http10StatusLine:
    status_code: int
    reason: bytes
```

The parser accepts only an exact built-in `bytes` object. The encoder accepts
only an exact built-in `int` for `status_code` and exact built-in `bytes` for
`reason`; `bool`, integer subclasses, and bytes subclasses are rejected with
`TypeError`. Direct construction of `Http10StatusLine` applies the same exact
field-type and value checks. Malformed wire and values outside this teaching
profile raise `ValueError`. The value is frozen and preserves the reason bytes
exactly. No exception is wrapped in a result object.

## Exact line format

The complete input and output are exactly:

```text
"HTTP/1.0" SP 3DIGIT SP reason CRLF
```

`SP` is byte `0x20`; `CRLF` is exactly `0x0d 0x0a`. The version spelling is
case-sensitive. The status is exactly three ASCII decimal digits and its value
must be in the inclusive teaching range 100 through 599. This profile accepts
the reserved 1xx class and any otherwise unrecognized three-digit extension
code in that range; it does not maintain a registry of known status codes.
Codes `000` through `099` and `600` through `999` are rejected as outside this
profile even though the RFC's `3DIGIT` syntax can spell them.

The second structural SP is required even when the reason is empty. Thus
`HTTP/1.0 204 \r\n` has an empty reason, while `HTTP/1.0 204\r\n` is malformed.
The exact `HTTP/1.0` token and first separator are also required; there is no
implicit whitespace splitting or trimming. The first byte after the required
status separator begins the reason. A reason may itself begin with SP or HT;
those bytes are preserved as phrase content rather than folded or normalized.

Reason bytes may be HT (`0x09`) or any byte from `0x20` through `0xff` except
DEL (`0x7f`). This admits non-UTF-8 high bytes and preserves all accepted bytes
without text decoding. Other control bytes, including CR and LF, are rejected.
Consequently the only CRLF in the input is the final terminator. Bytes after
that terminator are rejected; no headers, extra lines, or trailing bytes are
consumed. Bytes before the final CRLF belong to the reason phrase according to
this line-only grammar; the API does not infer or parse a following body.

The encoder validates exact argument types, then the status range and reason
alphabet, and emits the canonical version, structural spaces, decimal
three-digit status, reason bytes, and final CRLF. The parser validates the
complete exact line and returns the three-digit status as an integer and the
reason as its original byte sequence.

## RFC 1945 context and limits

RFC 1945 section 6.1 defines `Status-Line = HTTP-Version SP Status-Code SP
Reason-Phrase CRLF` and excludes CR or LF except for the final CRLF. Section
6.1.1 defines a three-digit code, makes `extension-code = 3DIGIT`, and describes
reason text as `TEXT` excluding CR and LF. Section 2.2 defines `TEXT` as
non-control octets, including LWS; HT is therefore allowed, while other CTLs
and DEL are not. High octets are data and are not decoded as UTF-8. See
[RFC 1945](https://www.rfc-editor.org/rfc/rfc1945), sections 2.2 and 6.1–6.1.1.
The profile's 100–599 code range is a deliberate teaching limit, while still
accepting reserved 1xx syntax and extension codes without a status registry.

RFC 1945 Appendix B recommends operational clients tolerate deviations in a
Status-Line, including any amount of SP or HT between fields. This isolated
profile follows the single-SP grammar for a deterministic teaching API and
does not implement that tolerant mode. For example, a HT where the structural
version/code SP is required is rejected; HT after the required status SP is
part of the reason and is preserved.

This profile uses no socket or network access and has no command-line
interface. Header or entity processing, reason-phrase lookup, and
full-response parsing belong to later profiles. The earlier HTTP/0.9 wire
behavior is specified by [HWEB00](HWEB00-historical-web.md);
the separate HTTP/1.0 request-line slice is [HWEB08](HWEB08-http10-request-line.md).

## Portable vectors

Status-line vectors use
[`fixtures/historical-web-http10-status-line-v1/vectors.json`](fixtures/historical-web-http10-status-line-v1/vectors.json) with
`schema_version: 1` and `profile: "http-1.0-status-line-1996"`. `accepted`
entries contain `id`, integer `status_code`, hexadecimal `reason_hex`, and
hexadecimal complete `wire_hex`. `invalid_wire` entries contain `id` and
complete `wire_hex`. `invalid_status_codes` is an array of integer values
passed to the encoder with a valid empty reason. `invalid_reason_hex` is an
array of hex byte strings passed to the encoder with status 200. Exact-type
refusals—including booleans, integer subclasses, and bytes subclasses—are
checked directly in Python because JSON does not preserve those Python types.
