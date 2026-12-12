# Historical Web Twig test host

This test-only Cargo package runs HWEB24's checked-in Twig source through
`TwigVM::run` and compares each operation with an independent Rust byte oracle.
It is a verification host, not a second HTTP implementation or a TwigVM
runtime dependency. Its integration test replays the shared HWEB00 request and
response vectors, checks all one-byte values and bounded edges, and runs seeded
properties and mutations.

From `code/packages/rust`, run the ordinary bounded suite and lint with:

```sh
cargo test --locked -p historical-web-twig --test hweb24_http09
cargo clippy --locked -p historical-web-twig --all-targets -- -D warnings
cargo fmt --package historical-web-twig --check
```

The longer short-domain sweep is ignored during ordinary tests and Miri runs.
Run it explicitly when desired:

```sh
cargo +1.100.0 test --locked -p historical-web-twig --test hweb24_http09 exhaustive_short_domains -- --ignored --exact
```

That sweep checks 65,793 address candidates (empty, one-byte, and two-byte
values), each with request encoding and LF/CRLF parsing, and 65,793 response
bodies. It executes cases in batches of 64, compares each VM result separately
inside Twig with `equal?`, and returns a scalar mismatch sentinel to Rust.
Inputs and expected values are generated in memory; the test uses no sockets,
process launches, unsafe result traversal, or runtime file I/O.
