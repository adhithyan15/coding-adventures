---
category: Rust
---

# Generate lockfile re-resolves dependencies even when a trusted lockfile is present

The installed-codec diagnostic created a fresh external validation workspace
then ran `cargo generate-lockfile --offline`. Resolution refused a cached,
yanked serde version selected by the host validation tools. Copying the
monorepo lockfile and repeating `generate-lockfile` still re-resolved it:
that command is not a way to preserve an existing trusted dependency closure.

Seed a separately recorded validator lock from the trusted tool closure and
allow only the necessary local-root adjustment, verifying that registry package
identities/checksums remain a subset of the trusted lock. Subsequent validation
must use `--locked`. `cargo metadata --no-deps` can inspect the root without
resolving the graph; its success alone does not prove the validation target
builds. Capture failed subprocess stderr before cleaning private staging, so
dependency setup failures are not confused with installed-API test results.
