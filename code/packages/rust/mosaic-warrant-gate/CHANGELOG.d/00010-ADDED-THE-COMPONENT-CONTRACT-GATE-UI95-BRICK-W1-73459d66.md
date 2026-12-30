### Added — the component contract gate (UI95 brick W1)

- Two-way name check between a `.warrant` contract and its `.mil`, `.mll`
  and `.msl` sources, using the repository parsers.
- Contract checklist (UI95 section 3) and the `[contracts]` manifest gate
  (section 7) with a shrink-only `missing` list.
- `--package`, `--pilots` and `--reconcile` modes; no repository-wide job.
- `BUILD` runs a bounded, deterministic slice of the typo walk (about 540
  edits; a substitution, a dot and a rotating third edit per place), about 50 s
  warm and 70 s cold on 4 cores. The exhaustive walk (about 5 minutes) is
  `#[ignore]`d and runs, with `--reconcile`, on the full builds of `main`
  (`ci.yml` step "Reconcile component contracts").
