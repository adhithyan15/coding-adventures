# HWEB34 — HTTP/1.0 status-line slice in Go

This profile ports the `http-1.0-status-line-1996` slice from HWEB23 to the
Go historical-web package. It parses or emits one exact status line in memory.
The caller interprets status codes. Headers and response bodies are handled by
other profiles. HWEB00, HWEB08, and HWEB23 keep their existing contracts.

## API and errors

```go
type HTTP10StatusLine struct {
    StatusCode int
    Reason     string
}

func ParseHTTP10StatusLine(wire []byte) (HTTP10StatusLine, error)
func EncodeHTTP10StatusLine(statusCode int, reason string) ([]byte, error)
```

The parser accepts the complete wire line as bytes. A successful result
contains the status as an integer and the reason as a Go string that preserves
every input byte, including non-UTF-8 high octets. The reason string is
independent of the caller's mutable input slice. Parsing never modifies that
slice.

The encoder returns a freshly allocated byte slice with the canonical line.
It does not retain the input string. Both functions return the zero
`HTTP10StatusLine` or nil bytes and a non-nil `ErrInvalidHTTP10StatusLine` for
malformed or out-of-profile data. Callers can compare the error with
`errors.Is`. No network or filesystem I/O is performed.

## Exact line format

The complete input and output are exactly:

```text
"HTTP/1.0" SP 3DIGIT SP reason CRLF
```

`SP` is the single byte `0x20`, and `CRLF` is exactly `0x0d 0x0a`. Version
spelling is case-sensitive. The status field has exactly three ASCII decimal
digits and its numeric value is between 100 and 599 inclusive. Reserved 1xx
syntax and unrecognized extension values in that range are accepted. No status
registry is consulted. Values `000`–`099` and `600`–`999` are outside this
teaching profile.

The second structural SP is mandatory even for an empty reason. For example,
`HTTP/1.0 204 \r\n` has an empty reason, while `HTTP/1.0 204\r\n` is invalid.
The reason begins immediately after that separator. Leading and trailing SP or
HT within the reason are preserved as data.

Reason bytes may be HT (`0x09`) or `0x20` through `0xff` except DEL (`0x7f`).
This preserves high octets without UTF-8 decoding. Other control bytes,
including CR and LF, are invalid, so the only CRLF is the final terminator.
Trailing bytes, extra lines, headers, and bodies are rejected.

The parser checks the minimum complete width before fixed-position access. It
requires the exact version prefix, validates the three digit bytes and range,
checks the required status separator and final CRLF, then validates the reason
bytes. The encoder performs the same range and reason checks and emits exactly
three decimal digits with the exact version, spaces, and terminator.

## Historical context and limits

RFC 1945 section 6.1 defines `Status-Line = HTTP-Version SP Status-Code SP
Reason-Phrase CRLF` and excludes CR or LF except for the terminal CRLF. Section
6.1.1 defines the three-digit code and extension-code syntax. Section 2.2
allows HT and non-control `TEXT` octets while excluding other control bytes and
DEL. High octets remain data. The 100–599 range is a deliberate teaching
restriction. See [RFC 1945](https://www.rfc-editor.org/rfc/rfc1945), sections
2.2 and 6.1–6.1.1.

Appendix B recommends tolerant operational clients accept flexible SP or HT
spacing. This deterministic profile follows the exact single-SP grammar.
HWEB34 consumes one exact line only; header fields and entity processing are
outside its scope. See [HWEB23](HWEB23-http10-status-line.md) for the Python
reference and portable vectors, [HWEB33](HWEB33-http10-request-line-go.md) for
the separate Go request-line profile, and [HWEB00](HWEB00-historical-web.md)
for the earlier HTTP/0.9 contract.
