# Changelog

## Unreleased
- Remove the silent `std::panic::set_hook` line from the generated evidence
  harness (CI-S16 package-level return, issue #21974). The generator's
  `--check` tolerates that one line during the transition, so this package
  could drop it alone. Verdicts and TAP output are unchanged. Both BUILD
  fronts now run the monkey-patch policy scoped to this package, and its
  CI-S16 allowlist entry is deleted.
- Regenerate `assurance_report.json` with the current `ca-assurance-report` wording (the safe-Rust exclusion reason now says the analysis closure is the package's own sources). The stale copy was rewritten by the BUILD's `--generate` step, which left the CI checkout dirty and made `rust/board-vm-bluetooth` refuse to run.
- Regenerate the source-bound Warrant evidence harness for the shared manifest writer contract: requested manifest write failures now produce exit status 1 after complete TAP output.

- Add the raw signed Q16.16 API with four rounding modes, checked and saturating arithmetic, and
  deterministic shared vectors.
- Add an independent arbitrary-precision oracle, generated Warrant evaluator comparisons, seeded
  property/fuzz campaigns, and bounded DRAT-checked add/subtract SAT evidence. Source-IR proof
  dispositions remain `not-live` pending VER-P047; these finite results are not a package-wide
  source-equivalence proof.
- Check in the analyzer-generated effect certificate and verify it, along with generated capability
  metadata, in both platform build recipes.
- Generate and check the source-refusal proof manifest and report-only assurance report in both
  platform build recipes; missing Warrant step bounds remain unapproved for CWE-400 and CWE-407.
