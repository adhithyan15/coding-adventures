# HWEB29 — HTTP/1.0 header field-line slice (1996)

HWEB29 defines the Python profile `http-1.0-header-field-line-1996`. Its
public API is:

```python
parse_http10_header_field_line(wire: bytes) -> Http10HeaderFieldLine

@dataclass(frozen=True, slots=True)
class Http10HeaderFieldLine:
    name: bytes
    value: bytes
```

The parser accepts only an exact built-in `bytes` object. Direct construction
of the value object accepts only exact built-in `bytes` for both fields. Type
mismatches raise `TypeError`. Malformed lines and invalid field values raise
`ValueError`. The object validates its fields and is immutable. The parser
returns the original field-name spelling and field-value octets without
normalization. No result wrapper or partial parse is returned.

## Exact one-line grammar

The complete input is one HTTP header field line:

```text
field-name ":" field-value CRLF
```

The first colon is the delimiter. A field name is nonempty. No bytes may
precede the name or follow the single terminal CRLF. The complete value may be
empty, so `X:\r\n` is valid. The first value byte is immediately after the colon.
Thus `X:word\r\n` is accepted under the ABNF even though RFC 1945 section 4.2's
preceding prose describes a customary SP after the colon. `X: word\r\n`
preserves that leading SP as value data. The parser does not trim, unfold, or
otherwise interpret the value.

`field-name` is an ASCII RFC 1945 `token`: one or more US-ASCII `CHAR` octets
excluding CTLs and the exact `tspecials` set:

```text
( ) < > @ , ; : \ " / [ ] ? = { } SP HT
```

The colon cannot occur in the name, so the first colon is its unique boundary.
All other allowed name bytes are retained exactly, including original letter
case. Field names are case-insensitive for HTTP semantics, but HWEB29 does
not compare names or change their spelling.

The value is opaque field content. Each value octet must be HT (`0x09`) or a
byte from `0x20` through `0xff` except DEL (`0x7f`). This admits SP, HT,
trailing whitespace, additional colons, and high bytes without text decoding.
Other control octets are rejected. CR or LF is not permitted inside the
value. The only CRLF is the exact final terminator, and any extra line or
trailing byte makes the input invalid. Consequently this API accepts one
physical field line and rejects folded continuation lines.

The parser finds the delimiter and validates the name and value fields in
linear time without converting them to text. A `str` input, a bytes subclass,
and every other non-exact bytes value raise `TypeError` before wire validation.
Direct `Http10HeaderFieldLine` construction checks the exact types of both
fields before validating either field's contents, matching HWEB23's type-error
precedence.

## RFC 1945 context and scope

RFC 1945 section 2.2 defines `CHAR`, `CTL`, `TEXT`, `token`, and `tspecials`.
It defines `TEXT` as any octet except CTLs, while including LWS. HWEB29 permits
HT as LWS but does not implement the optional CRLF folding portion of LWS.
Section 4.2 defines
`HTTP-header = field-name ":" [ field-value ] CRLF`, `field-name = token`,
and `field-value = *( field-content | LWS )`. The field-value production
permits an empty value and does not require a space adjacent to the colon,
which this profile follows over the prose's customary-space description. The
RFC also describes multiple same-name fields and semantic field contents.
Those rules do not combine lines in HWEB29. See
[RFC 1945](https://www.rfc-editor.org/rfc/rfc1945), sections 2.2 and 4.2.

This profile parses one field line in memory. It does not interpret known
field names, compare names, combine duplicates, parse continuation lines,
determine message framing, process headers as a block, access sockets or
files, or define a command-line interface. Those behaviors require separate
profiles. HWEB23 parses a status line and provides the same byte predicate for
RFC `TEXT` reason data. HWEB29 may reuse that private predicate without
changing HWEB23's API or implementation.

## Verification goals

Check every possible single octet in the field-name position against the
ASCII token rule and every possible single octet in a value against the value
octet rule. Exercise empty and adjacent values, original name case, leading
and trailing SP/HT, high bytes, value colons, and exact byte preservation.
Reject empty names, each tspecial in a name, non-ASCII names, interior CR/LF,
every disallowed control and DEL, missing terminators, extra terminators,
folded lines, and trailing bytes. Verify exact-type errors for wire and both
direct fields, including that all field type checks precede content checks.
Compare the value predicate across all 256 octets with HWEB23's RFC `TEXT`
predicate.
