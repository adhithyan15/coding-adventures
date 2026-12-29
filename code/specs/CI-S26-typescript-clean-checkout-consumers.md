# CI-S26: TypeScript clean-checkout consumers

## Status

The build tool mode (`-clean-consumers`) and a `workflow_dispatch`-only
workflow, `.github/workflows/ts-clean-consumers.yml`, are implemented. No pull
request or schedule runs it yet (see "Rollout"). Until then it guards nothing
by itself. Part 2 of issue #24083.

## Purpose

PR CI can pass on build output that another package's BUILD left behind in the
same workspace. #23913 pointed `directed-graph`'s `import` condition at
`dist/`. Its PR was green, but from a clean checkout 102 consumer BUILDs failed
with `ERR_MODULE_NOT_FOUND` (#24070): in-repo consumers load `file:`
dependencies from source and never build them.

This check runs the consumers of a changed library the way a clean checkout
would: all ignored output removed first, and only the consumer's own BUILD.

## Triggers

A TypeScript package or program triggers when, between the merge base and
HEAD, any of these differ:

| What | Detail |
|---|---|
| `package.json` fields | `main`, `module`, `types`, `typings`, `exports`, `type`, `files`, `bin`, `imports`, `typesVersions`, `browser`, `name`; the `prepare` script; the set of `file:` dependency specifiers |
| files under `src/` | added or deleted (a rename is both), test files excepted |
| files an entry field names | added or deleted, the name taken from base or head; `*` patterns match |
| `tsconfig*.json` | `outDir`, `rootDir`, `declarationDir`, `composite`, `noEmit` |

Fields are compared as compacted raw JSON, one field at a time, because key
order inside `exports` decides which condition wins. A manifest that cannot be
read or parsed is a trigger; a manifest the resolver also refuses (over 1 MiB)
ends the run undecided instead. (`tsconfig` comments and trailing commas are
accepted.) Test files are `*.test.*`, `*.spec.*` and anything below `test/`,
`tests/` or `__tests__/`.

Editing the contents of a source file is not a trigger.

## Selection

Candidates are the triggered packages and their dependents, direct or not, that
are TypeScript and have a BUILD for this platform. The walk uses the build
tool's resolver graph, goes through packages that have no BUILD, and adds the
edges that `file:` specifiers describe, so that a renamed or deleted library is
still connected to the consumers that point at its directory.

`-consumer-all` instead takes every TypeScript BUILD with an in-repo
dependency, and samples nothing out.

`-consumer-shard i/n` (1-based) runs one part of a partition of the selection.

### Sampling

Candidates are ordered by `sha256(seed + "\0" + name)`. The seed is
`-consumer-sample-seed`, digits only, so one seed repeats a sample and another
moves it. The sample always holds each triggered package that has a BUILD and
at least one consumer of each (a direct consumer when one has a BUILD). It is
then filled in sample order up to `-consumer-cap` consumers (default 30) and
`-consumer-budget-seconds` of measured time (default 900), skipping one that
does not fit. The mandatory members may exceed both limits. A limit of 0 means
none. Times come from the shard-weights file (`-shard-weights`, default
`code/specs/data/ci-package-durations.json`); an unmeasured package counts as
the median TypeScript package.

## Isolation

The mode deletes files, so it runs only with `-clean-consumers`.

1. Before the first clean, the paths to be cleaned are checked. A modified,
   staged or untracked file that is not ignored, or any file marked
   assume-unchanged, ends the run with exit 2, and nothing is removed.
2. Before every consumer: `git clean -ffdx` of every TypeScript root
   (`code/packages/typescript`, `code/programs/typescript`) and of the
   directory of each non-TypeScript package it depends on, then
   `git restore` of the tracked files that differ there, never a
   skip-worktree one. Git runs through the hardened `gitexec`.
   Starlark BUILDs are evaluated as in a normal build; if one the run would
   execute cannot be evaluated, the run is undecided.
3. The non-TypeScript prerequisites' BUILDs run (Rust and WebAssembly
   providers), in dependency order.
4. The consumer's own BUILD runs. Its TypeScript prerequisites' BUILDs do
   not: running them is what hides the bug.

A failure is retried once, from a fresh clean.

## Old and new failures

With `-consumer-baseline-root DIR`, a consumer that fails twice is run the same
way (clean, providers, BUILD, one retry) in a second checkout. The directory
must be the top level of a worktree, must not be the checkout under test and
must be at the merge base. Top level means that the git directory git uses
there is the one the directory's own `.git` names, either a `.git` directory or
a `.git` file holding `gitdir: <path>` (#24203). An empty `.git` directory is
refused, and so is a `.git` that is a symlink to a directory. A consumer
that fails in both is pre-existing. One that fails at head only, or that the
base does not have, is new. Without a baseline every failure is new.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | nothing triggered, or no new failure |
| 1 | at least one new failure |
| 2 | undecidable: no change list, a tree in the way, a cleaner failure, a cancelled run, bad flags. Never a pass |

`-consumer-report PATH` writes markdown: the triggers with their reasons,
"Ran k of n", the unsampled names, and new, pre-existing and retry-only
results. `-dry-run` selects and reports without touching the tree.

## Rollout

1. **Now: dispatch only.** `ts-clean-consumers.yml` has inputs `full` and
   `base`, `contents: read`, no secrets, no persisted credentials, and a full
   run splits into 4 shards, 2 at a time.
2. **Triage.** Run it full, file what fails at base, and tune cap, budget and
   job time limits from the results.
3. **Next, pull requests** (not in the workflow yet): on `pull_request`, one
   job, merge base of the PR, `-consumer-sample-seed` set to the PR number,
   default cap and budget, baseline worktree at the merge base, not a required
   check until its false-failure rate is known.
4. **Then nightly** (not in the workflow yet): on `schedule`, the 4-shard
   `-consumer-all` matrix against the previous successful nightly commit, so
   that "new" means since then.

## What it does not prove

* Sampling: a pull request run covers some consumers. A break that hits only
  unsampled ones gets through; the nightly full run is the backstop.
* It runs on Linux only. `BUILD_windows` and `BUILD_mac` are not exercised.
* Only TypeScript roots and provider directories are cleaned. Output written
  elsewhere (a global npm or Cargo cache, a shared `target/`) survives from one
  consumer to the next.
* A consumer whose tests do not load the broken entry point passes.
* A change of behaviour with the same entry points, a `tsconfig` option outside
  the list or inherited through `extends` from outside a package, and a file
  outside every package directory are not triggers.
* Packing and publishing are not tested (item 3 of #24083).
* BUILD files are code from the change under test. The clean is not a sandbox:
  a BUILD can do anything the job can, so the job holds read access and no
  secrets.
