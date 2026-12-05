---
title: Agent engineering from first principles
date: 2026-11-30
excerpt: What happens when agents work from versioned specifications and assemble components whose behaviour can be checked independently? A short tour of the contracts, checks and records that hold the repository together.
---

# Agent engineering from first principles

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

Coding Adventures began on 18 March 2026 (commit `f5bc074e31`) as a way to
learn how a computer fits together by rebuilding its layers. It also became the
place where we work out how agents should build software. The working habits
appeared early. The first commit added a file of working instructions for
agents and an empty lessons log. The first lesson followed the same day
(`42e40fb358`), and so did a directed-graph library, BUILD files, a build tool
and CI (PR #9). Within the first week, PR #202 added a skill for monitoring a
pull request's CI and PR #205 added a separate pre-push security review.

## Define the interfaces

The most reusable result of a small experiment is often its contract. A JSON
file says which commands, flags and arguments a tool accepts, and CLI Builder
turns it into parsing, validation and help (`code/packages/go/cli-builder/README.md`).
The benchmark runner embeds its contract,
`code/programs/go/benchmark-tool/benchmark-tool.json`, with `go:embed` and
hands it to the Go CLI Builder. The Adj-Lang driver does the same in Rust.

Languages get the same treatment. A `.tokens` file defines vocabulary, a
`.grammar` file defines structure, and the grammar tools compile them into data
a lexer and parser consume. The Go and Rust JSON parsers carry grammar data
generated from `code/grammars/json/json.grammar`, and the Python JSON lexer is
compiled from `json.tokens`. Warrant's surface syntax lives in
`code/grammars/warrant/` and goes through the same compiler. That directory's
README is candid about the limit: a few version-1 rules the grammar cannot
express are enforced by a hand-written parser layer.

## Check the decisions

Adj-Lang applies the principle to reasoning. `adj-lang-cli` reads a rulebook
and observations, runs the reasoner without any model calls, and prints a
decision plus a proof trail in which every step cites its source. A second
binary, `adj-verify`, re-executes the work instead of trusting the trail: it
re-unifies facts, re-runs negated subgoals and re-multiplies every log-odds
contribution. It reports two verdicts. `verified` means every step
re-executed. `fully_verified` also requires every quoted span to match a
pinned source snapshot. The README states that the current standard library
records source labels rather than pinned spans, so today it reports
`verified: true, fully_verified: false`
(`code/packages/rust/adj-lang-cli/README.md`). Adjudication is at Research
status in our portfolio vocabulary (PF00 §2.2).

A runnable Warrant source showcase is being added separately. We will link it
once it is on main.

## Compose working products

The IRC architecture spec (PR #651, April 2026) names the pattern a Russian
Nesting Doll: each layer exposes a stable interface to the layer above, so a
deeper implementation can replace it without touching the application logic
(`code/specs/irc-architecture.md`). Its end goal, an IRC server on bare metal,
is a design target in that spec.

Venture applies the idea to a browser. `venture-browser-core`, in Rust, owns
navigation and the URL-to-paint pipeline. A shared Mosaic package authors the
chrome once, and each native host supplies only the page surface
(`code/programs/mosaic/venture-browser/README.md`). Venture is a Prototype.
Its one prerelease, `venture-v0.9.1`, publishes `SHA256SUMS`, generated
projects and Linux, macOS and Windows archives. It ships libraries and host
projects to build, not a ready-to-run browser (PF00 §S6c). Trestle, the task app, is Live: release
`task-app-v0.5.15` carries a release manifest, `SHA256SUMS`, and bundles for
Linux, macOS, Windows and the web.

## Limit what each layer can do

Replaceable components make it easier to see where authority belongs. Kiln's
Linux sandbox builds a new root from an allowlist (read-only host tool paths,
the writable checkout, fresh empty temporary directories) and runs the step in
an empty network namespace. Its
trace classifier records which paths a step observed and lists every reason a
trace cannot be trusted (`code/programs/go/kiln/README.md`, sections "Sandbox"
and "Trace classification"). Kiln is still a Prototype: it has no native
`build` command yet (`code/specs/KILN-BACKLOG.md`).

Forme's landing-page workflow splits the same way.
`.github/workflows/deploy-root.yml` builds with `contents: read` and writes
`CHECKSUMS.sha256` over the output. A separate job, which runs only on pushes
to main, holds `contents: write`, checks the artifact with `sha256sum -c`, and
publishes to the root of the Pages branch while preserving the sub-app
directories.

## Close the loop with lessons

Lessons record what went wrong, what the fix was and what to do differently
(the template in `code/scripts/lessons.py`). The repository's agent
instructions tell every agent to read `lessons.d/_meta.md` and the categories their work touches before
implementing. The log started as a single `lessons.md`. Because every branch
appended to it, concurrent PRs kept conflicting on it and auto-merge stalled.
PR #15145 (merged 14 September 2026) split the 640 KB file into one file per
lesson, 502 at the time. As of `f3807c8a39` there are 2,416:

```sh
git ls-tree -r --name-only origin/main lessons.d/ | grep -v _meta.md | grep -c '\.md$'
```

Those files, read beside the PR and CI history, show how the workflow changed
from one experiment to the next.
