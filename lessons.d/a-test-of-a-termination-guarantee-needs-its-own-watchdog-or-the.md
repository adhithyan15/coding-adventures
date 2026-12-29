---
category: Testing & coverage
---

# A test of a termination guarantee needs its own watchdog, or the mutant that breaks the guarantee hangs the test instead of failing it

**What happened.** The Board VM runtime's budget tests were given a negative
control: remove the budget check at a backward jump and see the tests fail.
Two failed as intended. A third, which runs a program whose only exit is the
budget, did not fail: it never returned. `perl -e 'alarm N; exec @ARGV'`
around `cargo test` killed cargo and left the test binary spinning, so the
run also had to be cleaned up by hand.

A test that asserts "this stops" can only report a violation after the thing
has stopped. Under the very fault it exists to catch, it has no chance to
assert anything.

**The fix.** The tests that are meant to catch the missing check carry their
own bound on the work done: the fake board counts its calls and panics past
a limit no correct run can reach, so a run-away program becomes a failed
assertion with a message ("watchdog: 3 board calls...") instead of a hang.
A loop that makes no board call is invisible to that counter, and the
tightest case of the bound needs exactly such a loop. Nothing outside the
interpreter can count its instructions, so those tests run their body on a
thread and fail when it has not finished in two minutes, hundreds of times
what it needs. With both, every test in the file fails under the mutant and
none hangs.

**Do differently.**

- Give every test of a termination or liveness guarantee an independent
  stop inside the test: a step counter in the fake collaborator where the
  program touches one, and a generous time limit on a worker thread where it
  does not. It must not depend on the mechanism under test, and it must not
  be a timeout in the harness.
- Run the negative control before believing the test, and record which
  tests it turns red. A mutant that hangs the suite is a finding about the
  suite.
- A timeout wrapped around a build tool stops the build tool. Check for the
  test binary it started before moving on.
