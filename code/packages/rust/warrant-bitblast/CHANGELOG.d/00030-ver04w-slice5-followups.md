# 0.1.1: bounded diagnostics, borrowed inliner stack, sealed `Blasted` (#21631)

- Every identifier a `BlastError` carries (model name, construct, message) goes through a
  bounded, sanitised `echo`: at most 160 characters, anything that is not printable ASCII
  becomes `?`. A hostile document or caller string can no longer make a refusal huge,
  multi-line or carry a terminal escape. Same rule as `hw-proof`'s `echo`, without the
  receipt forbidden-word masking.
- The inliner's model stack holds borrowed `&str` names from the document instead of
  allocating a `String` per inlined call.
- **Behaviour change:** `Blasted`'s fields are private. Use `aig()`, `inputs()` and
  `outputs()`. `evaluate` also re-checks that the ports describe the graph (input widths
  sum to the graph's inputs, ports fit `u32`, every output edge is a node of the graph)
  and returns `None` instead of panicking when they do not. No other crate in the
  workspace used the fields.
- Tests: echo bound and sanitising (unit and through `blast_model` with a megabyte name),
  getters, `evaluate` refusals on hand-built mismatched values.
- Repository: `code/specs/hardware/**` is now a build-tool input of this crate
  (`rust/warrant-bitblast` row in the Go build tool's `repository_inputs.go`), so editing
  a hardware `.warrant` document alone selects it.
- Tests: the wiring-only fan-out test's wall-clock ceiling goes from 2 s to 10 s, the same
  as the call-depth test. A loaded `windows-2025` runner measured 2.04 s and failed a PR
  that did not touch this crate. The test still asserts the deterministic part (W0813 with
  the `lowering nodes` detail); the clock is only a backstop against a runaway walk.
  VER04w §13.4 and slice-5 note 12 are amended to match.
