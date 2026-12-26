---
category: CI & GitHub Actions
---

# A job-wide PATH prepend on Windows changes which compiler every later build runs

MB09 (#20111) wanted Strawberry Perl and opam's Cygwin to win for a few
recipes, so the Windows build step's PATH normalization promoted both to the
front of PATH for the whole build. From the next scheduled cross-OS full
build on, 42 packages failed and kept failing for two weeks (#22497): 39 Go
packages lost `go test -race` with `runtime/cgo: cgo.exe: exit status 2`, and
`python/trig` and two Rust semantic-ir crates failed the same way. The
compiler exited 1 and printed nothing.

What changed was *which* `gcc` ran. The reorder left Ruby's MSYS2 UCRT64
toolchain (put on PATH job-wide by ruby/setup-ruby and again by our "Restore
selected Ruby" step) as the first `gcc`/`cc`, now behind a Strawberry
`perl\bin` full of MinGW runtime DLLs. Nobody chose that compiler; it was a
side effect of the order of setup steps plus a prepend meant for Perl.

PR CI never saw it. A Go-only pull-request job installs no Ruby, OCaml or
MSVC, so its PATH differs and its first `gcc` was the image's
`C:\mingw64\bin\gcc.exe`. Only the scheduled full build had the mixed PATH.
MB09 even hit the symptom and removed `-race` from four Go packages, which
hid it.

### Fix

- Promote only what must win (MSVC `cl`/`link`, the selected `clang-cl`).
  Select every other tool in the recipe that needs it (an absolute
  `C:\Strawberry\perl\bin\perl.exe`, a script-local PATH).
- Never put a toolchain's compiler directory on `GITHUB_PATH` "for
  completeness"; Ruby builds native gems with its devkit on its own process
  PATH.
- Run a setup self-check on the exact build PATH: name the expected compiler,
  compile and run a probe, run the cheapest build that exercises the real
  consumer (`go test -race` on a tiny module), and print `where gcc`,
  `gcc -v` and the PATH when it fails.
- When a test fails mysteriously on one platform, find the cause before you
  drop a flag like `-race`. A removed check hides the next regression too.
