- New `Fetcher` trait, an object-safe face over `NetFetch::execute`, with a
  blanket implementation for every `NetFetch<R, T>`. The daemon holds an
  `Arc<dyn Fetcher>`, so its composition does not inherit the resolver and
  transport type parameters. An end-to-end test can pass a `NetFetch` over a
  fake resolver and transport, and the whole operation still runs.
  `Fetcher` is sealed, so `NetFetch` is its only implementation. A fetcher
  that skipped authorization would be a way to spend a lease anywhere, and
  sealing makes that impossible to write.

## 0.1.0 — Unreleased

