# HWEB39 — HTTP/1.0 Content-Length value in Go

This profile ports HWEB38's `http-1.0-content-length-value-1996` to the Go
historical-web package. It interprets one already-extracted value as a
nonnegative byte count. It does not parse a field line or header block and
does not determine message framing.

## API

```go
func ParseHTTP10ContentLength(value []byte) (int64, error)
```

The function returns the parsed nonnegative length on success. A malformed
value or value outside the teaching range returns zero and a non-nil
`ErrInvalidHTTP10ContentLength`. The input slice is read without modification.
There is no encoder.

## Accepted value

RFC 1945 section 10.4 defines Content-Length as `1*DIGIT`, where `DIGIT` is
an ASCII decimal digit. HWEB39 trims only leading and trailing SP (`0x20`) and
HT (`0x09`) bytes from the supplied raw field value. The remaining bytes must
contain at least one ASCII digit and nothing else. Signs, internal whitespace,
decimal points, comma lists, and non-ASCII digits are invalid. Leading zeroes
are allowed and do not change the result. Arbitrarily many leading zeroes may
precede an in-range number.

The accepted range is zero through `math.MaxInt64`, inclusive. RFC 1945 allows
any Content-Length greater than or equal to zero. The signed 64-bit maximum is
an explicit teaching limit. The implementation accumulates digits in an
`int64` and checks `result <= (math.MaxInt64 - digit) / 10` before each
multiply-and-add. This prevents intermediate overflow, works independently of
the platform's `int` width, and does not require `strconv` parsing of the full
input. Runtime is linear in the supplied byte length.

## Historical context and limits

RFC 1945 section 10.4 defines Content-Length as a decimal number of octets and
requires a valid value for HTTP/1.0 requests carrying an entity body. For a
HEAD response it describes the body length that would have been sent for the
corresponding GET. HWEB39 parses only one scalar value. It does not identify
the source field name, resolve duplicates, parse a whole header, compare the
number with body bytes, choose request or response framing, or read an entity
body. See [RFC 1945](https://www.rfc-editor.org/rfc/rfc1945), section 10.4.

The canonical shared vectors are
[`fixtures/historical-web-http10-content-length-v1/vectors.json`](fixtures/historical-web-http10-content-length-v1/vectors.json).
HWEB38 is the Python reference and HWEB29 preserves the raw field value bytes
that may be passed to this parser after extraction.
