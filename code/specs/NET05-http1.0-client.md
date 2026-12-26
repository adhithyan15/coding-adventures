# NET05 — HTTP/1.0 Client

## Overview

The HTTP/1.0 client is a thin orchestrator that wires together three
independent packages into a complete HTTP client. It does
almost nothing on its own. Instead, it sequences calls through a pipeline of
single-purpose packages, each handling one layer of the problem:

| Step | Package              | Responsibility                          |
|------|----------------------|-----------------------------------------|
| 1    | url-parser (NET00)   | Parse URL into scheme, host, port, path |
| 2    | tcp-client (NET01)   | Open a TCP socket to the server         |
| 3    | *(inline)*           | Write the HTTP request line + headers   |
| 4    | http1                    | Parse the response head and framing  |
| 5    | tcp-client               | Read the bounded response body       |

The current Rust implementation consolidates the original NET02–NET04 wire
pipeline behind the shared `http1` and `http-core` contracts. The older
component names below explain the educational decomposition; `http1-client`
uses the current package boundaries.

This is the unix-pipe philosophy made concrete: each package does one thing
well, and the client simply connects them in sequence.

## Where It Fits

```
┌──────────────────────────────────────────────────────────────────────┐
│                      Application Code                                │
│                  calls http1_client::get(url)                        │
└──────────────────────────┬───────────────────────────────────────────┘
                           │
┌──────────────────────────▼───────────────────────────────────────────┐
│                  HTTP/1.0 Client (NET05)                             │
│        bounded synchronous orchestration                             │
│                                                                      │
│  │url-parser│ → │tcp-client│ → │ http1 + http-core │             │
│  │  NET00   │   │  NET01   │   │ response framing  │             │
│  └──────────┘   └──────────┘   └───────────────────┘             │
└──────────────────────────────────────────────────────────────────────┘
```

NET05 is the first package in the networking stack where a user can make an
actual HTTP request with a single function call. Everything below it is
plumbing; this is the faucet.

### Dependency Tree

```
http1-client (NET05)
├── url-parser (NET00)
├── tcp-client (NET01)
├── http1
└── http-core
```

## Concepts

### 1. The Pipeline — Step by Step

This is the full journey of an HTTP/1.0 GET request. Every step maps to a
package boundary, so you can test and reason about each one independently.

```
User calls: http1_client::get("http://info.cern.ch/hypertext/WWW/TheProject.html")

Step 1: url-parser (NET00)
        "http://info.cern.ch/hypertext/WWW/TheProject.html"
        → Url { scheme: "http", host: "info.cern.ch", port: 80, path: "/hypertext/WWW/TheProject.html" }

Step 2: tcp-client (NET01)
        connect("info.cern.ch", 80, default_options)
        → TcpConnection (live socket)

Step 3: Write request
        TcpConnection.write_all(b"GET /hypertext/WWW/TheProject.html HTTP/1.0\r\nHost: info.cern.ch\r\nUser-Agent: Venture/0.1\r\n\r\n")
        TcpConnection.flush() — push the buffered request; no half-close

Step 4: tcp-client + http1
        Read bounded header lines through the blank-line terminator
        parse_response_head(&raw_head) → ResponseHead + BodyKind

Step 5: tcp-client
        BodyKind::ContentLength(n) → read exactly n bounded bytes
        BodyKind::UntilEof         → stream bounded chunks through clean EOF
        BodyKind::None             → empty body

Step 6: Redirect following (if status is 301 or 302)
        Extract Location header → resolve against base URL → go to Step 1
        Max 5 redirects to prevent infinite loops

Return: HttpResponse to caller
```

### 2. Request Construction

HTTP/1.0 requests are simple text. The client constructs them by string
formatting — no serialization library needed:

```
GET <path> HTTP/1.0\r\n
Host: <host>\r\n
User-Agent: Venture/0.1\r\n
Accept: */*\r\n
\r\n
```

