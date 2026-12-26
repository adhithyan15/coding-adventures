# http1-client

`http1-client` is Venture's first concrete network transport. It composes the
existing `url-parser`, `tcp-client`, `http1`, and `http-core` packages into a
bounded synchronous HTTP/1.0 GET and URL-encoded POST client.

## What It Provides

- HTTP-only URL validation and origin-form request construction
- DNS/TCP connection and one-request-per-connection HTTP/1.0 exchange
- Content-Length, bodyless, and read-until-EOF response framing
- Relative 301/302 redirect following
- `application/x-www-form-urlencoded` POST bodies with explicit byte lengths
- Configurable connection, response-head, response-body, and redirect limits
- Structured errors for every transport stage

```rust,no_run
use http1_client::HttpClient;

let response = HttpClient::default().get("http://info.cern.ch/")?;
assert_eq!(response.head.status, 200);
println!("{} bytes from {}", response.body.len(), response.final_url);
# Ok::<(), http1_client::HttpClientError>(())
```

The client deliberately sends HTTP/1.0 with `Connection: close`. It flushes
the request and never half-closes the connection: a request is delimited by its
headers and `Content-Length`, and many servers treat an early FIN as the client
going away (see NET05). HTTPS,
cookies, caching, authentication, arbitrary request bodies, and HTTP/1.1 chunk decoding
remain outside this package.

## Injected Transport

The client reads and writes through two small traits, `Connector` and
`Connection`, and takes time from a third, `Clock`. `get` and `post_form` use
`TcpConnector` (the `tcp-client` package) and `SystemClock`; `get_with` and
`post_form_with` take any other implementation, such as a fake in a test.
`Connection` has no shutdown method, and its one read returns what has arrived.

```rust,no_run
use http1_client::{HttpClient, SystemClock, TcpConnector};

let client = HttpClient::default();
let response = client.get_with(&TcpConnector, &SystemClock::default(), "http://info.cern.ch/")?;
# Ok::<(), http1_client::HttpClientError>(())
```

## Limits and Refusals

The status line and `Content-Length` must be exactly formed; `1xx` interim
responses are skipped (at most 8) and `101` is refused; heads are limited to
64 KiB, bodies to 64 MiB, URLs to 64 KiB, and a whole call, redirects
included, to 300 seconds. Every setting has an accepted range that
`HttpClient::validate` enforces. See
[NET05](../../../specs/NET05-http1.0-client.md) and the contract
[`code/specs/http1-client.warrant`](../../../specs/http1-client.warrant).
CWE classes, exploit tests and fault injection:
[`http1-client.hardening.json`](../../../specs/http1-client.hardening.json).

The head is read as Chromium reads it: a bare CR ends a header line, folded
lines and white space before a colon are accepted, up to 4 bytes of blank lines
may precede the status line, and header bytes are ISO-8859-1. A NUL in a head,
or differing `Location` headers, refuse the response. NET05 has the parity table,
including where this client differs. Chunked bodies are not decoded, so a
response with both `Content-Length` and `Transfer-Encoding`, or with another
coding and no length, is refused too. A host is allow-listed before anything is connected: `A-Z a-z 0-9 . - _`, or
a bracketed IPv6 address. It is checked as `url-parser` hands it over, which
is not the text the caller typed: `url-parser` lowercases Unicode, so a caller
URL with U+212A (Kelvin sign) in the host reaches `k` (there is no IDNA or
UTS-46 processing), and it drops text after a bracketed host, a written port
included: `[::1]x:8080` is `[::1]` on port 80 (#21899). A
`Location` has no Unicode path: its non-ASCII bytes are percent-encoded first,
and `%` in a host is refused.

## Capabilities

`get` and `post_form` use DNS, TCP and the system clock, which
`required_capabilities.json` declares. `get_with` and `post_form_with` receive
them as arguments. Refuse a destination by wrapping the `Connector`: it sees
the host and port of every hop, redirects included.

The allow-list stops escapes and non-hostname characters, not other spellings
of one destination: `localhost.`, `2130706433` and `127.1` reach the connector
as written, and the system resolver reads the numeric ones as `127.0.0.1`. A
`Connector` enforcing an address policy must filter on **resolved addresses**,
and normalise trailing dots before comparing names.

`get_metered_with` also takes a `WorkMeter`, told how many head bytes each pass
of the head reader looks at. Tests use it to hold that work linear.

## Browser Integration

The returned body bytes can be parsed by `coding-adventures-html-parser`.
Image responses can be adapted to `html-to-paint::FetchedImage` by the Venture
host without coupling the protocol package to HTML or paint policy.

## Development

```bash
cargo test -p http1-client -- --nocapture
```
