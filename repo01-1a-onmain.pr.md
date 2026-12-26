## Summary

REPO01 phase 1a (both halves). 1a-i: the Markdown document sharder (`doc-shard-cli`) moves out of `human-language-data` into its own package, `@coding-adventures/doc-shard`, so the curriculum can leave this repository without taking repository-wide tooling with it. 120 of the 171 documents it keeps sharded are outside the curriculum.

**What moved, and what changed on the way**

- `doc-shard.ts`, `doc-shard-cli.ts`, `doc-shard-legacy.ts` and their tests move with history (`git mv`) to `code/packages/typescript/doc-shard/`. `DOC_SHARD_PLANS` moves to `src/plans.ts` unchanged.
- **File access is injected** (CLAUDE.md rules 16-19). The library takes a `DocShardFiles` port and never imports `node:fs`. `src/node-files.ts` (the `./node` subpath) is the only `node:fs` binding, and only the CLI (`./cli`) wires it in, after narrowing it per document with `scopeForPlan` to the document's file, its `.d/` and the entries directly inside it. The port is a hand-written interim bridge, because the TypeScript capability generator does not yet emit write/list/create/delete, and `required_capabilities.json` records that gap.
- Tests move from vitest to `node:test` through `test-bootstrap`, with no module mocking. This removes the `doc-shard.test.ts::JS3` entry from the monkey-patch allowlist. 964 tests, 99.7% lines, 98.5% branches, 100% functions.
- `human-language-data` keeps a thin `src/doc-shard-cli.ts` wrapper with the three names its corpus tests import, and its `shard:docs`, `unshard:docs`, `check:doc-shards` and `backlog:id` scripts now run `../doc-shard/dist/cli.js`. `script-ductus` does the same. `local-deps.mjs` also builds a sibling whose `dist/` entry point is missing.
- CI: `ci.yml`'s "Verify sharded documents rebuild" builds `doc-shard` directly. The books and macOS workflows build it before `human-language-data`. Registered with the build-tool boundary (`sync-boundary`), the TypeScript census and the `human-language-corpus` gate (its tests round-trip the curriculum's 51 documents).
- Lessons that named the old paths now name the new ones, plus one new lesson.

**Evidence: old vs new CLI**

The pre-move CLI was built from `1e4dc8a153` and run side by side with the new one on this checkout. Every comparison matched in exit code, stdout and error message (stack frames differ only in file paths and line numbers):

| Case | Count | Result |
|---|---|---|
| `--check` (all, each document, unregistered path, `../` path, no args, bad flag) | 177 | identical |
| `--unshard` each document | 171 | identical output, same 171 files byte for byte |
| `--shard` each rendered document | 171 | same outcome and same resulting `.d/` tree |
| `--backlog-id` (incl. empty and non-ASCII) | 5 | identical |
| Injected faults (stale view, malformed name, wrong digest, two sections in a shard, linked shard, linked `.d/`, missing `_meta.md`, empty shard, non-Markdown file, wrong backlog id, repeated rank, subdirectory) | 12 | identical |

Findings, all true of the old code too and recorded in REPO01 for 1b: unshard-then-shard renames hand-picked ranks in 90 documents (bodies unchanged, and every one renders back byte for byte); a subdirectory inside `.d/` is ignored silently; malformed shards are reported through an uncaught exception with a stack trace.

**1a-ii: the CI guards follow the plan table**

`--check` cannot see a deleted shard of an append-only history or a re-tracked rendered aggregate, because both leave a tree that still rebuilds. Two hand-kept lists in the books workflow guarded them, and both had drifted before (Hindi was in neither). They also sat in a workflow gated on curriculum paths while guarding 120 unrelated documents.

- New read-only `doc-shard-cli --list append-only-globs|render-targets`, derived from `DOC_SHARD_PLANS`.
- New step "Guard sharded documents against deletion and re-tracking" in `ci.yml`'s contracts job (no `if:`). It feeds those lists to `git diff --no-renames --diff-filter=D` and `git ls-files`, and refuses an empty list.
- The books workflow's copies are removed. Before removing them, I diffed them against the derived lists: identical, 147 globs and 171 paths.
- Exercised with git plumbing (temporary index, no working-tree changes):

| Case | Result |
|---|---|
| a clean PR | passes |
| a PR deleting one append-only shard | fails and names it |
| a PR deleting a mutable planning owner | passes, as intended |
| a tracked root `CHANGELOG.md` | fails |
| an empty list | fails, not a vacuous pass |

- Found on the way: three registered documents had no `.gitignore` line (`storage-leveldb-read-write`, `storage-lsm-run-store`, `dom-core`). They have one now, and every plan is pinned with `git check-ignore --no-index`, which also sees the nested `.gitignore` Script Ductus uses.
- CLAUDE.md rule 12 now names the package.

**Security review**

Three rounds on 1a-i, plus one on 1a-ii. No CRITICAL, HIGH or MEDIUM findings. The LOW items were fixed, each with a test that fails without its fix:

- the per-document scope refuses `.`, `..`, unnormalised entry paths, trailing separators, and names Windows reads differently (trailing dot or space, device names, `:` streams);
- the scope no longer widens to where a parent symlink points outside the repository, while still accepting a root-level document and any spelling of the caller's root;
- control characters are stripped from a reported backlog subject;
- the CLI refuses to run outside a repository checkout;
- `ci.yml` installs the package with `--ignore-scripts`.

## Test plan

- [x] `doc-shard`: its BUILD file, run at this head (964 pass; coverage thresholds 95/95/90 met)
- [x] `human-language-data`: full vitest suite with coverage (255 files, 4,219 pass, 92.6% lines vs an 85% floor). This ran before the latest main merge; that merge changed only this package's changelog shards and the plan table, which now lives in doc-shard.
- [x] `node dist/cli.js --check` on the whole repository: exit 0
- [x] old-vs-new differential above
- [x] `test_typescript_tsconfig_portability.py`, `test_ci_gate_registry.py`, `test_capability_taxonomy.py`, `lessons.py validate`, `vitest_legacy_policy.py check`
- [x] security review (see above)
- [x] guard step exercised against a deleting PR, a mutable-owner PR, a tracked aggregate and an empty list
- [x] refreshed on main at ac73d45c22. Main's seven new plans (vm-core, jit-core, image-codec-gif, html-lexer, html-tree-builder, state-machine-tokenizer, http1-client) moved into `plans.ts`. A security review of that delta passed.
- [ ] Windows and macOS runs (CI)

Nothing is published. The usage line now mentions `--list`; everything else the CLI prints is unchanged.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AFQKxb1oUEULoQcWY6Ee4b