The blank line (`\r\n\r\n`) terminates the headers and signals "no request
body." For GET requests, there is never a body.

### 3. Connection Lifecycle

HTTP/1.0 is one-request-per-connection. The full lifecycle is:

1. Open TCP connection
2. Send request
3. Flush the write buffer
4. Read the complete response
5. Connection closes (the client drops it once the response is read)

The client **never half-closes**: it does not send FIN before it has read the
response. The request is delimited by the blank line after its headers and, for
a POST, by `Content-Length`; `Connection: close` asks the server to close
afterwards and says nothing about the client's write half. The response is
delimited by its status and headers: no body, `Content-Length` bytes, or
everything up to the server's close. Servers that watch for client disconnect
treat an early FIN as an abort and drop the response. The same rule applies to
any later HTTP/1.x client.

There is no keep-alive, no pipelining, no multiplexing. One socket, one
request, one response, done. This simplicity is why we start with HTTP/1.0
rather than 1.1.

### 4. Redirect Following

Some URLs respond with a redirect instead of content. The HTTP/1.0 status
codes that trigger redirect following:

- **301 Moved Permanently** — the resource has a new canonical URL
- **302 Found** — the resource is temporarily at a different URL

Both include a `Location` header with the new URL. The client:

1. Extracts the `Location` header value
2. Resolves it against the base URL (the `Location` may be relative, e.g.,
   `/other-page` instead of `http://example.com/other-page`)
3. Starts the pipeline over from Step 1 with the new URL
4. Caps at 5 total redirects to prevent infinite loops

### 5. Why This Stays Small

Most complexity lives in the dependency packages:

- URL parsing? NET00 handles it.
- TCP sockets? NET01 handles it.
- HTTP syntax and semantic response heads? `http1` and `http-core` handle it.

The client sequences those components and owns only transport policy: bounds,
redirects, request metadata validation, and the HTTP/1.0 connection lifecycle.

## Public API

### Rust

```rust
/// An HTTP/1.0 client that orchestrates the current NET00–NET05 packages.
///
/// All configuration has sensible defaults. For most use cases, the
/// free function `get()` is sufficient — you only need `HttpClient`
/// if you want to customize timeouts, bounds, user-agent, or redirects.
pub struct HttpClient {
    /// TCP connect/read/write options.
    pub connect_options: tcp_client::ConnectOptions,

    /// Maximum number of redirects to follow before returning
    /// TooManyRedirects. Default: 5.
    pub max_redirects: usize,

    /// Hard response head and body bounds.
    pub max_head_bytes: usize,
    pub max_body_bytes: usize,

    /// The User-Agent header sent with every request.
    /// Default: "Venture/0.1".
    pub user_agent: String,

    /// 1xx responses accepted before the final one. Default: 8.
    pub max_interim_responses: usize,

    /// Deadline for the whole call, redirects included. Default: 300 s.
    pub total_timeout: Duration,
}

impl HttpClient {
    /// Create a new client with default settings.
    pub fn new() -> Self;

    /// Perform an HTTP/1.0 GET request.
    ///
    /// This runs the full pipeline: parse URL → connect → send request →
    /// parse a bounded response → follow redirects if needed.
    pub fn get(&self, url: &str) -> Result<HttpResponse, HttpClientError>;

    /// As `get` and `post_form`, over connections opened by `connector`.
    pub fn get_with(&self, connector: &dyn Connector, clock: &dyn Clock,
        url: &str) -> Result<HttpResponse, HttpClientError>;
    pub fn post_form_with(&self, connector: &dyn Connector, clock: &dyn Clock,
        url: &str, body: &[u8]) -> Result<HttpResponse, HttpClientError>;

    /// Refuse a setting outside its range (see Limits).
    pub fn validate(&self) -> Result<(), HttpClientError>;
}

/// The only operations the client needs from a byte stream. There is no
/// shutdown: a client written against this trait cannot half-close.
/// `read_chunk` returns what has arrived, at most `max_bytes`; empty means
/// end of stream.
pub trait Connection {
    fn write_all(&mut self, data: &[u8]) -> Result<(), TcpError>;
    fn flush(&mut self) -> Result<(), TcpError>;
    fn read_chunk(&mut self, max_bytes: usize) -> Result<Vec<u8>, TcpError>;
}

/// A monotonic clock. `SystemClock` is the implementation `get` and
/// `post_form` use.
pub trait Clock {
    fn now(&self) -> Duration;
}

/// Opens one `Connection` per request. `TcpConnector` is the `tcp-client`
/// implementation that `get` and `post_form` use.
pub trait Connector {
    fn connect(&self, host: &str, port: u16, options: &ConnectOptions)
        -> Result<Box<dyn Connection>, TcpError>;
}

/// Convenience function: perform a GET with default options.
///
/// Equivalent to `HttpClient::new().get(url)`.
pub fn get(url: &str) -> Result<HttpResponse, HttpClientError>;
```

