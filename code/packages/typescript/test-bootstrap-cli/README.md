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
test-bootstrap tests/a.test.ts tests/b.test.ts      # run test files
test-bootstrap --sabotage never-pass tests/a.test.ts # must fail (negative control)
test-bootstrap                                       # run the self-corpus
test-bootstrap --sabotage always-pass                # must fail (TF01 section 6)
test-bootstrap --help
```

From a checkout: `node code/packages/typescript/test-bootstrap-cli/bin/cli.mjs`.
Node 22.18 or later.

Exit status: `0` passed, `1` a test failed or the run could not be made, `2`
the command line was wrong.

`--reporter`, `--filter`, `--bail` and `--timeout` are accepted and have no
effect, as before the command moved here.

## Rules worth knowing

- **Test files get an empty environment.** Nothing of yours is copied and no
  option adds it back. A test that needs a value receives it by injection. A
  test that starts a program by bare name will not find it.
- A test file is named by path (`.js`, `.ts`, `.mjs`, `.mts`, `.cjs`, `.cts`).
  A path holding `* ? [ {` is refused, because `node --test` reads it as a
  pattern.
- A run is stopped after 10 minutes or 16 MiB of output. Stopping it ends the
  `node --test` process; a grandchild it started may outlive it.
- `TF_CORPUS` may name another copy of the self-corpus (a `.tfv` file).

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
