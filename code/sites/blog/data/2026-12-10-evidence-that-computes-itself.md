---
title: Evidence that computes itself
date: 2026-12-10
excerpt: A claim about code is worth what the build can recompute. How a Warrant document, a manifest-derived assurance report and an independent oracle replaced a hand-written report, and how much of that is still unfinished.
---

# Evidence that computes itself

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

Most statements about code quality are prose or a badge: "fully tested", "fuzzed", a green tick. Prose does not recompute. If the code changes, the sentence stays. The Warrant work in this repository is an attempt to make the sentence a build product: write what a package claims once, derive every kind of evidence from that one document, and have the build regenerate the report and refuse it when it disagrees with the runs.

This post covers how far that got. It is a Prototype: the core works, with documented gaps, and the gaps get as much space here as the results. Counts are as of `aa4440111d` on main unless a pull request is cited.

## The report that was a literal

PR #19054 (merged 2026-11-09) follows an audit of `rust/ct-compare`, a constant-time comparison crate. The assurance report for it was a literal inside the report tool, not a measurement. According to the PR description it claimed 10,000 property cases, but none ran against ct-compare, and the only "property test" compared `a == b` with `a == b`. It claimed 100,000 fuzz iterations when the real number was 300 to 500. Its proof certificate was a commit hash followed by an ellipsis. It excluded memory-safety weaknesses because "the analyzer proved no unsafe blocks", while the crate has two declared `unsafe` blocks.

The repository's lesson for this is titled "A report that hardcodes its own evidence passes an assurance gate that only checks shape" (`lessons.d/a-report-that-hardcodes-its-own-evidence-passes-an-assurance-gate-that.md`). The checker verified that the report had the right fields. Nothing verified that the numbers had happened. Our sibling post on gates that fail closed has the same shape from another angle.

## One document, several kinds of evidence

