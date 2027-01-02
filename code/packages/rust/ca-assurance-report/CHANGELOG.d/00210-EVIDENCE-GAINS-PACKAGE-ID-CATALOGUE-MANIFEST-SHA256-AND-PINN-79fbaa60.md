- `Evidence` gains `package_id`, `catalogue`, `manifest_sha256` and `pinned` (an
  optional per-entry build tuple, rule AC-9). `verify_evidence` checks that the
  report is for the evidence's package; `generate_package_report` refuses a mismatch.
