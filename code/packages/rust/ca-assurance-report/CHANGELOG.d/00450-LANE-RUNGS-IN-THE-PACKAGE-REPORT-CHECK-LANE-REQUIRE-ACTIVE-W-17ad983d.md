- **Lane rungs in the package report, `--check-lane`, `--require-active`** (WD-004b2, VER04i 8.3).  New
  `lane_report` module and a required `lanes` array in `assurance_report.json`: one rung per registry lane, `live`
  only when `load_lane` passes every named readiness check, `planned`, or `absent`; `release_ready` is always `false`
  and `sandbox` always `absent` (no lane arms a jail yet, CAP-RT-1xx).  Derived from the consumer registry and the
  loader only; the Rust proof, effect and weakness evidence, the rungs E0 to E5 and the verdict are not read or
  changed.  `--check` re-derives the lanes (`LaneMismatch`, `LabelOverclaim`, `StaleEvidence`) and the offline checker
  refuses a malformed array (`InvalidLaneRung`).  An `active` row that fails to load fails `Evidence::load`; no registry
  file is an empty lane list; a broken or linked registry is an error.  New CLI: `--check-lane <lane>/<name>
  [--repo-root D] [--require-active]` (absent and planned exit 0 and are printed as ABSENT or PLANNED unless
  `--require-active`; an active lane that fails to load exits 1).  `Evidence` gains `lanes`, `AssuranceReport` gains
  `lanes`, `CheckError` gains `InvalidLaneRung`, `EvidenceCheckError` gains `LaneMismatch` and `LabelOverclaim`.
  Regenerated with `--generate` (keeping each `--commit`): the six adopters that use this tool (arithmetic,
  ct-compare, gf256, logic-gates, lzw, wasm-leb128); the only field that changed in each is `lanes` (ct-compare: go,
  python and typescript live; the others: three absent rungs).  `effect_certificate.json` regenerated (only
  `source_digest` moved; declared effects and capabilities unchanged).