### Error Types

Every error wraps the underlying package error so the caller can inspect
exactly what went wrong and at which pipeline stage:

```rust
pub enum HttpClientError {
    /// URL parsing failed (NET00).
    Url(url_parser::UrlError),

    /// TCP connection failed (NET01).
    Tcp(tcp_client::TcpError),

    /// HTTP response-head parsing failed.
    Http(http1::Http1ParseError),

    /// Followed too many redirects (default limit: 5).
    TooManyRedirects { limit: usize },

    /// Two `Location` headers that differ.
    MultipleLocation,

    /// A NUL byte in a response head.
    NulInResponseHead,

    /// The URL scheme is not "http". HTTPS is out of scope for NET05.
    UnsupportedScheme(String),

    /// A response exceeded the configured head or body bound.
    ResponseHeadTooLarge { limit: usize },
    ResponseBodyTooLarge { limit: usize },

    /// Also: InvalidConfig, UrlTooLong, InvalidStatusLine,
    /// InvalidContentLength, UnsupportedProtocolSwitch,
    /// TooManyInterimResponses, TransportOverrun, DeadlineExceeded,
    /// and the request-validation errors.
}
```

## Response Rules

* The status line is exactly `HTTP/1.x SP 3DIGIT`, followed by a space or the
  line end, with a status from 100 to 599.
* `Content-Length` is digits only and every repeat is identical (RFC 9112
  §6.3). Otherwise the response is refused.
* `1xx` responses other than 101 are read and discarded (RFC 9110 §15.2), at
  most `max_interim_responses` of them; all heads share `max_head_bytes`.
  `101` is refused: the client never sends `Upgrade`.
* The body is read in pieces of at most 8 KiB. A declared length allocates
  nothing up front, and a buffer the allocator will not grow is
  `OutOfMemory`.
* The head is read as Chromium reads it, with one meaning for each input:
  * The head **ends** at the first empty line: a line ends at LF, with or
    without one CR before it. A CR anywhere else does not end the head.
  * Within the head, every CR and every LF ends a **line**, alone or together,
    and empty pieces are ignored. So `X: a\rContent-Length: 1` sets the
    length, as it does in Chromium. (RFC 9112 §2.2 would have a bare CR
    refused or read as SP; this follows the browser.)
  * Up to 4 bytes of CR and LF before a status line are skipped, within the
    head limit.
  * An obsolete line fold becomes one SP in the value above it (§5.2), so it
    never names a header. A line that starts with white space and has no
    header above it is dropped.
  * SP and HTAB before the colon are removed. `Content-Length : 2` is a
    `Content-Length` both to framing and in the returned headers.
  * A name that is then not a token is dropped with its folds. A line with no
    colon, or an empty name, is skipped with its folds.
  * A NUL anywhere in a head, interim ones included, refuses the whole
    response (`NulInResponseHead`), as Chromium does; RFC 9110 §5.5 permits
    it. Other control bytes are kept: §5.5 lets a recipient retain them,
    Chromium does, and none can reach a request (URL and host checks refuse
    them).
  * Values and the reason phrase are ISO-8859-1: each byte is the `char` with
    the same code point. No header byte is refused for its encoding. (In the
    reason phrase the shared parser then collapses runs of white space, bytes
    0x85 and 0xA0 included, to one SP.)
