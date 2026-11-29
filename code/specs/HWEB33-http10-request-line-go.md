# HWEB33 — HTTP/1.0 request-line slice in Go

This profile ports HWEB08's `http-1.0-request-line-1996` teaching subset to
Go. It consumes or emits one exact request line in memory. Headers, bodies,
responses, sockets, URLs, and proxy routing remain outside this slice. The
existing HWEB00 HTTP/0.9 functions retain their behavior.

## API and errors

```go
type HTTP10RequestLine struct {
    Method string
    Target string
}

func ParseHTTP10RequestLine(wire []byte) (HTTP10RequestLine, error)
func EncodeHTTP10RequestLine(method, target string) ([]byte, error)
```

`ParseHTTP10RequestLine` accepts the complete wire line as bytes. On success,
its result contains the exact ASCII method and target. Those strings own their
contents independently of the input slice. The input is never modified.

`EncodeHTTP10RequestLine` validates the method and target, then returns a fresh
byte slice containing the canonical wire line. It does not retain or modify
caller data. Both functions return the zero `HTTP10RequestLine` or `nil` bytes
and a non-nil `ErrInvalidHTTP10RequestLine` on malformed or out-of-profile
input. Callers may use `errors.Is` with that sentinel. The API performs no
network or filesystem I/O and does not split on arbitrary whitespace, normalize
URLs, or decode percent escapes.

## Accepted line grammar

The entire byte slice is exactly:

```text
method SP target SP "HTTP/1.0" CRLF
```

`SP` is the single byte `0x20`. `CRLF` is exactly `0x0d 0x0a`. No leading or
trailing bytes, extra spaces, additional lines, headers, or body are accepted.
The method is exactly one of uppercase `GET`, `HEAD`, or `POST`. Method
casing is significant.

This parser follows the single-SP Request-Line generation grammar in RFC 1945
section 5.1. Appendix B separately recommends tolerant operational servers
accept any amount of SP or HT between fields. This profile does not implement
that tolerant parsing recommendation.

The target is a nonempty absolute path. It begins with `/`, and every byte is
an ASCII letter, digit, `/`, `.`, `_`, or `-`. The root path `/` is valid.
Queries, percent escapes, parameters, fragments, absolute URIs, and other URI
characters are outside this profile even though RFC 1945 permits broader
Request-URI forms. Parsing and encoding use the same closed method and target
domains. Accepted target bytes are ASCII, so their spelling is preserved
exactly.

## Historical context and limits

RFC 1945 section 5.1 defines a Request-Line as `Method SP Request-URI SP
HTTP-Version CRLF` and excludes CR or LF except for the final CRLF. Section
5.1.1 lists the case-sensitive GET, HEAD, and POST methods along with extension
methods. Section 5.1.2 permits an `absoluteURI` or `abs_path`, depending on
request context. This profile keeps the framing and these three methods while
choosing a deliberately small ASCII path alphabet.

HTTP/0.9's simple request is only `GET SP document-address CRLF`; it has no
version field and only GET. HWEB33 requires the explicit `HTTP/1.0` token and
also accepts HEAD and POST. It stops at the request line, leaving the following
header section in RFC 1945 section 5.2 to later profiles. See
[HWEB08](HWEB08-http10-request-line.md) for the Python reference and
[HWEB00](HWEB00-historical-web.md) for the earlier HTTP/0.9 wire contract.
The complete historical protocol is in [RFC 1945](https://www.rfc-editor.org/rfc/rfc1945).
