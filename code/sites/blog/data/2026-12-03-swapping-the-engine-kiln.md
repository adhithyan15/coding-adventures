---
title: Swapping the engine while the car is running: Kiln
date: 2026-12-03
excerpt: Kiln is our design for replacing the build tool. Here is what it is meant to make impossible, how we are swapping it in without stopping CI, and what does not exist yet.
---

# Swapping the engine while the car is running: Kiln

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

The last post ended with four root causes behind our build failures:
undeclared inputs, shared mutable state, shell as the interface, and
guesswork about what a change affects. This post is about Kiln, the build
system we are designing to remove them, and about how we are introducing it
without a flag day. We start with the part you should not skip: Kiln cannot
build a repository package yet.

## What is and is not done

Stated up front, using the repository's own wording (KILN00's Status
section and `KILN-BACKLOG.md`):

- **Kiln has no native `build` command.** Its command line exposes
  `version`, `verify-vectors`, `plan`, `legacy-plan`, `explain`, `record`,
  `record-merge` and sandbox helpers.
- **No package has been migrated.** All of the repository's 6,170 `BUILD`
  files (the backlog's 2026-11-30 count) are still run by the Go build
  tool.
- **We have no cache-savings data.** There is no measurement showing Kiln
  saves CI time, because it does not skip anything in CI yet.
- **The sandbox is Linux/amd64 only**, and on CI runners it needs an AppArmor
  sysctl lifted before it can create the user namespaces it uses.

Everything below should be read with those four lines in mind. Our evidence
status for Kiln is *tested*: unit tests, golden vectors and a CI gate. It is
not *proved* and it is not yet *live*.

## The design, as a table of failures it should prevent

KILN00 (#19218, accepted as a design direction on 2026-11-11) describes Kiln
as "Make with three things Make never had": content hashes instead of
timestamps, a private copy of the world for every build step, and a planner
that sees the whole graph before anything runs. Here is how that maps onto
the failures from the previous post.

| Failure class (lesson) | Kiln design that removes it |
|---|---|
| A step `cd`s into a sibling package and reads undeclared inputs (`a-build-step-that-cds-into-or-names-another-package-needs-a`) | Inputs are declared, and each action runs in a fresh work root outside the repository. A traced read set (KILN04) records what a step actually read. |
| A package without a BUILD file is invisible (`a-package-with-no-build-file-is-invisible-to-ci-it-is`) | The planner works from declarations over the whole graph. |
| POSIX syntax under `cmd /c` (`a-posix-env-assignment-prefix-in-a-build-line-breaks-on-windows`) | Steps are argument vectors with no shell, in one platform-neutral file. |
| One hung child eats the job (`a-build-step-with-no-timeout-lets-one-hung-child-consume-a`) | Actions are supervised with deadlines. |
| A test that walks the whole repository is never selected by a diff | Read-set tracing: the planner is told what a step read. |
| A cache keyed by a workspace-wide glob (`an-action-cache-keyed-on-a-workspace-wide-hashfiles-glob-can-fail`) | Action keys are SHA-256 over a canonical, length-framed encoding, checked against golden vectors. |
| Secrets leak into children; pull requests poison a shared cache | Environment scrubbing (`envscrub`). Only a trusted default-branch run (a push or a schedule) may write the shared ledger. |
| Third-party tooling risk | Zero third-party Go dependencies, enforced by `TestNoThirdPartyDependencies`. |

The key encoding is a good example of what "design out" means. KILN00 notes
that an earlier design (B02) sorted the command strings of a recipe, and that
this was a bug: argument and step order are meaningful. The key encoding keeps
them in order. Per KILN02, an implementation must refuse to produce a key
rather than repair its input, and `kiln verify-vectors`
checks it against golden vectors in
`code/specs/fixtures/kiln/key-vectors-v1.json`.

One failure class is not in the table, on purpose. Two pull requests that
each pass and then combine into a red main (class 7 in the last post) is a
merge-queue problem. Kiln does not solve it, and the design does not
pretend to.

## Why the swap is incremental

We have done a build migration before. The Starlark effort was designed to
fix part of this and stalled at 85 files. Its rules declared only sources and
dependencies, so converting a package bought slightly better change
detection and nothing else, and nothing pulled the other 5,500 files
across. KILN00 draws the lesson in one line: the value has to arrive before
the migration.

That is why the first stages do not touch a single BUILD file. Here is what
exists, in the order we built it.

**Reading today's BUILD files.** `kiln legacy-plan` consumes the Go build
tool's exported graph (the `-emit-kiln-graph` flag, #19249) and computes
keys for shell BUILD files as they are. Legacy builds still run in place,
without isolation. The static key over a package and its transitive
dependencies is kept as a diagnostic upper bound, and reuse is meant to be
decided by traced read sets instead.

**Watching real builds.** `kiln record` runs a legacy build under a tracer
with a scrubbed environment and writes down what it actually read, and
`kiln record-merge` joins the shards into a ledger. #19280 added traced
read-set digests, weak and strong keys and the golden vectors, and #19337 added
the pre-build half of the shard recorder. This is the shadow stage of the
migration plan (KILN00 §15, stage M2): it computes predictions beside
the real flow and skips nothing. The plan is to compare every predicted
cache hit with the actual result of a forced full build, re-run any
disagreement at the same commit, and treat a repeat failure as a soundness
bug.

**A sandbox that has to pass.** The tracer and sandbox use seccomp and
`strace`. A dedicated `kiln-sandbox` job exercises them, and it is part of the
required CI gate: the `ci-gate` job lists it among its `needs` in
`.github/workflows/ci.yml`. #20453 extracted that job into a reusable
workflow so that editing the sandbox no longer selects unrelated platform
gates. That PR's description reports that a recent sandbox change had selected
27 gates for eight affected Go packages.

**A native planner, one package wide.** #20397 added `kiln plan --root DIR
--package REL`, which plans a single package written in Kiln's own `kiln 1`
syntax: literal inputs, tools and outputs, `build` and `test` phases, and
argument-vector steps. It uses the repository's shared token and grammar
files rather than a hand-written parser. It rejects rules, `fetch`,
interpolation and anything else outside that slice with explicit errors, and
it makes no key or cache claim. KILN01, the language specification, is still
a draft.

## What comes next

The backlog orders the remaining work, and it is explicit that the next item
is not the exciting one. The immediate target is keeping required
pull-request checks under ten minutes, which is measured and in progress
(items L0, S0 and T0). The native-replacement items follow:

1. **N2:** execute one planned action in a private work root with scrubbed
   environment and no network.
2. **N3:** migrate one small real package. The current candidate is
   `code/packages/go/bitset`, one of 46 similar candidates, and it must
   build and test natively on Linux, macOS and Windows.
3. **C0:** hybrid CI discovery, where native packages go to Kiln and the
   rest stay with the existing selector.
4. **X0:** retire `BUILD_windows` and the legacy hard-coded language logic.

None of these has started merging. Items H0 and M0 decide whether the
shadow ledger's cache reuse is worth keeping and how batches of packages
migrate, and both depend on measurements we do not have.

## How to check any of this yourself

```sh
cd code/programs/go/kiln
go test ./internal/key ./internal/envscrub ./internal/host ./internal/ledger
go test -run Plan .
```

The first command runs the key, environment, host and ledger packages. The
second runs the native planner's vectors. If a claim in this series does not
trace to a pull request, a file in the repository or one of those commands,
please treat it as unverified.
