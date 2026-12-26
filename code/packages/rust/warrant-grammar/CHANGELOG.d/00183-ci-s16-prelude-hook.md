## Unreleased — evidence prelude drops the panic hook (CI-S16)

- `src/evidence_prelude.rs.txt` no longer installs the silent
  `std::panic::set_hook`, and this crate's 28 checked-in evidence
  fixtures are regenerated from it; their CI-S16 allowlist entries
  are deleted (issue #21974). Test bodies already run under
  `catch_unwind`, so verdicts, TAP and exit codes are unchanged;
  panics print diagnostics on stderr again.
- The transition tolerance added for the package-by-package return
  is retired: `gen_evidence --check` and the `v0_compat` byte
  comparisons are strict again, and the driver test now proves a
  hand-re-added hook line is drift.
- Both BUILD fronts run the monkey-patch policy scoped to this
  package. Hand-written test and support entries remain tracked,
  and the legacy L0 harness compiler in `src/codegen.rs` still
  emits a silent hook in its generated `main`; its entry stays
  tracked for a separate L0 change.
- Harnesses added after this change was written (`d202a`, three `d202b`, and
  `adjudication-audit-trail`) are regenerated so they no longer carry the hook.
