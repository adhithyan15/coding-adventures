# B07 — Build Shared-Directory Safety

## Overview

The build-tool can schedule two packages concurrently when one of them
deletes a directory the other is reading. This spec describes the defect,
why the existing mitigation misses it, and the fix: distinguishing readers
from writers of shared `node_modules` directories, and locking accordingly.

The symptom, observed on PR #15839 and again on its five-times-smaller
successor #15858:

    --- FAILED: unknown/blog ---
    Error [ERR_MODULE_NOT_FOUND]: Cannot find package
      '@coding-adventures/state-machine' imported from
      code/packages/typescript/cli-builder/src/parser.ts
    Total: 5222 packages | 312 built | 4909 skipped | 1 failed

## How the repository installs local dependencies

TypeScript packages depend on each other with npm `file:` specifiers:

    "@coding-adventures/directed-graph": "file:../directed-graph"

`npm install` turns that into a symlink,
`state-machine/node_modules/@coding-adventures/directed-graph ->
../directed-graph`. Node resolves imports from the *real* path of a linked
package, not the link path, so when `state-machine/src/dfa.ts` imports
`@coding-adventures/directed-graph`, resolution starts at
`code/packages/typescript/state-machine/` and walks up. It therefore
requires `state-machine/node_modules/` to exist **at that instant**.

Because a `file:` link's target does not install its own dependencies, each
package's `node_modules` has to be populated by someone running an install
*in that directory*. BUILD files do this explicitly:

    # code/packages/typescript/state-machine/BUILD
    cd ../directed-graph && npm ci --quiet
    npm ci --quiet
    npx vitest run --coverage

Measured over the repository: **113 BUILD files run `npm ci` or
`npm install` into `../state-machine`, and 120 into `../directed-graph`.**
Those two directories are shared mutable state with a hundred-plus writers.

## Why this races

`npm ci` is documented to delete `node_modules` before reinstalling. That
makes every one of those 113 commands a window in which
`state-machine/node_modules` does not exist.

The executor runs packages in parallel by dependency level
(`internal/executor/executor.go`), with a semaphore bounding concurrency to
`-jobs`, default `runtime.NumCPU()`. Two packages in the same level run
concurrently by design. If one of them is mid-`npm ci` in `../state-machine`
while the other is resolving imports through
`state-machine/node_modules`, the reader fails with `ERR_MODULE_NOT_FOUND`.

## Why the existing mitigation misses it

The executor already has a lock manager. `buildResourceLocker` hands out a
mutex per key, and `buildResourceKeys` derives the keys for a package:

```go
for _, raw := range relPathRe.FindAllString(command, -1) {
    normalized := strings.ReplaceAll(raw, "\\", "/")
    abs := filepath.Clean(filepath.Join(pkg.Path, filepath.FromSlash(normalized)))
    if name, ok := pathToPkg[abs]; ok {
        keys[name] = true
    }
}
```

Every BUILD command is scanned for relative paths; any that resolves to a
known package contributes that package's name as a lock key. So
`cd ../state-machine && npm ci` *does* correctly lock
`typescript/state-machine`, and two writers are already serialised against
each other. The mechanism is sound and the `global:` keys above it (Hex,
rustup, LuaRocks, Cabal, dotnet, Gradle-on-Windows) show the pattern is
already trusted for exactly this class of problem.

**The gap is that keys are derived from BUILD command text, which sees
writers but not readers.** `code/sites/blog/BUILD` is:

    npm install --silent && npm run clean && npm run build && npm test && ...

There is not a single relative path in it. The blog reaches
`state-machine/node_modules` only at runtime, when `npm run clean` executes
`forme` under `tsx` and tsx resolves a `file:`-linked import chain
(`forme-cli` → `cli-builder` → `state-machine` → `directed-graph`).
Nothing in the command text names any of those packages, so the blog
acquires no lock for them and is free to run beside a writer.

