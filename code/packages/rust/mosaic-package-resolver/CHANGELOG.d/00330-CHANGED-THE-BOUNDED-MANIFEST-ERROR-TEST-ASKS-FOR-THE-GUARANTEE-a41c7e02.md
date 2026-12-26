### Changed — the bounded-manifest-error test asks for the guarantee, not the layer

`build_stores_a_bounded_manifest_error` (in `tests/contained_reads.rs`)
writes a dependency manifest that is one 200,000-byte line and checks that the
stored `BadDependencyManifest.error` is bounded. It used to also require this
crate's `… (N bytes omitted)` marker.

`mosaic-package-manifest` now quotes only a prefix of a bad line itself and
keeps every error to one line, so this crate's own cut no longer fires on that
input and the marker is absent, although the error is still short. The test
now asks for what a caller relies on: the error is within
`MAX_ERROR_DETAIL_BYTES`, is one line, names the syntax error and does not
carry the line. `bounded_detail`'s own cut is still tested directly, in
`src/lib.rs` and `tests/error_bounds.rs`. No library code changed.
