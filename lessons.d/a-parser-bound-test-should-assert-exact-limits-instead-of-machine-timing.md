---
category: Testing & coverage
---

# A parser bound test should assert exact limits instead of machine timing

The Windows resolver CI measured a bounded 1 MiB Cargo manifest at 1.108
seconds against a one-second test threshold. Fixture setup was measured
separately, and the resolver still returned the intended continued-entry cap
refusal. The operating-system filesystem and shared runner load are part of the
public resolver path, so this wall-clock threshold made a semantic regression
test depend on machine speed.

Keep the manifest and continued-entry byte and line caps unchanged. Assert the
exact error path and reason at the first over-limit line, and prove the
accepted 256-line and 65,536-byte boundaries still produce their dependency
edge. Measure large-fixture runtime for diagnosis, but do not use an arbitrary
runner-time threshold as evidence of bounded parser work.
