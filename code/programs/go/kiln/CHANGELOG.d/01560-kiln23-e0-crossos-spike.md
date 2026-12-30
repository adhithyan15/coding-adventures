## [0.1.0] - UNRELEASED

### Added (KILN23 E0 cross-system spike; no production change)

- `TestKiln23E0Spike` (`kiln23_e0_spike_test.go` with a Unix and a Windows reader
  file, and stand-in packages in `testdata/kiln23-e0/`): asks, on Linux, macOS
  and Windows, the questions KILN23's E0 left open (which processes run the
  `--import` preload, one instance of each engine through the `file:` links, the
  `AsyncLocalStorage` body wrapper and the violation lines, and the evidence
  reader's checks, Windows file owners included). It reports each answer and
  fails only when the harness itself cannot run. It is gated
  (`KILN23_E0_SPIKE=1`), is not named `TestSandbox*`, adds no Go module and no
  npm dependency. Refs #23740.
- `.github/workflows/kiln23-e0-spike.yml`: a manual `workflow_dispatch` workflow,
  refused off the default branch, that runs it on ubuntu, macOS and Windows and
  puts the results in the step summary and an artifact.
