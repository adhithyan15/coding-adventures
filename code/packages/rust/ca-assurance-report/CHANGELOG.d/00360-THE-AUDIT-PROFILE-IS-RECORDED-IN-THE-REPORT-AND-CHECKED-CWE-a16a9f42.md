- **The audit profile is recorded in the report and checked** (CWE-409 security review,
  finding 1, low).  `AssuranceReport` gains `profile` (`AuditProfile::as_str` / `Display`,
  emitted as one `"profile"` string, so the JSON stays deterministic and byte-stable;
  required on parse, so a pre-profile report is refused).  `verify_evidence` step 6c rejects
  an `excluded` CWE-409 row when the recorded profile decompresses
  (`lossless-compression`), which closes the hole where a decompressor whose Warrant
  document had no `output` row, generated under the default `comparison` profile, produced
  and verified an excluded row.  New `verify_profile(report, expected)` and `--check
  ... --profile P` reject a report recorded under a different profile; `rust/lzw`'s BUILD
  lines pass `--profile lossless-compression`, so the build, not the report, decides what
  the package is (`rust/arithmetic`'s BUILD lines likewise pass `--profile bit-arithmetic`).
  The ct-compare, gf256, wasm-leb128, logic-gates, lzw and arithmetic
  `assurance_report.json` files were regenerated (`--generate --commit <unchanged>
  --profile <its profile>`): each differs by exactly the one new `"profile"` line.
