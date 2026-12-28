# CI-S24: TypeScript `file:` dependency install order

## Status

Implemented in `code/scripts/check_ts_file_deps.py`, run on every PR and main
push by the `contracts` job through
`code/scripts/portfolio_checks.d/ts-file-deps.json`. This is part 1 of
[#24083](https://github.com/adhithyan15/coding-adventures/issues/24083). Part 2
(running consumers' BUILDs from a clean tree) is **not implemented**.

## Why

PR CI can pass on build output that another package's BUILD left behind in the
same workspace. #23913 pointed `directed-graph`'s plain `import` entry at
`dist/`; its PR was green and 102 consumer BUILDs failed from a clean checkout
with `ERR_MODULE_NOT_FOUND` (#24070). In-repo consumers link `file:`
dependencies and do not build them.

A test inside the library would not run when a *consumer* is added, so this is
a repository-wide metadata check. It runs on every change, because the
`contracts` job is unconditional; no CI gate entry is needed.

## Scope

Every directory under `code/packages/typescript/` and
`code/programs/typescript/` that has a `package.json` and a BUILD file. Each
BUILD file the build tool runs (`BUILD`, `BUILD_linux`, `BUILD_mac`,
`BUILD_mac_and_linux`, `BUILD_windows`) is judged on its own.

The **closure** of a package is every directory reachable through `file:`
specifiers in `dependencies`, `devDependencies`, `optionalDependencies` and
`peerDependencies`, wherever it lives. `npm ci` links all four.

## Rules

| Kind | A BUILD file breaks the rule when |
|------|-----------------------------------|
| `missing-install` | a closure member is never installed |
| `late-install` | it is installed only after the package's own first install, build or test step |
| `install-order` | for an edge `A -> B` inside the closure, `A` is installed before `B` (not reported inside a dependency cycle) |
| `unbuilt-entry` | a closure member's plain entry is build output and it is not built before the package's own first build or test step |
| `unresolved-dependency` | a `file:` target has no tracked `package.json` |

**Plain entry** is what `import "name"` resolves to under Node: the `"."` entry
of `exports`, taking the first key in file order among `node`, `import` and
`default`; `main` only when there is no `exports`. It is **build output** when
it lies under `dist/`, `dist-*/`, `build/`, `lib/` or `out/` and is not a
tracked file.

## What counts as installing and building

BUILD files are parsed as data, one fresh shell per line, starting in the
package directory. `cd`, `pushd`/`popd`, `--prefix`, `sh -c` and `bash -c` are
followed. A `( ... )` subshell keeps its `cd` to itself under `sh`; under
`cmd.exe` (`BUILD_windows`) parentheses only group, so the `cd` persists.

- **Install:** `npm ci`, or `npm install` with no package argument. A package's
  `prepare` script also builds it, unless `--ignore-scripts` is given.
- **Build:** `npm run build` or `build:*`, `tsc` without `--noEmit` (by `npx`,
  `node .../typescript/bin/tsc` or `-p <dir>`), `vite build`.
- A mention (`echo npm ci`, a comment, a path argument) is neither.

A Starlark BUILD (`ts_library`) installs only its own directory; its `deps`
order builds and install nothing.

## Ratchet

Violations that predate the gate are in `code/specs/data/ts-file-deps/`, one
JSON shard per consumer directory:

```json
{"schema": 1, "consumer": "code/packages/typescript/x",
 "violations": ["missing-install BUILD code/packages/typescript/y"]}
```

The set may only shrink. An unlisted violation fails; a listed one that no
longer happens fails, so a fix deletes its entry in the same change; with
`--base-ref`, a key absent from that ref's baseline fails. Only a ref that does
not contain `code/scripts/check_ts_file_deps.py` (the change introducing the
gate) is not compared; at any other ref an empty baseline is a baseline, and
nothing may be added to it. `--write-baseline` rewrites the shards;
`--base-ref` stops it being used to add entries. It refuses, with exit status 2
and before changing anything, if the baseline directory, a parent of it below
the repository root, or a shard is a symlink or not the expected file type.

Paths and specifiers come from the pull request, so control characters are
escaped before printing: a file cannot start a workflow command in a CI log.
Unreadable JSON, including JSON nested too deeply to parse, is exit status 2. `--report` prints every violation, listed or not.

Shards are deterministic: one file per consumer, a sorted list without repeats,
fixed field order, so regenerating an unchanged tree changes nothing. A new
package that follows the rules adds no shard. One that does not fails with
`NEW` and must fix its BUILD. Two pull requests that shrink the same consumer's
shard conflict in git; resolve it by regenerating, not by hand. Two pull
requests can also each pass and break `main` together (one adds a `file:`
dependency to a library, the other adds a consumer of that library); the next
run reports it as `NEW`, and the fix is in the BUILD file.

## Honest limits

- The parser reads the commands this repository writes. An install hidden in an
  npm script, a `.sh` file, a shell variable or a loop is not seen, and is
  reported as missing.
- Only the `"."` entry is examined. A subpath export into `dist/` is not seen.
- It cannot tell whether a consumer's test runner actually takes the `import`
  condition. Vite and Vitest may take `module` or `development` and load
  source; the rule flags such a consumer anyway, because plain Node would not.
- It does not read the consumer's source, so it cannot tell that a `file:`
  dependency is never loaded by name. Known false positive: `conduit-hello`
  imports `conduit` by relative path into `src/`, yet both its BUILD files
  keep a baselined `unbuilt-entry` for `conduit`, whose plain entry is `dist/`.
- Every `install-order` finding is a departure from the repository's
  leaf-to-root convention; on its own it does not necessarily break a clean
  checkout.
- A `file:` dependency of a dependency is required even when only that
  dependency's `devDependencies`, `optionalDependencies` or `peerDependencies`
  name it.
- Nothing is executed. The clean-checkout job (#24083 part 2) is the check that
  observes behaviour.
