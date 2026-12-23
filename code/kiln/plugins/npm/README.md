# Kiln plugin: npm and TypeScript

Kiln's core knows nothing about any language (KILN22). This package is where the
npm and TypeScript knowledge lives: tool pins and probes, `UV_USE_IO_URING=0`,
`node_modules`, `npm ci --ignore-scripts`, the compiler, and how to decide that
a test run proved something. It is compiled into `kiln` and pure: it is given
bytes and returns values.

## Rules

| rule | kind | runs |
|---|---|---|
| `npm-ci` | fetch (network) | `npm ci --ignore-scripts --no-audit --no-fund` |
| `ts-build` | exec | `tsc -p tsconfig.json` |
| `ts-node-test` | exec | `tsc -p tsconfig.<action>.json`, then `node --test` |

Actions named `install:<dep>` and `dep:<dep>` run in the sibling directory the
manifest names as `file:../<dep>`.

## The test gate

A `ts-node-test` action passes only if all of this holds:

- every step exits 0;
- the report has no failure, skip, todo or cancellation, its summary counts
  agree, and the passing names (`suite › test`) are exactly the declared ones,
  and equal `tests/expected-tests.txt` when the package has one;
- every `src/**/*.ts` except `src/index.ts` has its own coverage record with at
  least 95% of lines and 95% of branches; an empty, duplicated or malformed
  report fails;
- `src/` holds only directories and regular `.ts` files;
- no source says `node:coverage`, `@ts-nocheck`, `@ts-ignore` or
  `@ts-expect-error`;
- `src/index.ts` holds only comments and `export ... from` statements;
- the `*.test.ts` files under `tests/` are exactly the declared ones, and none
  uses `.skip` or `.todo` or asks which mode it is in.

`controls_test.go` plants each fault; `../../../programs/go/kiln/pilotcmd_test.go`
plants the main ones against the real runtime.

## Never-pass

`judgeNeverPass` (in `neverpass.go`) holds the rules for the sabotage run. No
rule runs it yet: the test library's preload is not on the main branch.

## What it does not catch

- A test with no assertion passes by name until the never-pass run exists.
- A test can print an asserted marker itself, detect the sabotage mode from
  error messages, or assert something trivial.
- Code started by a test could overwrite the coverage file after the runner
  writes it.
- A pull request can edit the declared names and the checks' inputs; judging
  from the base branch has to cover that.

## Port names

`Reader.ReadFile` and `Reader.List` are a hand-written mirror of the planned
VER38 Warrant host contracts (`host-text-read`, `host-entry-list`), to be
replaced by generated interfaces. The test result (`status`, `tap`, `lcov`)
is the last step's exit status and output plus `Result.Reports`, matching
`host-test-run` in shape, not in interface.
