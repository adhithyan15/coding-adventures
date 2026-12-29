### Changed — register five wasm crate changelogs for sharding

Split the `CHANGELOG.md` of `code/packages/rust/wasm-execution`,
`wasm-validator`, `wasm-wast-parser`, `wasm-module-encoder` and `iir-to-wasm`
into `CHANGELOG.d/`, before the GC `struct.set`/`struct.get_u` renumbering adds
an entry to each, so concurrent changes add separate files.
