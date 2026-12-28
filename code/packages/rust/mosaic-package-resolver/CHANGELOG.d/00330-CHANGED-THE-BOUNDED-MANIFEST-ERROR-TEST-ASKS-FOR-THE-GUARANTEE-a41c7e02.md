### Changed — the bounded-manifest-error test asks for the guarantee, not the layer

`build_stores_a_bounded_manifest_error` (in `tests/contained_reads.rs`)
writes a dependency manifest that is one 200,000-byte line and checks that the
stored `BadDependencyManifest.error` is bounded. It also required this crate's
`… (N bytes omitted)` marker, and so it failed on main.

The test came with the resolver's contained reads (#22770). The manifest
crate's change that refuses unknown keys (#22961) was built at the same time
and makes its own syntax error short: an excerpt, not the whole line. Each
passed alone; after both merged, this crate's own cut no longer fires on that
input, so the marker is absent although the error is still within the bound.

The test now asks for what a caller relies on: the error is within
`MAX_ERROR_DETAIL_BYTES` and names the syntax error. `bounded_detail`'s own
cut is still tested directly, in `src/lib.rs` and `tests/error_bounds.rs`. No
library code changed.