* `Location` headers that differ are `MultipleLocation`, on any response. An
  empty `Location` is not a redirect. In a followed `Location`, each byte from
  0x80 up is percent-encoded.
* The host is held to an allow-list before anything is connected, for a
  caller's URL and for every redirect. A name or IPv4 address is only
  `A-Z a-z 0-9 . - _` (`_` because real names carry it and Chromium takes it);
  a bracketed host's inside must be an IPv6 address. Everything else is
  `InvalidHeaderValue` for `Host`. A deny-list is not enough: glibc reads DNS
  presentation escapes, so `git\hub.com` and `git\104ub.com` resolve as
  `github.com` while no name-based blocklist recognises them. The check sees
  the host as `url-parser` returns it, which lowercases Unicode first (a
  caller URL with U+212A, the Kelvin sign, connects to `k`), ends a bracketed
  host at `]` and drops text after it (`http://[::1]evil.test/` is `[::1]`, and
  `http://[::1]x:8080/` is `[::1]` on port 80, the written port lost),
  and does not read `\` as `/` as Chromium does (#21899).
* This client does not decode chunked bodies, and so refuses what it cannot
  frame: `Transfer-Encoding` with `Content-Length` is `InvalidContentLength`,
  a chunked body is `UnsupportedBodyFraming`, and any other coding on a body
  that would be read to end of stream is `UnsupportedTransferCoding`. This is
  stricter than a browser.
* Parse errors keep their variant and drop the quoted line, so server bytes do
  not reach logs.
* Without `Content-Length`, HTTP/1.0 cannot tell a cut body from a complete
  one.

## Chromium parity

Compared with the Chromium source, `main` at
`496fa8bdb2890e6b734d8099f98c323a3aa7ed16` (read 2026-12-26). Files are under
`net/http/`.

| Behaviour | Chromium (file, function) | This client |
|---|---|---|
| End of head: LF, optional CR, LF | `http_util.cc`, `LocateEndOfHeadersHelper` | same |
| `205 Reset Content` has no body, whatever `Content-Length` or `Transfer-Encoding` it declares | `http_stream_parser.cc`, `CalculateResponseBodySize` | same (both framings at once are refused, as on 204) |
| Bare CR ends a header line and the status line | `http_util.cc`, `AssembleRawHeaders` (tokenizes on CR and LF), `FindStatusLineEnd` | same |
| Obsolete fold joined with one SP | `http_util.cc`, `AssembleRawHeaders`, `IsLineSegmentContinuable` | same |
| Line without colon, empty name, non-token name skipped; SP and HTAB trimmed around name and value | `http_util.cc`, `HttpUtil::HeadersIterator::GetNext` | same |
| Up to 4 bytes before the status line | `http_util.cc`, `HttpUtil::LocateStartOfStatusLine` | CR and LF only; other junk refused (stricter) |
| No status line found | `http_stream_parser.cc`, `ParseResponseHeaders`: HTTP/0.9 | refused (stricter) |
| Status line spelling | `http_response_headers.cc`, `ParseVersion`, `ParseStatusLine`, `ParseStatus`: lenient, missing code is 200 | exact `HTTP/1.x 3DIGIT` (stricter) |
| NUL in the head | `http_response_headers.cc`, `HttpResponseHeaders::TryToCreate`: whole response refused | same, `NulInResponseHead` |
| Other control bytes in values | kept (`TryToCreate`, `HeadersIterator`) | same |
| Differing `Content-Length` | `http_stream_parser.cc`, `ParseResponseHeaders`, and `http_util.cc`, `HeadersContainMultipleCopiesOfField`: `ERR_RESPONSE_HEADERS_MULTIPLE_CONTENT_LENGTH` unless chunked | same, `InvalidContentLength`; refused when chunked too |
| `Content-Length: 2,2` | `http_response_headers.cc`, `AddHeaderContainingCommas`: two equal values, accepted | refused (stricter) |
| Unparseable or signed `Content-Length` | `http_response_headers.cc`, `GetInt64HeaderValue`: ignored, body read to close | refused (stricter) |
| `Transfer-Encoding` | `IsChunkEncoded`: chunked decoded on HTTP/1.1, trumps length | not decoded; refused |
| Differing `Location` | `ParseResponseHeaders`: `ERR_RESPONSE_HEADERS_MULTIPLE_LOCATION`; `IsNonCoalescingHeader` lists it | same, `MultipleLocation` |
| Differing `Content-Disposition` | `ParseResponseHeaders`: `ERR_RESPONSE_HEADERS_MULTIPLE_CONTENT_DISPOSITION` | **differs, more lenient:** not checked; the client does not act on the header |
| Empty `Location` | `http_response_headers.cc`, `IsRedirect`: not a redirect | same |
| Host characters | `url/url_canon_host.cc`: IDNA, percent-decoding and a list of forbidden code points | stricter in characters only: `A-Z a-z 0-9 . - _` or a bracketed IPv6 address. Unlike Chromium, numeric IPv4 forms (`2130706433`, `127.1`) and trailing dots are passed on as written, so a `Connector` enforcing an address policy must filter on resolved addresses and normalise trailing dots |
| Non-ASCII `Location` | `IsRedirect`, `base::EscapeNonASCII` | same; a non-ASCII host is refused, where Chromium applies IDNA |
| Redirect statuses | `IsRedirectResponseCode`: 301, 302, 303, 307, 308 | **differs:** 301 and 302; the others are returned to the caller |
| Head cut off by close | `http_stream_parser.cc`: parsed as far as it goes over `http:` | `IncompleteResponseHead` (stricter) |
| Body of a redirect | the redirect is taken from the head | **stricter:** read first, so a short or over-long one is an error |
| Head limit | `http_stream_parser.cc`, `kMaxHeaderBufSize` | 64 KiB by default, at most 1 MiB |

`tests/chromium_oracle.rs` restates the Chromium functions above and compares
the two readings of generated heads. A difference passes only if it has a name
there (`Stricter`), so a new one is a test failure until it is tracked here.

## Work meter

`get_metered_with` is `get_with` plus a `WorkMeter`, told how many head bytes
each pass of the head reader looks at, so that a test can hold that work linear
in what arrived (CWE-407). `NoMeter`, which does nothing, is what every other
entry point passes. The later single passes over a head are not reported.

## Limits

| Setting | Default | Accepted range |
|---------|---------|----------------|
| `max_redirects` | 5 | 0 to 20 |
| `max_head_bytes` | 64 KiB | 1 byte to 1 MiB |
| `max_body_bytes` | 64 MiB | 0 to 1 GiB |
| `max_interim_responses` | 8 | 0 to 32 |
| `user_agent` | `Venture/0.1` | at most 1024 bytes |
| `total_timeout`, connect, read and write timeouts | 300 s, 30 s | over 0, at most 1 h; read and write timeouts may not be absent |
| socket `buffer_size` | 8 KiB | 1 byte to 1 MiB |
| URL given, `Location`, and the resolved URL | | at most 64 KiB each |

The deadline is checked before every connect, write, flush and read, and each
socket timeout is cut to the time left at connect. It is not a hard bound,
because an operation under way can overrun it:

* **Connect.** Name resolution has no timeout (#23098), and `tcp-client` gives
  each resolved address the full connect timeout in turn: up to one timeout
  per address.
* **Write and flush.** The write timeout restarts after every partial write,
  so a peer that keeps accepting a few bytes can stretch one write to about
  one write timeout per byte of the request.
* **Read.** At most one read timeout.

The URL limit applies to the URL given, to each `Location`, and to the URL
each `Location` resolves to.

A URL whose fragment holds a C0 control or DEL is refused with
`InvalidRequestTarget`, whether the caller gave it or a redirect did. The
fragment is never sent, but it returns in `final_url`. The WHATWG URL parser
would strip tab and newline and percent-encode the rest; this client does not
rewrite URLs, so it refuses them.

## Capabilities

`get` and `post_form` resolve names, open TCP connections and read the
monotonic clock; `required_capabilities.json` declares this. `get_with` and
`post_form_with` receive all three. Where to connect is the injected
`Connector`'s decision: it sees the host and port of every hop.

The formal contract is [http1-client.warrant](http1-client.warrant). The
weakness classes, their exploit tests and the fault conformance are declared
in [http1-client.hardening.json](http1-client.hardening.json).

## Testing Strategy

### 1. Integration — Full Pipeline

Spin up a localhost `TcpListener` that serves a canned HTTP/1.0 response:
`"HTTP/1.0 200 OK\r\nContent-Length: 5\r\n\r\nhello"`. Call
`http1_client::get("http://127.0.0.1:<port>/")` and verify the returned
`HttpResponse` has status 200 and body `b"hello"`.

### 2. Redirect Following

Server returns `302 Found` with `Location: http://127.0.0.1:<port>/target`.
The `/target` endpoint returns `200 OK`. Verify the client follows the redirect
and returns the final 200 response.

