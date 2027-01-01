- **Contract Warrant documents (#22593).** The reporter accepts the same two document paths per
  package as `EvidenceBindingFile::validate_paths`, through the shared `is_package_spec_path`:
  `code/specs/<p>.warrant` and `code/specs/contracts/<p>/<p>.warrant`. `Evidence::load` requires the
  manifests to name exactly the `spec` line of `evidence.bindings` (without bindings, the top-level
  file only); `validate_host_snapshot` accepts either shape for its caller-trusted path. The package
  id for lane lookup now comes from the package directory name, not from stripping the spec path.
  `effect_certificate.json` regenerated (only `source_digest`).
