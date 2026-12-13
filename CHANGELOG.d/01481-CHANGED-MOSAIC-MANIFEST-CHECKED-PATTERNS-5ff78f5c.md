### Changed Mosaic manifest shape checks to bounded SafeX patterns

The six fixed patterns for package/component names and host asset/effect paths
are compiled once through `regex-engine::checked` and run with finite compile
and per-field match limits. Shape mismatches retain their field-specific
errors; compile failures and match budget exhaustion propagate as distinct
`ManifestError` variants. The runtime third-party `regex` dependency is
replaced by the local engine; `regex` remains dev-only for an end-of-input
compatibility oracle. This integrates the checked engine at one manifest
boundary; the old regex engine was already non-backtracking.

Refreshed 25 standalone Mosaic Cargo locks for the new transitive local
`regex-engine` dependency; all pinned registry package versions remain
unchanged.