This is why adding two `deps=` edges to the blog did not fix it, and why
the failure recurred at a fifth of the batch size. `deps=` orders a
dependency's *build* before its dependent's; it does not stop an unrelated
third package from running `cd ../cli-builder && npm ci` during the
dependent's build.

## The fix

Extend lock-key derivation from "paths named in my BUILD" to "paths my
build touches", and distinguish the two ways of touching them.

**Writers.** A package whose BUILD text resolves a relative path to a known
package X writes X, and needs *exclusive* access to X. This is today's
behaviour and is unchanged.

**Readers.** A package whose build resolves `file:` imports into X reads X,
and needs X to be *stable* for the duration — but not exclusive. The reader
set is the transitive closure of `file:` dependencies declared in
`package.json`, which is the same closure
`forme-cli/bin/bootstrap.mjs` already computes for its install ordering.

A single mutex per key cannot express this, and using one would be a cure
worse than the disease: `directed-graph` is read by 232 packages, so an
exclusive lock per reader would serialise nearly the whole TypeScript tree
and turn a 20-minute build into an all-day one.

So `buildResourceLocker` changes from `map[string]*sync.Mutex` to
`map[string]*sync.RWMutex`:

- writers call `Lock()` — excludes all other readers and writers,
- readers call `RLock()` — concurrent with other readers, excluded by any
  writer.

Parallelism is preserved where it is safe (many packages reading
`directed-graph` at once) and removed only where it is not (anyone reading
`directed-graph` while someone reinstalls it).

### Deadlock safety

The current implementation sorts keys before acquiring, which is what makes
multi-key acquisition deadlock-free. That invariant must survive: keys are
still sorted, and read and write acquisitions interleave in the same total
order. A package that both reads and writes X takes the **write** lock,
never both.

### Scope

The reader set is computed only for packages whose BUILD invokes npm, since
this is a `node_modules` problem. Other ecosystems' shared state is already
covered by the `global:` keys. Non-npm packages are unaffected, as are npm
packages with no `file:` dependencies.

## Test plan

Unit tests beside the existing `buildResourceKeys` tests in
`internal/executor/executor_test.go`, which already cover the `global:` keys
and the relative-path extraction:

1. **Reader keys are derived.** A package whose BUILD names no relative path
   but whose `package.json` has `file:` deps yields read keys for the whole
   transitive closure. This is the blog's exact shape and fails before the
   fix.
2. **Writer keys stay exclusive.** `cd ../state-machine && npm ci` still
   yields a write key for `typescript/state-machine`.
3. **Read and write are distinguished.** A package that reads X and a
   package that writes X are mutually exclusive; two readers of X are not.
4. **Write beats read.** A package that both reads and writes X takes the
   write lock only.
5. **Ordering holds.** Keys are sorted, so concurrent acquisition of
   overlapping key sets cannot deadlock. Exercised with a stress test that
   runs many goroutines over intersecting key sets under `-race`.
6. **Non-npm packages unchanged.** A Rust or Go package's key set is
   identical before and after.

Integration check: rebuild the build-tool, emit a plan for the failing
change, and confirm `unknown/blog` acquires read keys covering
`typescript/state-machine`, `typescript/cli-builder` and
`typescript/directed-graph`.

## What this does not address

It does not make `npm ci` atomic, and it does not remove the underlying
design where a hundred packages install into one directory. A package
manager that installed each package's dependencies into its own tree, or a
single workspace install at the repository root, would make the whole class
of problem disappear. That is a larger change to how this repository
handles `file:` dependencies and is out of scope here.

It also does not address CPU starvation. The same oversized run that
exposed this race also failed a `language-ladder` test on vitest's 5000 ms
default timeout, with 72 s of wall clock against 26,314 s of aggregate
transform time. Serialising writers will reduce peak load somewhat, but if
timeouts persist the answer is a `testTimeout` appropriate to a loaded CI
machine, not a scheduling change.

