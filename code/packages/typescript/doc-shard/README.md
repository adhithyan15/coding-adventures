# @coding-adventures/doc-shard

Keep a Markdown changelog or backlog as a directory with one file per entry, so
two branches that each add an entry add two different files and never conflict.
Splitting and joining are byte-exact, the order is the same on every machine,
and two different entries never get the same filename.

This is the repository's `doc-shard-cli`: what CLAUDE.md rule 12 means by
"shard it first", and what CI's "Verify sharded documents rebuild" step runs.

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

and build it before anything that imports it (`npm ci && npm run build`), since
it ships compiled output in `dist/`.

## Usage

From the command line, at the repository root's `code/packages/typescript/doc-shard`:

```sh
npm run check:doc-shards                      # every registered document; what CI runs
npm run check:doc-shards -- path/to/CHANGELOG.md
npm run unshard:docs -- path/to/CHANGELOG.md  # render the local, ignored view
npm run shard:docs -- path/to/CHANGELOG.md    # split a document into X.d/
npm run backlog:id -- "A new subject"         # the next curriculum backlog id
node dist/cli.js --list append-only-globs     # what CI forbids deleting
node dist/cli.js --list render-targets        # what CI forbids tracking
```

`--check` cannot see a deleted shard or a re-tracked rendered view, because
both leave a tree that still rebuilds. CI's "Guard sharded documents against
deletion and re-tracking" step (in `ci.yml`'s contracts job) catches them with
git, using the two `--list` outputs, so a new plan is guarded as soon as it is
registered.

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
`host` of `{ args, root, files, stdout, stderr }`; the tests do exactly that.

## Testing

```sh
npm ci --prefix ../test-bootstrap && npm run build --prefix ../test-bootstrap
npm ci && npm run build && npm test
```

The tests run on `node:test` through `@coding-adventures/test-bootstrap`, with
coverage thresholds of 95% lines and functions and 90% branches. They include
the byte-exact round trip of every registered document in this repository,
ports that record every call or fail with a chosen errno, and the CLI against a
throwaway repository root with a negative control for each check.

## Limitations

- The plan table is compiled in. Registering a document means editing
  `src/plans.ts` and adding its rendered view to `.gitignore`;
  `tests/doc-shard.test.ts` checks that they agree. The CI guards follow the
  table on their own.
- The CI guards trust the pull request's own copy of the table: a change that
  removes a plan and deletes its shards passes them. That is a reviewable edit
  to `src/plans.ts`, as it was a reviewable edit to the workflow before.
- The repository root is found from the CLI's own location, so the CLI checks
  the checkout it is installed in, not the current directory.
- A document whose parent directory does not exist stops the run with `ENOENT`
  rather than being reported missing.
- Fence tracking follows the opening character only, not the run length. That
  can only make a section larger than a strict CommonMark parser would, never
  cut a code block in half.
- The 51 curriculum documents in the plan table, and the backlog ids, move
  to the human-languages repository at cutover (REPO01 Phase 4).
