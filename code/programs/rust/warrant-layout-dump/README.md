# warrant-layout-dump

Records what the Rust Warrant reader (`rust/warrant-grammar`) says about each
input in the shared
[`warrant-layout-v1`](../../../specs/fixtures/warrant-layout-v1/README.md)
fixtures. For each input it records either a source or layout error, or every
token. The independent Go reader,
[`go/warrant-syntax`](../../../packages/go/warrant-syntax/README.md), must give
the same answers ([VER04z](../../../specs/VER04z-warrant-go-front-end.md) §4).

```sh
cargo run --release              # rewrite expected.json
cargo run --release -- --check   # fail if expected.json is stale (what BUILD runs)
```

## Why a separate program

Many crates depend on `rust/warrant-grammar`. If this tool were an example
inside that crate, every change to it would re-test all of them. As its own
program, it is re-run when `warrant-grammar` changes, because it depends on
it, and when the fixtures change, through the build tool's input map. Nothing
else is affected.

## Safety

- Inputs are read with `warrant-grammar`'s `read_fixture`, which refuses
  symlinks and non-regular files and caps each read at 256 KiB.
- The directory listing is capped at 1,024 entries and sorted by byte order,
  so the output never depends on listing order.
- The JSON is written by hand with fixed keys, so it is byte-stable and
  needs no serializer.
