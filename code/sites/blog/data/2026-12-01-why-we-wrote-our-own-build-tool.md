---
title: Why we wrote our own build tool
date: 2026-12-01
excerpt: One repository, up to eighteen language lanes per package, and a build tool that kept pull-request CI near five minutes until the repository outgrew it.
---

# Why we wrote our own build tool

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

This is the first of three posts about the build system behind
coding-adventures. This one covers why it exists and what it did well. The
second covers how it failed us. The third covers what we are building to
replace its engine without stopping the repository.

## The problem

Most packages in this repository exist in more than one language. The
numbers vary by package, but a package can exist in up to eighteen language
lanes. Many packages also depend on other packages in the same lane, and a
change to a low-level package ripples outward.

CI has three jobs to do. It has to build and test only what a change
affects. It has to do that in parallel. And it has to do it on Linux, macOS
and Windows.

The usual answer to "build a big monorepo correctly" is a hermetic build
system in the Bazel family. We looked at that shape and decided against
adopting one, for a practical reason: with this mix of languages, it would
mean rewriting every package as a build graph before getting any benefit. We
wanted the benefit first and the rewriting never.

So the build system started as the thing it still is: a directory of
packages, each with a `BUILD` file that is plain shell, one command per line.
The tool's job is to decide which of those files to run, and in what order.

## Where it started

The first Go package in the repository was a directed graph. Pull request
#9, merged on 2026-03-18, added it together with the first build tool and the
CI workflow that compiled that tool from source before building anything
else. The directed graph gave the tool three things it still relies on:
a topological order, groups of packages that are independent of each other
(a "level"), and an `affected_nodes` query that returns everything downstream
of a changed node.

Two decisions made in those first days still hold:

1. **Git is the source of truth for what changed.** The tool runs
   `git diff origin/main...HEAD`, maps each changed path to a package by
   path prefix, and asks the graph for that package's dependents. There is no
   cache file to go stale. #9 says this directly: git diff is the source of
   truth for change detection.
2. **A package is whatever has a `BUILD` file.** The first version routed
   discovery through hand-maintained `DIRS` files, which became a merge
   conflict magnet as soon as several agents added packages in parallel.
   #16 replaced them with a recursive walk where the presence of a `BUILD`
   file is sufficient; discovery went from 77 packages to 88 on that PR, and
   #17 removed the `DIRS` files altogether.

A week later, #146 added a `--detect-languages` flag. CI became two jobs:
a short detect job that prints which toolchains the change needs, followed
by the real build that installs only those. A TypeScript-only change no
longer installs Rust or Elixir.

## How the Go concurrency works

The executor (`code/programs/go/build-tool/internal/executor/executor.go`)
does four things worth describing, because they are the reason the tool
stays small.

- **Levels from the graph.** The directed graph returns independent groups
  in topological order. The executor runs one level at a time.
- **A goroutine per package, a semaphore per run.** Inside a level, each
  package gets a goroutine. A buffered channel of size `-jobs` acts as a
  counting semaphore: a goroutine sends to it before it starts and receives
  from it when it finishes, so at most `-jobs` packages run at once. A
  `sync.WaitGroup` closes out the level.
- **Failure skips dependents.** If a package fails, its transitive
  dependents are marked `dep-skipped` instead of being run against a broken
  prerequisite.
- **Named resource locks.** Some state cannot be shared even between
  independent packages, such as a shared opam switch or a shared package
  cache. Packages declare the resource they touch through a `global:` key
  and the executor hands out one reader-writer mutex per key.

The fifth thing was added later, in #19483: every command runs under
`exec.CommandContext` with a default 90-minute deadline, and a timeout kills
the whole process tree (a process group on Unix, `taskkill /T /F` on
Windows). We come back to why in the next post.

## What it bought us

We measured median and 90th-percentile pull-request CI wall-clock time,
counting only the first attempt of runs that succeeded and including time
spent waiting for a runner. The data comes from the GitHub Actions API.

| Date (2026) | p50 minutes | p90 minutes |
|---|---|---|
| May 15 | 5 | 7 |
| Jun 15 | 5 | 7 |
| Jul 15 | 9 | 11 |
| Aug 15 | 11 | 17 |
| Sep 15 | 21 | 49 |
| Oct 15 | 53 | 111 |
| Nov 25 | 120 | 184 |

The first two rows are the result we are proud of: a median of about five
minutes, with a ninetieth percentile of seven. By month-end the repository had grown from
1,014 `BUILD` files at the end of March to 6,191 at the end of November
(counted with `git ls-tree` at each month-end commit).

The rest of the table is the honest part. The tool did not stop working in
July. The repository grew, CI gained macOS and Windows lanes, and the
runners we share with everything else started to queue. Pull request #13854
measured one stretch: a mean of 91 minutes of wall clock against 48 minutes
of actual execution across sixteen jobs, with the first job waiting a median
43 minutes for a runner. About 70 percent of the wall clock was queueing. The
fix there was to let the planner decide which Actions jobs a change needs at
all, and to stop starting jobs that could not matter.

We do not claim that the build tool kept CI fast. We claim that its
design (diff selection, parallel levels, only the toolchains you need) held
CI at about five minutes through June, and that growth, cross-platform lanes
and runner capacity are what took it past that. The current target in
`KILN-BACKLOG.md` is required pull-request checks under ten minutes. That
target is in progress, not met.

## What it cost

Keeping every language native has a price, and we paid it. `BUILD` files are
shell, so nothing stops one from reading a file it never declared. A
validator (#362, enabled by default in #366) polices what it can, but it is
a linter, not a sandbox. The next post is a catalogue of what that price
looked like in practice.

## Reproducing the selection step

From a checkout of the repository:

```sh
cd code/programs/go/build-tool
go build -o /tmp/bt .
/tmp/bt -root ../../../.. -dry-run -diff-base HEAD~5
```

The dry run discovers every package, resolves the graph, validates every
`BUILD` file, and prints how many packages the diff would build. On our
checkout at the end of November it reported 6,160 packages discovered.
