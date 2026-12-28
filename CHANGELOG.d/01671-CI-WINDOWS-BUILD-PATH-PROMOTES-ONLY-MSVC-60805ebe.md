### CI: the Windows build PATH promotes only MSVC, with a C toolchain self-check

- Fix the largest cause of main's red cross-OS full build (#22497): 39 Go
  packages lost `go test -race` (`runtime/cgo: cgo.exe: exit status 2`), and
  `python/trig`, `rust/semantic-ir-to-c` and `rust/c-to-semantic-ir` failed
  the same way. Since MB09 (#20111) promoted Strawberry Perl and opam's
  Cygwin, `gcc` in the build step was Ruby's MSYS2 UCRT64 compiler, which
  exited 1 with an empty stderr.
- `setup_msvc_dev_cmd.py` now promotes only the MSVC and Visual Studio LLVM
  directories and drops Ruby's MSYS2 devkit from the build PATH; "Restore
  selected Ruby" re-adds only `<ruby>\bin`. RubyInstaller still enables the
  devkit for native gem builds. The first `gcc` is now `C:\mingw64\bin\gcc.exe`,
  as in pull-request jobs.
- New setup step "Verify the Windows C toolchain for cgo": on the build steps'
  own PATH it checks the first `gcc`, compiles and runs a C probe, pins Go's
  `CC` with `go env -w`, and runs `go test -race` on a tiny module. On failure
  it prints `where gcc`, `gcc -v`, `go env CC` and the numbered PATH.
- Strawberry Perl and opam's Cygwin are scoped to their users: the Perl recipes
  already call Strawberry explicitly, OCAML03's Cygwin export is unchanged, and
  the Haskell `conduit` runners drop Cygwin from Cabal's PATH.
- Restore `go test -race` on Windows for `go/heap`, `go/microbenchmark`,
  `go/rank-statistics` and `heap-construction-benchmark`, which MB09 removed.
- Tests replay the PATH recorded from the failing run, with negative controls
  that fail on MB09's ordering.
