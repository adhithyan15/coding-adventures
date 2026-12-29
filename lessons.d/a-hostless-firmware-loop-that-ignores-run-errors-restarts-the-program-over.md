---
category: Compiler / VM / language pipeline
---

# A hostless firmware loop that ignores run errors restarts the program over a board that stopped itself

### What went wrong

The Uno R4 embedded-blink and ejected-program binaries ran their program in
`loop { let _ = run_once(...); }`. Every error was dropped and the next pass
started the program again. That was harmless while a run error meant "the
program faulted": the pre-run reset closed what it left. With BVM22's release
rules it is wrong. When a release fails there is no host to retry it, so the
image must call its port's fault-stop hook (which undrives every pin) and
then start nothing. The loop instead called the run again. The pre-run
release retried the failed close, and if that close now worked, the program
started over on a board that had just stopped itself. A board whose driver
fails only some of the time would keep cycling between "stopped" and
"running".

Nothing failed. The binaries are `no_std` `main` functions with no tests, and
`let _ =` hides the error at the type level as well.

### What was done

The shared runner (`run_without_host`) calls the fault-stop hook whenever a
release fails, before or after the run, and the error answers
`must_halt()`. Both binaries now halt in a spin loop when it says so. The
library tests check that the hook ran, the image must halt, nothing ran while
the release was pending, and only a healthy retry runs the program again.
Negative controls (no hook, `must_halt` always false) fail them.

### What to do

- In a firmware main loop, never `let _ =` a run result. Match on it and
  decide what each error means for the next pass.
- Put the decision in a tested library function and keep the `no_std` main
  to a loop over its answer.
