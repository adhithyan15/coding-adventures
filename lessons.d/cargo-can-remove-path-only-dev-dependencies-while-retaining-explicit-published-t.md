---
category: Workspace & package metadata
---

# Cargo can remove path-only dev dependencies while retaining explicit published test targets

An actual `cargo package --locked --no-verify -p wasm-leb128` succeeded, yet
the normalized archive manifest had no dev dependencies and still named the
runtime/Warrant integration test targets. Cargo removed their path-only,
unversioned dev dependencies while shipping the test sources. A successful
archive creation was not proof that every shipped target could be built.

Inspect the normalized manifest and exact member list, then compile the
exported targets in the intended environment. Define validation-only tooling
separately from the pure library export; do not solve missing host-test tooling
by adding ambient host authority or runtime dependencies to the codec. Track
metadata, target/source correspondence and installed-API validation as part of
the export contract (VER35 issue #21172). `--no-verify` packaging is diagnostic,
never a release qualification.
