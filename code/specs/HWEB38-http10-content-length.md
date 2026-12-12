# HWEB38 — HTTP/1.0 Content-Length value (1996)

HWEB38 defines the Python profile `http-1.0-content-length-value-1996`. It
interprets one already-extracted HTTP/1.0 Content-Length field value as a
nonnegative byte count. It does not parse a field line or header block and
does not determine message framing.

## API

```python
parse_http10_content_length(value: bytes) -> int
```

The function accepts only an exact built-in `bytes` value. A different type
raises `TypeError`. A malformed value or one beyond the teaching range raises
`ValueError`. The returned integer is the exact decimal count after the
profile's permitted outer whitespace handling.

## Accepted value

RFC 1945 section 10.4 defines the value as `1*DIGIT`, where `DIGIT` is an
ASCII decimal digit. HWEB38 first removes only leading and trailing SP (`0x20`)
and HT (`0x09`) bytes from the supplied raw field value. The remaining bytes
must contain at least one ASCII digit and nothing else. No internal whitespace,
sign, decimal point, comma, or non-ASCII digit is accepted. Leading zeroes are
permitted and do not change the numeric result. The input bytes are not
modified.

The accepted numeric range is zero through `2**63 - 1`, inclusive. RFC 1945
states that any Content-Length greater than or equal to zero is valid. HWEB38's
signed 64-bit maximum is an explicit teaching limit so the conversion has a
portable, bounded domain. A decimal spelling with more than 19 digits may
still be accepted when its additional digits are leading zeroes and its value
stays in range.

The implementation scans the trimmed digits from left to right. Before each
multiply-and-add step it checks whether the next digit would exceed the
maximum. This keeps intermediate values bounded and avoids Python's integer
string conversion digit limit. Runtime is linear in the supplied byte length.

## Historical context and limits

RFC 1945 section 10.4 defines `Content-Length` as a decimal number of octets
and requires a valid value for HTTP/1.0 requests that carry an entity body. It
also describes the value for a `HEAD` response as the length that would have
been sent for a corresponding `GET`. HWEB38 parses only the scalar value. It
does not identify which field name supplied the bytes, resolve duplicate
Content-Length fields, validate a whole header, compare the value with a body,
choose request or response framing, or read an entity body. Those decisions
belong to later profiles. See
[RFC 1945](https://www.rfc-editor.org/rfc/rfc1945), section 10.4.

The raw header parser [HWEB29](HWEB29-http10-header-field-line.md) preserves
field values including SP and HT. A caller may pass that value directly to
HWEB38, which trims only those two outer whitespace bytes. HWEB30 and HWEB31
preserve the same bytes structurally without interpreting them.

## Verification goals

Accept `0`, leading-zero spellings, optional surrounding SP/HT, the maximum
value, and arbitrary-length leading-zero prefixes whose numeric value remains
in range. Reject empty and whitespace-only values, signs, embedded whitespace,
non-ASCII digits, non-digits, and values one above the maximum. Check the
maximum boundary with digit-by-digit overflow witnesses and verify that long
inputs are processed without calling `int(value)` or relying on Python's
integer-string digit limit.