### 3. Redirect Loop Detection

Server always returns `302 Found` pointing back to itself. Verify the client
returns `HttpClientError::TooManyRedirects` after 5 attempts.

### 4. Relative Redirect Resolution

Server returns `302 Found` with `Location: /other` (a relative path). Verify
the client resolves it against the original URL and follows it correctly.

### 5. No Content-Length (Read to End)

Server sends response headers without `Content-Length`, writes body bytes, then
closes the connection. Verify the client reads the complete body using the
read-to-end fallback strategy.

### 6. Connection Refused

Have an injected `Connector` fail the connect, and each later `Connection`
operation in turn. Verify the client returns `HttpClientError::Tcp`.

### 7. DNS Failure

Attempt to connect to `"nonexistent.invalid"`. Verify the client returns
`HttpClientError::Tcp` (DNS resolution is part of TCP connect).

### 8. Large Response

Server sends a 1 MB body. Verify the client receives the complete body without
truncation or corruption.

### 9. No Half-Close

A localhost server that treats read-EOF as a client abort closes without
answering if it sees EOF before it has written its response. The client must
still receive the response.

### 10. Real-World Smoke Test

`GET http://info.cern.ch/` — the first website ever published. Verify a 200
response with an HTML body. This test is `#[ignore]` by default (requires
network access) but runnable via `cargo test -- --ignored`.

## Scope

### In Scope

- HTTP/1.0 GET requests
- Request line and header construction
- Pipeline orchestration (`url-parser` → `tcp-client` → `http1`)
- Redirect following (301, 302) with configurable limit
- Configurable timeouts, bounds, redirect limit, and user-agent
- Error propagation from all pipeline stages

### Out of Scope

- POST, PUT, DELETE, or any method with a request body
- HTTP/1.1 (chunked encoding, persistent connections, pipelining)
- HTTPS / TLS — a future NET06 TLS package would slot between NET01 and NET02
- Cookies, authentication, caching
- Proxy support
- Connection pooling
- Async I/O
- Request body sending

### Future: HTTP/1.1 Client

A future `http1.1-client` would swap in `http1.1-lexer` / `http1.1-parser`
and add:

- **Chunked transfer encoding** — body arrives in length-prefixed chunks
  rather than a single Content-Length block
- **Persistent connections** — reuse the same TCP socket for multiple requests
  (keep-alive is the default in 1.1)
- **Host header requirement** — mandatory in 1.1 (we already send it, but 1.0
  servers may ignore it)
- **`Connection: close` signaling** — explicitly request one-shot behavior
  when keep-alive is not desired
