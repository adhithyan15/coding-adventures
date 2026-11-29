# Run Cargo workspace commands from the owning workspace root

This repository has multiple Rust workspaces; the repository root and `code/`
are not necessarily Cargo workspace roots. Find the manifest that owns the
selected package and run workspace-level Cargo commands from that directory.
For `smart-home-integration-catalog`, that manifest is
`code/packages/rust/Cargo.toml`.
