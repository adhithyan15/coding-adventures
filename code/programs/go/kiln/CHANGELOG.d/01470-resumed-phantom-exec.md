The trace parser accepts the resumed phantom `execve` (KILN04 D33a). Under load,
a Go runtime thread that the sandbox init's exec tears down can print the D33
phantom and then `<... execve resumed>) = ?` before its exit. strace prints
that line when it handles the thread's exit stop while it still counts the
thread as inside the call. About 1 run in 9,900 of `kiln sandbox-exec -- true`
with 4 CPUs busy was refused `trace-incomplete:result` (kernel 6.18, strace
6.8). The rule is as strict as D33. The resume must come directly after the
ghost and be exactly `) = ?`. The exit with code 0 must come directly after
the resume. D33's owner rules are checked at the resume and again at the exit.
Every miss is still refused, as `result` at the resume line. The same event's
whole-line spelling, `execve(...) = ?`, is accepted under the same rules. It
was seen once in 40,464 runs of the same loop here. Both readers share
the helpers. A captured fixture (`testdata/phantom-resume.strace`) and negative
controls for each rule pin it, and the fuzzers are seeded with it. The accept
set grows, so `RecorderVersion` goes from 22 to 24 (23 is #22742's D51).
