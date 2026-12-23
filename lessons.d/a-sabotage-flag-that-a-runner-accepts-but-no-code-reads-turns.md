---
category: Testing & coverage
---

# A sabotage flag that a runner accepts but no code reads turns the negative control into a vacuous pass; reject modes a path cannot apply and test that the sabotaged run fails

`test-bootstrap --sabotage always-pass tests/foo.test.ts` exited 0: the CLI
exported the mode as `TF_SABOTAGE` and nothing read it, so the "negative
control" ran the suite unchanged. The self-corpus sabotage check kept passing,
which hid it, because it takes a different code path.

Fix: `never-pass` is injected by a preload that the assertion helpers obey, other modes with
test files are a usage error, and the self-test mutates the built package to
prove it notices a switch that does nothing.

Also: a non-zero exit does not show every test asserts something (one real
assertion is enough). Judge sabotage per test name.
