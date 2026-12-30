# PAPERS00 — Rust functional simulator package preflight

**Status:** bounded package-preparation work for the Manchester Baby and EDSAC
functional Rust crates. This document does not authorize publication or claim a
VER31 release tier.

**Packages:**

- `code/packages/rust/manchester-baby-simulator`
- `code/packages/rust/edsac-simulator`

## Purpose

Prepare two dependency-free functional simulator crates for later exact-artifact
release review. Keep the existing crate names, versions, public APIs, and
runtime dependency graphs. The gate-level companion crates and shared
`transistors` / `logic-gates` / `arithmetic` release closure are outside this
slice.

## Package contract

Each package manifest names its repository and its own README. A package
homepage points to that package directory on the repository's `main` branch.
Do not add a guessed or placeholder docs.rs URL; crates.io can link generated
API documentation by crate name.

Each package carries the repository MIT license text at `LICENSE`, and Cargo's
package artifact contains that file, the manifest, README, source, and
changelog. The migration from a monolithic changelog to `CHANGELOG.d/` must
round-trip byte-for-byte with the repository doc-shard splitter. Add the new
readiness entry only after the migration has its own commit.

## Verification

For each crate:

1. Run the existing locked `BUILD` recipe and `cargo test --locked` from the
   Rust workspace.
2. Build the locked `.crate` artifact offline in a unique temporary Cargo
   target directory, leaving the caller's environment unchanged. Derive the
   package name/version from Cargo metadata decoded as strict UTF-8. The
   caller's locale does not determine how Cargo output is read. Inspect the
   private archive to verify the license, README, changelog, manifest, and
   source, and enforce empty runtime and build dependency tables, including
   target-specific tables.
3. Safely unpack the private artifact outside the workspace and build a tiny
   downstream consumer in its own temporary target directory. Reject absolute,
   parent-traversal, drive, backslash, and resolved symlink-escape archive paths.
   This checks what a consumer installs, rather than resolving the source tree
   through a workspace path.
4. Read back the packaged README, license, and changelog shards from the artifact
   and compare them byte-for-byte to the committed package files.

These checks are packaging evidence only. VER31's other release floors,
including current F13 independent capability qualification, remain separate
and can still block publication. Crate-name reservation, registry ownership,
credentials, tags, uploads, and publishing are outside this work.
