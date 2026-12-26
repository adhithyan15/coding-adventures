### Added — the manifest's backend roster is checked against `Backend::ALL`

`mosaic-package-manifest` now refuses an unknown `backend` in a host entry and
cannot read this crate's `Backend` enum. `tests/manifest_backend_roster.rs`
fails if a backend's directory name, or `compose-android`, is missing from its
list. Test only; no builder behaviour changes.
