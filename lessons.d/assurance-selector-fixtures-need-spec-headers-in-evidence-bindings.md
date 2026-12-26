---
category: Testing & coverage
---

# Assurance selector fixtures need spec headers in evidence bindings

PR #22124 full-build shard 14 failed in the Go build-tool regression
TestWeaknessRegistryGitDiffSelectsReporterAndDeletionKeepsOldPath. The
synthetic assurance input writer emitted arbitrary text for evidence.bindings,
but repository input selection now parses exactly one spec header. The test
therefore failed before reaching its registry-change/deletion assertions.

Upstream commit 18e57ee4a5 already corrected the fixture writer to emit
`spec code/specs/<crate>.warrant`. Merge that correction and run the focused
regression plus the complete build-tool suite. Preserve strict parsing and all
selection assertions; retrying the unchanged deterministic failure or weakening
the parser does not repair the fixture.