## Addendum: writes hidden behind a package-local script

The `global:` keys have the same blind spot as the writer keys above: they
are derived from BUILD command *text*. A package whose BUILD runs a script,
and whose script writes the shared state, takes no lock.

This happened with the LuaRocks tree (issue #22497). `lua/microbenchmark`'s
BUILD is `sh tools/build.sh`, and `tools/build.sh` runs
`luarocks make --local` nine times. `lua/rank_statistics`' BUILD runs
`sh tools/coverage.sh`, which runs `luarocks install` into `~/.luarocks`.
Neither BUILD contains the word `luarocks`, so neither took
`global:luarocks-tree`. Each ran beside packages that held it, and LuaRocks
refused one writer:

    Error: command 'make' requires exclusive write access to
      /home/runner/.luarocks - try --force-lock to overwrite the lock

That failed 11 of 19 scheduled full builds, on Linux, macOS and Windows, in
whichever Lua package was running beside `lua/microbenchmark`. On Windows,
`lua/conduit` and `lua/tcp_client` had the same gap: their `BUILD_windows`
runs `powershell -File tools\run-tests.ps1`, and that script runs
`luarocks install luasocket`.

### Required behaviour

Key derivation MUST also read the scripts a BUILD command invokes, and apply
the LuaRocks tree-write pattern to their text.

1. **Invocations recognised.** `sh`, `bash`, `dash`, `ksh` and `zsh` with a
   script argument; `source` and `.`; a command word that starts with `./`
   or ends in `.sh`, `.bash`, `.cmd`, `.bat` or `.ps1`; cmd's `call` and
   `cmd /c`; and `powershell`/`pwsh` with `-File`, a positional script, or a
   `-Command` string. Leading `NAME=value` assignments, redirections
   (`>log`, `2>&1`) and prefix commands (`env`, `timeout 600`,
   `nice -n 5`, ...) are skipped before the command word is examined. A `cd` or `pushd` earlier in the
   same command moves the base directory; a `cd` inside `( ... )` does not
   leak out of the parentheses. Quoted text stays one word, so the `;` in
   `LUA_PATH="./?.lua;;"` neither splits the command nor makes `./?.lua` look
   like a script being run. The text after `sh -c` is read as a command.
2. **Inside the package only.** A script path is resolved against the
   package directory and MUST stay there. An absolute path, a drive letter,
   a `..` that climbs out, or a word with shell expansion (`$`, `%`, `~`,
   globs) is refused without touching the filesystem. The file MUST be
   opened through an `os.Root` for the package directory, which refuses any
   symlink, in the last component or a directory on the way, that leads out
   of the package. There MUST be no separate check before the open: a check
   followed by an open leaves a window in which a directory can be swapped
   for a symlink. On Unix the open MUST carry `O_NONBLOCK`, so a FIFO, even
   one renamed into place at the last moment, cannot block it. Every other
   check is made on the open handle: it MUST be a regular file of at most
   1 MiB, and the read is capped too. No refusal reads anything outside the
   package.
3. **Fail closed for Lua.** In a package in the `lua` bucket, a refused,
   missing or unreadable script takes `global:luarocks-tree`, exactly as a
   match would. A bare name given to `call`, `source` or `.` that names no
   file in the package is a program on `PATH` (`call npm ci`), not a missing
   script, unless `NAME.cmd` or `NAME.bat` exists there, which `call` runs.
   A command the reader cannot finish is also refused: an unterminated
   quote (which is how a POSIX `\"` inside double quotes, or cmd's literal
   `'`, usually shows up), an opaque `-EncodedCommand`, `sh -c`/`cmd /c`
   strings nested more than 4 deep, or more than 512 words.
   Lua packages also get a **word sweep**, because a shell has more ways to
   run a file than any reader lists (`xargs sh < x.sh`, `some-runner x.sh`,
   PowerShell's `& ./x.ps1`). Every word of the command, and the value of
   any `NAME=value` or `--opt=value` word, is tried as a package path. A
   word that names a regular file inside the package with a script
   extension or an executable bit takes the lock, without the file being
   read. A word that names nothing, or a non-script file such as
   `tests/run.lua`, is ignored; failing closed on every argument would lock
   nearly every Lua package.
4. **Not for other languages.** Outside the `lua` bucket, an in-package
   script is still read and still takes the lock when it matches, but a
   refused script does not take it. This is a measured trade. 288 non-Lua
   packages invoke a script outside their package on Windows (256 Perl
   packages run `..\..\..\scripts\run-perl-tests-windows.ps1`). Failing
   closed there would put all of them behind one global mutex and run them
   one at a time.
5. **One level only.** The scan reads the scripts a BUILD line invokes, not
   the scripts those invoke. It runs inside every build goroutine, so it
   stays a bounded read, not a recursive walk.

The word sweep and the extra forms add no package/OS pair to the ten below.

Against the repository at the time of the change, this adds the lock to
exactly ten package/OS pairs: `lua/microbenchmark` and `lua/rank_statistics`
on all three OSes, `lua/conduit` and `lua/tcp_client` on Windows, and
`lua/barcode_1d` on Linux and macOS (it runs `bash BUILD` after a `cd` the
scan cannot follow, so it fails closed). No non-Lua package's keys change.

### Defence in depth in the packages

The scan is a backstop. The two packages that write the tree through scripts
also stop writing the shared tree at all: their BUILD files point
`CA_LUAROCKS_TREE` and `CA_LUAROCKS_COVERAGE_TREE`, which their scripts
already honour, at package-private trees. On Unix these are `mktemp -d`
directories removed on exit. On Windows, `tools\private-tree.cmd` makes a
randomly named directory under `%RUNNER_TEMP%` (or `%TEMP%`), refuses to
run if `mkdir` did not create it, runs the script, removes the directory and
returns the script's exit code. That cannot be one BUILD line: each line is
its own `cmd /C`, and cmd expands `%VARIABLES%` once per line before any of
it runs. A fixed name would collide between concurrent runs and could be
planted in advance as a junction.

### Tests

In `internal/executor/script_locks_test.go` and
`script_locks_fifo_test.go`:

1. `lua/microbenchmark`'s exact shape: a BUILD running `sh tools/build.sh`
   and a script running `luarocks make --local` take the lock. With the scan
   disabled, the pre-change derivation, this test fails.
2. Negative controls: the BUILD text alone does not match the pattern, and
   the same BUILD line with a script that only runs `luarocks path` takes no
   lock.
3. Every invocation form above, on the OS whose BUILD file uses it.
4. Escapes: `../`, `cd ..`, an absolute path, `$HOME`, `%USERPROFILE%`, and a
   symlink to a file outside the package. Each fails closed in a Lua package.
   The outside file holds no `luarocks`, so the lock can only come from the
   refusal.
5. A missing script, an oversized script and a directory fail closed.
6. FIFOs, inside the package and outside it through a symlink, never block.
   The open itself is driven at a FIFO, standing in for one swapped in just
   before the open, and returns at once. A control shows the earlier plain
   `os.Open` blocks on the same file.
7. A Perl package running a shared out-of-package script takes no lock, which
   pins the scope decision in point 4.
8. Prefixes, redirections and the PowerShell forms are recognised; bare
   `call smoke` finds `smoke.cmd` and `smoke.bat`.
9. The word sweep locks a Lua package for forms the reader does not know,
   using files that contain no `luarocks`, and does not lock for
   `lua tests/run.lua` or in a Python package.
10. Unterminated quotes, `-EncodedCommand`, over-deep nesting and too many
    words fail closed in a Lua package and not in a Python one.

Mutation checks: dropping `O_NONBLOCK`, the word sweep, the quote check or
the root containment each turns at least one of these red.
