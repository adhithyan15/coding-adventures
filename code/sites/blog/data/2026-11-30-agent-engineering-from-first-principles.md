---
title: Agent engineering from first principles
date: 2026-11-30
excerpt: What happens when agents work from versioned specifications and assemble components whose behavior can be checked independently?
---

# Agent engineering from first principles

I started Coding Adventures in March 2026 to learn how a computer fits together
by rebuilding its layers. That also made it a useful place to develop an
agent-assisted engineering workflow. The first week already had a dependency
graph, CI, a lesson log, separate review instructions, and a PR monitoring
workflow. There is a record of how those practices changed over the following
months. [Dated repository history](https://github.com/adhithyan15/coding-adventures/blob/main/code/specs/agent-engineering-portfolio.md#how-the-workflow-evolved)

## Define the interfaces

The most reusable result of a small experiment is often its contract. A JSON
file says which commands, flags, and arguments a tool accepts. CLI Builder
turns that contract into parsing, validation, and help. The same idea applies
to languages. A token file defines vocabulary, a grammar defines structure,
and tooling turns them into data that a lexer and parser can consume. The
benchmark tool embeds a JSON contract. The Go and Rust JSON parsers use
the same grammar, and the Python lexer uses the shared token file.
Warrant uses the same token and grammar split. [CLI contract](https://github.com/adhithyan15/coding-adventures/blob/main/code/programs/go/benchmark-tool/benchmark-tool.json) ·
[Shared JSON grammar](https://github.com/adhithyan15/coding-adventures/tree/main/code/grammars/json) ·
[Warrant grammar](https://github.com/adhithyan15/coding-adventures/tree/main/code/grammars/warrant)

## Check the decisions

Here is one small experiment a reader can reproduce. Write the three-input
majority rule once in Warrant. Its normal checker validates the definition.
The demo generates a standalone function for Rust, Go, Python, TypeScript, C,
and C++. It then checks that generation is stable and runs all eight inputs
in each language against an independent count-based oracle. The output uses
the host language's Boolean operators and naming conventions. The 48 checks
establish the observed behavior of this fixture. [Run the showcase](https://github.com/adhithyan15/coding-adventures/tree/main/code/packages/rust/warrant-grammar/examples/source-showcase)

Adj-Lang applies a related principle to a different problem. It evaluates
rules and observations through a deterministic reasoner. Its command-line
driver produces a decision and an evidence trail. The separate verifier
re-executes the reasoning, with a distinct status for whether quoted sources
could also be verified. [Adj-Lang CLI and verifier](https://github.com/adhithyan15/coding-adventures/tree/main/code/packages/rust/adj-lang-cli)

## Compose working products

In the IRC architecture I called this a Russian Nesting Doll. The application
sees a stable networking interface, while deeper implementations can
replace the transport. Venture puts the same idea to work in a browser:
shared Rust code owns the URL-to-paint pipeline and navigation state, Mosaic
supplies the chrome, and host adapters supply the native page surface.
Trestle is a separate product example with a public release manifest and
checksums. [IRC architecture](https://github.com/adhithyan15/coding-adventures/blob/main/code/specs/irc-architecture.md) ·
[Venture source](https://github.com/adhithyan15/coding-adventures/tree/main/code/programs/mosaic/venture-browser) ·
[Venture prerelease](https://github.com/adhithyan15/coding-adventures/releases/tag/venture-v0.9.1) ·
[Trestle release](https://github.com/adhithyan15/coding-adventures/releases/tag/task-app-v0.5.12)

## Limit what each layer can do

Replaceable components make it easier to see where authority belongs. Kiln's
Linux sandbox restricts a step's host view and network access. Read tracing
shows which inputs the step observed. Rejecting a result for every undeclared
read from the visible checkout remains an open policy question. On this site,
Forme's deploy workflow hands a checksummed artifact from a read-only build job
to a separate publishing job with scoped file ownership. [Kiln sandbox and recorder](https://github.com/adhithyan15/coding-adventures/tree/main/code/programs/go/kiln) ·
[Forme deployment workflow](https://github.com/adhithyan15/coding-adventures/blob/main/.github/workflows/deploy-root.yml)

The lesson files close the loop. They record what failed, how the team knew,
and the rule or test that should prevent a repeat. One early shared log
eventually became a merge bottleneck, so the repository moved to one file per
lesson. Browsing those files alongside the PR and CI history shows how the
workflow evolved across the experiments. [Lessons index](https://github.com/adhithyan15/coding-adventures/blob/main/lessons.d/_meta.md) ·
[Lesson sharding PR](https://github.com/adhithyan15/coding-adventures/pull/15145)
