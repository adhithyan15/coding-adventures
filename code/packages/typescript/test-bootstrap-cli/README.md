# @coding-adventures/test-bootstrap-cli

The `test-bootstrap` command: the composition package around the
[`test-bootstrap`](../test-bootstrap/README.md) library (VER38 section 9.4,
TF01b). The library has no dependencies and owns no host access. This package
parses the command line with [`cli-builder`](../cli-builder/README.md), builds
the host ports and hands them to the library.

```text
bin/cli.mjs --> cli.host.ts  builds the four ports  --> cli.ts  plan() + execute()
                (the only host access)                  (pure)        |
                                                                      v
                                              test-bootstrap (corpus, harness)
```

## Usage

```sh
test-bootstrap -- tests/a.test.ts tests/b.test.ts      # run test files
test-bootstrap --sabotage never-pass -- tests/a.test.ts # must fail (negative control)
test-bootstrap                                       # run the self-corpus
test-bootstrap --sabotage always-pass                # must fail (TF01 section 6)
test-bootstrap --help
```

From a checkout: `node code/packages/typescript/test-bootstrap-cli/bin/cli.mjs`.
Node 22.18 or later.

In a script, always put test files after `--`, so that a file named `--version`
stays a file. `--` with no file after it (an empty variable or glob) is a usage
error, not a self-corpus run.

Exit status:

| status | meaning |
|--------|---------|
| `0` | every file ran at least one test and none failed; or `--help` / `--version` |
| `1` | a test failed; the run could not be made; a file completed no test; or writing the output failed |
| `2` | the command line was wrong |

A file "completed a test" when at least one test in it passed or failed. An
empty file, a file of only skip or todo tests, and a file that calls
`process.exit` or `process.reallyExit` before its tests finish all exit `1`,
also under `--sabotage never-pass`.

Limits of that check:

- It guards against accident. A test runs with your authority and can forge
  the report it is judged by.
- It asks for one completed test per file, not all of them: a test that is
  skipped beside one that ran does not fail the run. Tests registered after the
  file's run has finished (from a late timer, say) are not seen.
- It reads the per-file `test:summary` of `node --test`'s default process
  isolation.

`--help` and `--version` must be the only argument. `--filter` (`-f`) is
refused: it filtered nothing and took the next word, so a file could vanish.

**The exit status is the only verdict.** What a test run writes is produced by
the tests and is untrusted: it may hold terminal escapes, `::` CI commands or a
forged TAP document. Do not parse it for a verdict.

`--reporter`, `--bail` and `--timeout` are accepted and have no effect, as
before the command moved here.

## Rules worth knowing

- **Test files get an empty environment.** Nothing of yours is copied and no
  option adds it back. A test that needs a value receives it by injection. A
  test that starts a program by bare name will not find it.
- A test file is named by path (`.js`, `.ts`, `.mjs`, `.mts`, `.cjs`, `.cts`).
- `node --test` reads a file argument as a glob pattern and can silently run
  nothing, or another file. So every part of the file's full path, parent
  directories included, may hold only `A-Z a-z 0-9 . _ - @ + = , ~` and space
  (on Windows also `\` as a separator and a leading drive letter). Anything else
  is a usage error. A checkout under such a directory, for example
  `Program Files (x86)` or one with non-ASCII letters, cannot be tested.
- `--self-corpus` takes no test files.
- A run is stopped after 10 minutes or 16 MiB of output. Stopping it ends the
  `node --test` process; a grandchild it started may outlive it.
- `TF_CORPUS` may name another copy of the self-corpus (a `.tfv` file). When it
  is set, no other copy is read: if it is missing, the run fails.

## Ports

`src/host-ports.ts` mirrors `host-tap-out`, `host-report`, `host-text-read` and
`host-test-run`. They are hand-written bridges, to be generated from Warrant
capability contracts; no drift check exists yet. It is an in-package mirror, not
a `*-contracts` dependency, because contract test kits run on test-bootstrap
(KILN22 P27). Each adapter in `src/cli.host.ts` takes the Node functions it
calls, so tests pass fakes.

Known gaps against the contracts: the text reader refuses a link at the file
itself but does not check the directories on the way to it; a seed reaches the
runner port and travels no further, since no test file reads one.

`bin/resolve-ts.mjs` lets Node load `cli-builder`, `state-machine` and
`directed-graph` from their TypeScript sources.

## Testing

`BUILD` runs the tests under `node:test` with `node:assert` (not under the
library the command runs), requires 95% of lines and branches per source file,
and runs the self-corpus sabotage check through the command.
