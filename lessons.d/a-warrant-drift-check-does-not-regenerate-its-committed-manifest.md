---
category: CI & GitHub Actions
---

# A Warrant drift check does not regenerate its committed manifest

A shared Warrant runner's `runner.src_sha256` covers its production TypeScript
source tree. Adding or changing production source therefore invalidates every
consumer manifest that records that digest, even when a consumer's own code,
corpus, and tests are unchanged. A consumer BUILD that runs `check` will report
manifest drift; that command recomputes evidence in memory and compares it to
the committed bytes. It does not update the manifest.

The CI failure is fixed by the consumer's documented producer command, such as
`node --experimental-strip-types tests/warrant-evidence.ts run --out
evidence/test-manifest.json`. That command performs the actual evidence run and
writes the manifest and its derived sidecar. Inspect the generated diff, confirm
that every changed value follows from the run (the expected runner digest must
be derived, never typed in), then rerun `check`, the negative controls, and the
structural/consumer validation steps. If a field beyond the runner digest or an
allowed diagnostic toolchain version changes, investigate the run before
accepting the output. Do not bypass the drift check or hand-edit a digest.
