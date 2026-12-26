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
`Connection`. `get` and `post_form` use `TcpConnector` (the `tcp-client`
package); `get_with` and `post_form_with` take any other implementation, such as
a fake in a test. `Connection` has no shutdown method.

```rust,no_run
use http1_client::{HttpClient, TcpConnector};

let client = HttpClient::default();
let response = client.get_with(&TcpConnector, "http://info.cern.ch/")?;
# Ok::<(), http1_client::HttpClientError>(())
```

## Browser Integration

The returned body bytes can be parsed by `coding-adventures-html-parser`.
Image responses can be adapted to `html-to-paint::FetchedImage` by the Venture
host without coupling the protocol package to HTML or paint policy.

## Development

```bash
cargo test -p http1-client -- --nocapture
```
