# Windows mixed-toolchain CI

Windows CI establishes the MSVC developer environment before installing Swift.
The selected MSVC `cl.exe` and `link.exe` and the compatible `clang-cl.exe`
must retain their PATH precedence when Swift is also required. Swift setup
must append newly discovered directories to the existing process PATH and
persist that same ordering through `GITHUB_ENV`. It must preserve the Swift
executable discovery, pinned toolchain version, and SDK setup.

The ISO C/C++ harness continues to exercise both MSVC and Clang with its
existing strict conformance flags. A mixed-toolchain job must verify the
path-ordering contract in addition to running the package builds.

The Kiln working-tree verifier's exhausted-budget regression test must use an
already-expired deadline so the failure assertion is independent of platform
timer resolution. The production working-tree verification budget and error
handling are unchanged.

## The build PATH promotes only the MSVC toolchain

`setup_msvc_dev_cmd.py --normalize-windows-path` (written to `GITHUB_ENV`) and
`--print-posix-path` (evaluated by the bash build steps immediately before the
build tool runs) compute one normalized PATH. Only two directories may be
placed ahead of the inherited order:

1. the MSVC native `bin\HostX64\<arch>` directory holding `cl.exe` and
   `link.exe`; and
2. the vcvars-selected Visual Studio LLVM `bin` directory holding the
   compatible `clang-cl.exe`.

Everything else keeps its inherited relative order, deduplicated
case-insensitively. Normalization must not promote any directory that holds a
general-purpose C compiler driver, a POSIX shell or MinGW runtime DLLs
(`libgcc_s_seh-1.dll`, `libstdc++-6.dll`, `libwinpthread-1.dll`). A job-wide
PATH prepend silently changes which compiler cgo, Python helpers and Rust
tests run, and which DLLs that compiler's sub-tools load.

History. MB09 (#20111, 2026-12-06) also promoted `C:\Strawberry\perl\bin` and
opam's internal Cygwin `bin` to positions 3 and 4. From the next daily
cross-OS run on, `gcc` and `cc` in the build step resolved to Ruby's MSYS2
UCRT64 toolchain, which exited 1 with empty stderr on every compile: 39 Go
packages lost `go test -race` (`runtime/cgo: cgo.exe: exit status 2`), and
`python/trig`, `rust/semantic-ir-to-c` and `rust/c-to-semantic-ir` failed the
same way. Strawberry's `perl\bin` ships its own MinGW runtime DLLs, so the UCRT64
compiler's `cc1`/`as`/`ld`, which find their DLLs through PATH, most likely
loaded incompatible ones; the PATH-order part is confirmed from the job logs,
the DLL mechanism was not reproduced. Opam's Cygwin `sh.exe` at position 4
also replaced the MSYS `sh` that Cabal's configure scripts need.

## Ruby's MSYS2 devkit stays off the build PATH

`ruby/setup-ruby` adds `<ruby>\bin`, `<ruby>\msys64\ucrt64\bin` and
`<ruby>\msys64\usr\bin` to `GITHUB_PATH`, and the runner prepends those
entries to every later step; a later step cannot retract them. The CI
contract is therefore:

- The "Restore selected Ruby to Windows PATH" step re-adds only
  `<ruby>\bin`. Its purpose is to make the selected Ruby beat other Ruby
  installations that later steps put back on PATH; it never adds the MSYS2
  devkit.
- Normalization removes every `<prefix>\msys64\<usr|ucrt64|mingw64|mingw32|clang64|clangarm64>\bin`
  entry whose `<prefix>\bin\ruby.exe` exists. Other MSYS2 or Git installations
  are not removed.
- Native gem builds still get the devkit: RubyInstaller's `operating_system.rb`
  calls `RubyInstaller::Runtime.enable_msys_apps(for_gem_install: true)` for
  every gem with extensions, which prepends the devkit to that Ruby process's
  own PATH. The repository's Ruby native extensions build with Cargo and MSVC
  and need no MSYS2 tool.
- The rename of MSYS2 coreutils `link.exe` stays: `setup-ruby`'s own
  `GITHUB_PATH` entry still reaches PowerShell steps that link with MSVC.

With the devkit gone from the build PATH, the first `gcc` is the runner image's
MinGW-w64 (`C:\mingw64\bin\gcc.exe`), the same compiler pull-request jobs that
install no Ruby already use, and the first `perl` is Strawberry Perl, which the
machine PATH lists before Git's MSYS `usr\bin`.

## Strawberry Perl and opam's Cygwin are scoped to their users

- Strawberry Perl is not promoted. MB09 promoted it so `perl`, `pl2bat.bat`
  and `gmake` in the Perl microbenchmark and rank-statistics installed-consumer
  smokes would not resolve to an MSYS or Cygwin Perl. Those `BUILD_windows`
  files now call `C:\Strawberry\perl\bin\perl.exe` explicitly and their smoke
  scripts prepend Strawberry's `perl\site\bin`, `perl\bin` and `c\bin` to their
  own process PATH. The other Perl packages go through the BUILD-002 helpers
  (`run-perl-tests-windows.ps1` puts Strawberry's `bin` directories first on
  its own process PATH).
- Opam's internal Cygwin `bin` is not promoted. OCAML03 still requires the
  OCaml bootstrap to export it through `GITHUB_PATH` so `cmd.exe` BUILD lines
  find Cygwin's `x86_64-w64-mingw32-gcc` and `ar`; that entry already precedes
  the machine-wide MinGW, so the OCaml lane is unchanged. Cabal configure
  scripts need an MSYS `sh` that understands `/D/a/...` paths, so the Haskell
  `conduit` test runners drop every PATH entry that holds `cygwin1.dll` from
  the Cabal process, as they already drop Strawberry Perl.

## Windows C toolchain self-check

Every Windows build job runs one setup step after PATH normalization and
before any build step. It evaluates the same `--print-posix-path` export as the
build steps, so it checks exactly the PATH the build tool will inherit, and
runs `setup_msvc_dev_cmd.py --verify-c-toolchain`, which must:

1. resolve `gcc` on that PATH and require it to be the expected compiler,
   `C:\mingw64\bin\gcc.exe`;
2. compile, link and run a small C program with it and check its output;
3. pin Go's C compiler with `go env -w CC=<that absolute gcc>`, which changes
   only Go's own configuration (a job-wide `CC` variable would also redirect
   `cc-rs`, CMake and Python builds), and check `go env CC` reads it back; and