The design predates the audit. VER00 (PR #18769, 2026-11-01) describes the intent: there is one description of what a package claims, written in a formal language, and each kind of evidence is compiled from it so that claims cannot drift apart (`code/specs/VER00-verified-shipping-program.md` §2). It names a ladder of evidence rungs (§3): E1 unit tests from `example` blocks, E3 property tests from `claim` blocks, E4 fuzzing from `input` shapes, E5 formal verification, with E0 for the security audit and E2 for integration tests against real capabilities.

Two caveats belong next to that design. VER00 opens its policy section with "Target policy, not yet enforced", and says nothing has been published to a package registry. And the VER04 language spec (`code/specs/VER04-warrant-language.md`) still carries a header saying it is "Specification, not an implemented compiler". That header describes the document, not the tree: it says the parser, typing and code generation are supplied by later items, and the packages exist on main (`rust/warrant-grammar`, `rust/warrant-ir`, `rust/warrant-corpus-gen`, `rust/ca-assurance-report`, and a zero-dependency TypeScript `warrant-compiler` that parses, type-checks, evaluates and checks claims). Read VER04 as the contract and VER04h onward as the record of what runs.

VER04h is the repair spec, and its rule is one sentence: evidence is never written by hand. Every case count, seed, iteration count, proof label and certificate hash in a report is read from a manifest produced by the run that made it, and the checker rejects a report that disagrees with the manifests or the Warrant document (`code/specs/VER04h-warrant-derived-evidence.md` §0).

Concretely, for `ct-compare`, PR #19054 grew `code/specs/ct-compare.warrant` from one claim to nine, and a generator turns them into an executed Rust test target. Each claim yields a bounded-exhaustive suite, a property suite and a fuzz suite, and the spec requires each suite to be re-run with a deliberate fault injected and to fail (VER04h §2). The `ct-compare` BUILD file first checks that the checked-in generated file has not drifted, then rewrites the evidence manifest from a real run, then runs five sabotage modes against the exhaustive suites. "Exhaustive" is only ever relative to a stated finite domain: byte strings are every string of length 0 or 1, every string of length 2 to 3 over a small alphabet, and fills for longer lengths (VER04h §3). A claim whose domain would exceed 400,000 cases fails generation instead of being sampled.

The report then comes from the manifests. `ca-assurance-report --check` fails closed on unknown, failing, duplicate or stale evidence, on count or digest drift, on uncovered claims, and on `unsafe` contradictions found by scanning the source (PR #19054). The result for `ct-compare` is a report whose per-claim cases sum to 572,109 exhaustive cases (120,409, 68,753, 240,818 and 142,129 across four operations, in `code/packages/rust/ct-compare/assurance_report.json`).

## What the label says, and what it does not

The same report contains the sentence we most want readers to check. Three of its four claims are labelled `bounded(128)` and one, `ct_eq_u64_soundness`, carries the generator label `proved`. All four carry certificate kind `trivial-miter` at rung R0 and cite 53 assumptions. The generated `ASSURANCE.md` beside the report shows the computed rung for that claim as `checked`, not `proved`, because 20 assumptions in the repository's own bucket (c) remain open, and the overall verdict is `report-only`. PR #19054 itself lists the trivial miter certificates (backlog WD-005) among its known limits.

So the strongest honest reading is this: the `proved` label rests on a DRAT certificate of kind `trivial-miter`, which the backlog describes as the fixed x and not-x refutation (WD-005), all four claims cite the same certificate, and the repository's own computation rates the claim `checked`, not `proved`. We do not call this `Kernel-checked`, which in our vocabulary means a proof checked by `lean-kernel` and `pif-check`. That is a different system, and the subject of its own post.

Across the tree there are 57 `assurance_report.json` files holding 274 claims. Of those, 270 carry no proof label, 3 are `bounded(128)` and 1 is `proved` (a script over `git show origin/main:<path>` for each file; the fact sheet records it). The `ct-compare` report is the only one with any proof label. Everywhere else the evidence is tests, properties and fuzzing, with the proof column empty.

## A second opinion that shares no code

A generator checked by tests the same generator wrote is circular. Two things in the history address that.

The first is an oracle. PR #19499 (merged 2026-11-16) added `python/warrant-oracle`, a stdlib-only Python lexer, parser, type checker, lowering and evaluator for `.warrant` files that shares no code with the Rust generator. Its gate recomputes the 572,109 `ct-compare` cases across nine suites in about 1.3 seconds, with type-strict comparison of every row. It passed review only on the second round. The first round failed on soundness: loose `==` let `true` match `1`, extra and reordered rows passed, `not-live` suites passed silently, and `emit-v2` exited 0 on partial runs.

The second is a corpus replayed per language. The Rust generator emits a portable corpus, and each lane enumerates the same cases in its own language and must reproduce byte-equal digests. Python (PR #19354), TypeScript (PR #19368) and Go (PR #19484) each enumerate 572,109 cases with equal input, expected and call-count digests, and eight negative controls that each have to be caught (VER-BACKLOG.d/portable-warrant.md, rows WD-101 to WD-103). That is the `Cross-language` badge, for three lanes, on one package.

## The kit that found the same bugs repeatedly

Running lane after lane exposed a pattern. PR #19489 says every lane independently rediscovered the same runner bugs in review: duplicate JSON keys accepted, integers above 2^53 rounded, unpaired surrogates accepted, `__proto__` dropped, path containment bypassed across Windows drives, and a hard-coded toolchain name in a label digest.

The fix was a shared conformance kit, `warrant-corpus-conformance-v1`, that every lane must pass, with an independent stdlib checker. It began at 397 cases and is 461 cases in the v1 categories today (`code/specs/fixtures/warrant-corpus-conformance-v1/index.json`: json 231, tagged 76, containment 141, label-digest 13). The same PR fixed the Python and TypeScript lanes to pass it, and the Go lane, merged just before the kit, needed its own follow-up (PR #19493). One of PR #19489's review findings was a place the fixture could not see: three medium containment divergences in the Python lane. Those became fixture cases.

The kit has since grown a second half for corpus v2: the same index lists 2,089 cases in total, of which the v2 categories carry 1,628. PR #20204 (merged 2026-11-27) made the TypeScript lane run `ir.fixed` and `ir.tuple` levels, and its companion PR #20205 did the same for Python; both report running all 1,452 evaluated kit cases, up from 839 run and 613 skipped. That PR also says the 176 `v2-binding` cases are skipped whole until a later slice, and that the TypeScript lane was written from the spec and the kit's JSON only, without reading the oracle, the generator or the Python lane. Its review compared the lanes and the oracle across about 36,000 probes. Forty-one mutants were killed, 13 of them new for these levels.

## What does not exist yet

- **Most packages have no proofs.** See the 270 unlabelled claims above.
- **The report still takes some things on trust.** Fourteen Rust BUILD files, `ct-compare` and `logic-gates` among them, pass `--allow-unverified` (`code/packages/rust/logic-gates/BUILD:94`). Without it, the check exits 1 with "evidence id(s) are static attestations no tool checks" (`ca-assurance-report/src/main.rs`). PR #19054 counts nine such attestations, tracked as WD-008. The flag prints every accepted id so the dependence is visible, but it is a flag that has to be removed.
- **Logic gates have no E5.** Their report (22 claims) lists E5 as `not-live` and E2 as `not-live`, and the verdict is `report-only`.
- **Certificate binding is partial.** PR #19054 states that tying a proof certificate to the obligation is not recomputed from source (WD-009).
- **Not all targets run.** `ct-compare`'s own rungs show E2 `not-live`.
- **Warrant generates evidence, not code.** Turning one algorithm definition into idiomatic source in each language is a separate draft spec (VER33, "Spec only; no code exists") and a backlog queue, not something on main.
- **Three-lane equality is one package deep.** The Python, TypeScript and Go digest equality above is for `ct-compare`'s v1 corpus. Committed v2 corpora now exist for seven packages (`code/specs/fixtures/*-warrant-v2`), and PRs #20204 and #20205 report the TypeScript and Python lanes reproducing the committed digests of the v2 corpora on main at the time; Go is not part of that work. When PR #19499 merged, five adopters (wasm-leb128, logic-gates, lzw, arithmetic, x25519) reported named `not-live` suites in the oracle; we have not re-checked each since.

## What we take from it

Three habits came out of the repair, and none is specific to Warrant. A number in a report must have a run behind it, and a check must be able to say so. A second implementation of the checker must share no code with the first. And a green badge must be able to say what it does not cover: the `ct-compare` report lists its 53 assumptions, and the repository computes a rung below the label it was given.

This is a Prototype with `Cross-language` and `Tested` evidence. It is not yet a gate that blocks releases, and nothing described here has been published to a registry.
