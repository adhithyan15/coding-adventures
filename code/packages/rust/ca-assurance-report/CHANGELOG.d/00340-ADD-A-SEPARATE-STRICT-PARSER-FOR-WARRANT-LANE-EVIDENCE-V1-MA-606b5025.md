- Add a separate strict parser for `warrant-lane-evidence-v1` manifests and
  the per-corpus consumer registry. This structural API does not run bindings,
  attest source/build/toolchain freshness, or change the Rust-only legacy loader.
