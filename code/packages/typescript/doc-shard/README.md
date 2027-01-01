# @coding-adventures/doc-shard

Keep a Markdown changelog or backlog as a directory with one file per entry, so
two branches that each add an entry add two different files and never conflict.
Splitting and joining are byte-exact, the order is the same on every machine,
and two different entries never get the same filename.

This package provides a standalone `doc-shard-cli` for the repository's
sharded Markdown documents. The curriculum package continues to provide
the existing repository entry point during the extraction.

## Why

A document that every pull request appends to — a package changelog, the
curriculum backlog — is a merge conflict on every pair of concurrent branches:
both add their entry at the top, on the same lines. Measured on the curriculum
before this existed, `BACKLOG.md` was touched by 100 of 200 consecutive commits,
and one pull request went dirty three times with `CHANGELOG.md` as the only
conflict, while none of its 4,000 other files conflicted.

So `X.md` becomes `X.d/`:

```
CHANGELOG.d/
  _meta.md                                          everything above the first entry
  00010-ADDED-WRITING-PRACTICE-1a2b3c4d.md          the oldest entry
  00020-FIXED-THE-TAMIL-LIGATURE-GAP-3f9c2a1b.md    the next one
```

Each filename is a zero-padded **rank** (the join order), an ASCII **slug** for
people running `ls`, and an eight-hex **digest** of the entry's first line,
which is its identity: the slug alone can collide (`Tamil ர` and `Tamil த` fold
to the same slug), the digest does not. A newest-first document gives its top
entry the highest rank, so adding an entry is always "max + 10", never a rename.

`CHANGELOG.md` itself is then only a local rendered view. It is gitignored and
never committed, because committing it would bring the conflict back.

## How it fits

- `src/doc-shard.ts` — split a document at its entries (a heading level, a
  top-level bullet, or a numbered table row), name the shards, join them, and
  read a shard directory with every guard: no symbolic links, no malformed
  names, no empty directory, no shard that does not start with its entry.
- `src/plans.ts` — `DOC_SHARD_PLANS`, the registered documents. The CLI only
  ever operates on a document in this table.
- `src/operations.ts` — shard, unshard, check, and `runDocShardCli(host)`.
- `src/files.ts` — the `DocShardFiles` port, `scopeDocShardFiles`.
- `src/node-files.ts` — the `node:fs` binding (`./node` subpath).
- `src/cli.ts` — the command-line program (`./cli` subpath).
- `src/backlog.ts` — the curriculum backlog's concurrency-safe ids.

**File access is injected** (CLAUDE.md rules 16-19). The library never imports
`node:fs`: every function that touches a file takes a `DocShardFiles` port as
its first argument. Only `src/node-files.ts` imports `node:fs`, and only the CLI
passes it in, after narrowing it per document with `scopeForPlan` to that
document's file, its `.d/` directory and the entries directly inside it. A
library bug that computes any other path fails with "outside the granted scope"
instead of touching it.

The port is written by hand for now. The TypeScript capability generator
(D21a) does not yet emit write, list, create or delete interfaces, so
`src/files.ts` is an interim bridge that names the D21 `fs` action each method
maps to, and records the ones with no action yet (no-follow `lstat`,
`realpath`, exclusive create) as gaps.

The package moved here from `human-language-data` (spec REPO01, phase 1a). That
package depends on this one and keeps a thin wrapper for its corpus tests.

## Install

Not published yet. Inside this repository, depend on it by path:

```json
"dependencies": { "@coding-adventures/doc-shard": "file:../doc-shard" }
```

Build the checkout dependencies in order with `sh -e ./BUILD`. The package
exports compiled code in `dist/`. The checkout commands load the linked
TypeScript dependencies with the same resolver as the package tests.

## Usage

From the command line, at the repository root's `code/packages/typescript/doc-shard`:

```sh
npm run check:doc-shards                      # every registered document
npm run check:doc-shards -- path/to/CHANGELOG.md
npm run unshard:docs -- path/to/CHANGELOG.md  # render the local, ignored view
npm run shard:docs -- path/to/CHANGELOG.md    # split a document into X.d/
npm run backlog:id -- "A new subject"         # the next curriculum backlog id
node --import ./tests/resolve-ts.mjs dist/bin.js --list append-only-globs
node --import ./tests/resolve-ts.mjs dist/bin.js --list render-targets
```

`--check` validates the documents rebuilt from their shards. The Books workflow
checks history deletions and tracked rendered files separately. The `--list`
commands print the corresponding paths for comparing the standalone registry
with that workflow's lists.

After changing a registered path or its deletion policy, run `npm run build`
and `npm run sync:guard-inventory`. The test commands require the committed
`guard-inventory.json` to match the compiled registry byte for byte. The
inventory carries the paths and append-only policy for the protected CI move.

A new changelog entry is a new file. Name it with the rank above the current
highest, the slug and the digest of its first line; the CLI's `--check` refuses
any other name.

From code, pass the port explicitly:

```ts
import { DOC_SHARD_PLANS, scopeForPlan, unshardDocContents } from "@coding-adventures/doc-shard";
import { nodeDocShardFiles } from "@coding-adventures/doc-shard/node";

const plan = DOC_SHARD_PLANS[0];
const files = scopeForPlan(nodeDocShardFiles, repositoryRoot, plan);
const document = unshardDocContents(files, repositoryRoot, plan);
```

To run the CLI's behaviour without a process, call `runDocShardCli` with a
`host` of `{ args, parseCommand, root, plans, files, stdout, stderr }`. The CLI
composition binds the repository’s CLI Builder to a declarative command spec.

A separate checkout can compose the CLI from its own small entry point.
Bind the root to the entry point’s repository and pass that repository’s
registered plans:

```ts
import { fileURLToPath } from "node:url";
import { main } from "@coding-adventures/doc-shard/cli";
import { plans } from "./doc-shard-plans.js";

const root = fileURLToPath(new URL("./", import.meta.url));
process.exitCode = main(process.argv.slice(2), { root, plans });
```

The npm command refuses a missing checkout binding before opening a document.

## Testing

```sh
bash BUILD
```

The tests run on `node:test` through `@coding-adventures/test-bootstrap`, with
coverage thresholds of 95% for lines, functions, and branches. They include
the byte-exact round trip of every registered document in this repository,
ports that record every call or fail with a chosen errno, and the CLI against a
throwaway repository root with a negative control for each check.

## Limitations

- Register a document in `src/plans.ts`, keep the existing curriculum registry
  and Books guards in sync, and ignore the rendered view in `.gitignore`.
  The package tests verify that its registered paths are covered by those guards.
- The repository root is found from the CLI's own location, so the CLI checks
  the checkout it is installed in. A separate checkout can supply an explicit binding.
- A document whose parent directory does not exist stops the run with `ENOENT`
  rather than being reported missing.
- Fence tracking follows the opening character only, not the run length. That
  can only make a section larger than a strict CommonMark parser would, never
  cut a code block in half.
- The 51 curriculum documents in the plan table, and the backlog ids, move
  to the human-languages repository at cutover (REPO01 Phase 4).

## Bind an installed command to a checkout

Put a JSON binding file at the destination checkout's root.

```json
{
  "version": 1,
  "plans": [
    { "path": "docs/CHANGELOG.md", "headingLevel": 2, "newestFirst": true }
  ]
}
```

Pass the binding file before the command. The command can run outside the
checkout because the binding file fixes the root and registered paths.

```bash
doc-shard-cli --checkout /checkout/doc-shard.json -- --check docs/CHANGELOG.md
```

Omitting the binding retains the source-checkout command. An installed
package outside that source layout requires an explicit binding.
