# conduit

Rust-native Conduit web framework facade over `web-core`.

This is the Rust sibling of the Ruby, Python, Lua, TypeScript, and Elixir
Conduit ports. The lower HTTP engine still lives in `web-core`; this crate gives
Rust users the small framework-shaped API directly.

## Quick Start

```rust
use conduit::{html, Application, RequestExt, Server};

let mut app = Application::new();

app.before(|req| {
    if req.path() == "/down" {
        Some(conduit::halt(503, "Under maintenance"))
    } else {
        None
    }
});

app.get("/", |_| html("<h1>Hello from Conduit!</h1>"));

app.get("/hello/:name", |req| {
    let name = req.param("name").unwrap_or("world");
    conduit::text(format!("Hello {name}"))
});

let mut server = Server::bind("127.0.0.1", 3000, app)?;
server.serve()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

## API Surface

- `Application` — route registration, settings, before/after hooks, custom 404,
  custom 405, and panic recovery hooks
- `Server` — platform-native single-reactor server binding over `web-core::WebServer`
- `ShardedServer` — opt-in **parallel** server (WEB01a) over `web-core::ShardedWebServer`:
  `ShardedServer::bind(host, port, worker_count, app)` dispatches handlers across
  `worker_count` reactor shards so requests on different connections run
  concurrently (parallel *by connection*). Same surface and semantics as `Server`.
- `MailboxServer` — opt-in **parallel** server (WEB01b-2) over `web-core::MailboxWebServer`:
  `MailboxServer::bind(host, port, worker_count, app)` runs a single reactor that
  submits each request to a `worker_count`-thread pool (parallel *by request*), so
  even sequential keep-alive on one connection doesn't serialise behind the
  dispatcher. Cross-platform single `bind`, returns `std::io::Result`. Correct and
  in order for one-request-and-close and sequential keep-alive; pipelined gating is
  WEB01b-1b. `Server` (single reactor) stays the default.
- `RequestExt` — convenience accessors for route params, query params, and body text
- response helpers — `text`, `html`, `json`, `redirect`, `halt`, and explicit-status
  variants
- `escape_json_string` — tiny helper for dependency-free hand-built JSON

## Design

`conduit` deliberately does not fork routing, HTTP parsing, or lifecycle behavior.
It delegates those to:

- `web-core` for routing, request enrichment, hooks, and dispatch
- `embeddable-http-server` for HTTP/1 request/response framing
- `tcp-runtime` and `transport-platform` for native event-loop backends

The facade exists so Rust applications can use the same conceptual Conduit surface
without going through a language bridge or native extension.

## Development

```bash
bash BUILD
```

## Facing an untrusted network

`Server::bind` keeps lenient, long-standing behaviour. Where clients are not
trusted, opt in:

```rust
let policy = HttpPolicy { strict_framing: true, one_request_per_connection: true, ..HttpPolicy::default() };
let mut server = Server::bind_with_policy("0.0.0.0", 8080, HttpServerOptions::default(), policy, app)?;
server.set_connection_policy(ConnectionPolicy {
    max_connections_per_peer: Some(16),
    request_deadline: Some(Duration::from_secs(10)),
    write_deadline: Some(Duration::from_secs(30)),
    ..ConnectionPolicy::default()
});
```

`Server` runs handlers on one thread, so a handler must not block.
