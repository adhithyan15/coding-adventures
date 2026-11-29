# HWEB24 — bounded HTTP/0.9 profile in Twig

HWEB24 implements a bounded, pure source-level subset of HWEB00's HTTP/0.9
request and response byte behavior in Twig. The profile identifier is
`http-0.9-twig-bounded`. Its implementation is the independent Twig source
module `code/packages/twig/historical-web/http09.tw`, executed by the Rust
TwigVM. The module does not call a host parser or perform I/O.

## Public source API

The module exports four functions. Each accepts and returns a proper Twig list
whose members are integers; byte values are integer octets.

```text
http09-encode-request(address) -> result
http09-parse-request(wire) -> result
http09-encode-response(body) -> result
http09-parse-response(wire) -> result
```

Every result is a proper integer list. `[0]` reports failure. `[1, ...payload]`
reports success, with the payload following the tag. Request operations carry
the address or complete request wire as payload. Response operations carry the
body bytes. Thus `[1]` is the successful encoding or parsing of an empty
response. The tagged representation keeps success and failure unambiguous while
using only homogeneous lists.

An input that is not a proper list of Twig integers, contains an integer outside
the tagged integer domain, or violates an operation's byte or profile bounds
returns `[0]`. No partial payload is returned. Booleans and other non-integer
Twig values are not octets. Improper lists are rejected. The functions do not
raise a profile error value or expose host exceptions as part of this contract.

## Bounded byte contract

Every operation accepts at most 256 content bytes. The complete request wire
therefore has at most 262 bytes (`GET`, one SP, address, and CRLF). The address
is nonempty and each byte must be printable ASCII from `0x21` through `0x7e`.
Request encoding emits exactly `GET SP address CRLF`. Request parsing accepts
exactly `GET SP address LF` or `GET SP address CRLF`; it returns the address
without the terminator. It does not trim or normalize address bytes.

Response encoding and parsing are identity operations on at most 256 ASCII
bytes, each in `0x00` through `0x7f`; all accepted bytes, including CR, LF, and
NUL, are preserved exactly. The response can be empty. This is a bounded
completed-body value; the source profile does not implement connection-close
transport or infer a boundary from a live stream.

The request wire's 262-byte maximum follows from the 3-byte `GET`, one SP,
maximum 256-byte address, and two-byte canonical CRLF. Parsed LF-only requests
are one byte shorter. Address and response caps apply to content, not framing.

## Implementation constraints and scope

The source traverses each input list linearly with a fixed small amount of
recursive state. It checks lengths against the caps before producing output,
and builds result lists by consing into a bounded accumulator and reversing
once. It does not use repeated list indexing or repeated append. This keeps
source-level work linear and bounded by the profile sizes. The Rust TwigVM's
general instruction, recursion, and storage limits remain additional runtime
constraints, not substitutes for these profile limits.

The public boundary intentionally maps malformed lists, out-of-domain tagged
integers, non-octet values, invalid request syntax, and over-limit values to
the same `[0]` result. It does not preserve original input paths or return a
diagnostic offset. It has no CLI, sockets, HTTP/1.0, headers, status lines,
HTML parsing, or host-language delegation. HWEB00 remains the broader canonical
contract; this profile implements the bounded byte subset stated above.

See [HWEB00](HWEB00-historical-web.md) for the original HTTP/0.9 contract and
[HWEB21](HWEB21-historical-web-support.md) for the implementation map.
