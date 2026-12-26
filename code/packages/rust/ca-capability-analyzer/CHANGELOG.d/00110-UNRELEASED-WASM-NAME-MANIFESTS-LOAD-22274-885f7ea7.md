## Unreleased - `wasm/<name>` manifests load (#22274)

- A manifest may name its package `wasm/<name>` as well as `rust/<name>`, as the
  schema already allows. The two Mosaic WebAssembly wrappers declare `wasm/…`, so
  the analyzer refused to load their manifests (exit `2`).
