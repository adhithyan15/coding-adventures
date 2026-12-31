- **Safe lane artifact loader** (WD-004b1, VER04i 8.2).  New `lane_loader` module (library only; no CLI or
  report change, those are WD-004b2): `read_repo_file` (bounded, lexically contained in the host path flavour,
  every symbolic link refused, regular files only), `lexical_containment` (the lane runners' shared rule, both
  flavours), `canonical_json` and `labels_manifest_digest` (`toolchain.version` blanked, name kept; reproduces the
  Python, TypeScript and Go runners' `manifest_sha256`), `parse_domain_labels` (closed schema, labels re-derived from
  domain descriptors), `load_lane` and `load_active_lanes` (registry join, raw digests of spec, corpus, TFV and binding,
  the WD-004a join, eight named static readiness checks).  `LoadedLane::render_readiness` ends with the unclaimed list
  (source freshness, runner source digest, toolchain authenticity, build execution, sandbox) and `release_ready: false`.
  `runner.src_sha256` and `source_sha256` are format-checked only.  `lane_evidence` only widened `CORPUS_DIR`,
  `CORPUS_FILE`, `SPEC_FILE` to `pub` and `validate_repo_path` to `pub(crate)`.  The legacy Rust loader and every Rust
  adopter's `assurance_report.json` are unchanged.