4. run `go test -race` on a two-file module created in a temporary directory,
   which builds `runtime/cgo` and the race runtime with that compiler.

Any failure exits non-zero with one `::error::` line naming the failed check,
followed by every `gcc.exe` on PATH in order (the `where gcc` answer),
`gcc -v`, `go env CC CGO_ENABLED`, the captured output of the failing command
and the PATH, one entry per line. A PATH regression then fails one setup step
with the cause printed, instead of dozens of packages with an empty stderr.
The check never skips: a missing compiler, Go tool or probe output is a
failure.

Pull-request CI cannot see this class of break, because a Windows job that
installs no Ruby, OCaml or MSVC has a different PATH. Changes to the
normalization or to these setup steps must be checked with a dispatched full
cross-OS build.

## Tests

`code/scripts/tests/test_setup_msvc_dev_cmd.py` runs on every Windows build
job and must cover:

- the priority list contains only the MSVC and Visual Studio LLVM directories,
  even when Strawberry Perl and opam's Cygwin are installed;
- normalization of a PATH recorded from a failing full build puts MSVC's
  `cl.exe`/`link.exe` and Visual Studio's `clang-cl.exe` first, resolves
  `gcc` to `C:\mingw64\bin` and `perl` to Strawberry Perl, keeps opam's
  Cygwin `x86_64-w64-mingw32-gcc` ahead of the machine MinGW, places no
  directory holding MinGW runtime DLLs ahead of that `gcc`, and keeps no Ruby
  devkit directory;
- a negative control: the same assertions applied to MB09's ordering must
  fail;
- Ruby devkit detection requires `<prefix>\bin\ruby.exe` and leaves other
  MSYS2 installations alone; and
- the self-check passes for a working toolchain and fails, with the
  diagnostics above, for a missing compiler, an unexpected first `gcc`, a
  compile that exits 1 with empty stderr, wrong probe output, a `go env CC`
  that does not read back, and a failing race build.

It also checks the workflow: the Restore step adds only `<ruby>\bin`, and the
self-check step runs on Windows after normalization, before every build step,
with the build steps' PATH export.

## Restored coverage

MB09 removed `-race` from the Windows recipes of `go/heap`,
`go/microbenchmark`, `go/rank-statistics` and
the `heap-construction-benchmark` Go program, citing a TSan
`VirtualAlloc` error 87. That error was seen while its PR ran on the reordered
PATH and was never reproduced on a working compiler; the main-branch full build
ran `-race` for 23 Go packages on 2026-12-06, before the reordering. Those four
recipes run `go test -race` again, matching their Unix `BUILD` files. If the
error returns with the self-check passing, it is a platform limit to report
and track, not a reason to drop the race test silently.

`rust/semantic-ir-to-c` and `rust/c-to-semantic-ir` find a C compiler by
trying `cc`, then `clang`, then `gcc`. Without Ruby's devkit no `cc` remains,
and Visual Studio's `clang.exe` targets MSVC, where the tests' `-lm` names a
nonexistent `m.lib`. Their `BUILD_windows` set `SIR_CC=gcc`, the compiler the
self-check verifies.
