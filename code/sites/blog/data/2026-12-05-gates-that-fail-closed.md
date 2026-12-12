---
title: Gates that fail closed (and the ones that didn't)
date: 2026-12-05
excerpt: A gate that cannot fail is worse than no gate, because it looks like assurance. Four of ours that did not work as intended, and the habits we now build in so that "I could not check" reads as red.
---

# Gates that fail closed (and the ones that didn't)

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

A check that cannot fail is worse than having no check, because it gets read as
assurance. When most of your code is written by agents, you write more gates and
you find out faster which ones are decorative. This post is a short catalogue of
ours that were decorative, what the repair looked like, and the one pattern we
keep coming back to: when a gate cannot do its job, the answer must be "fail", not
"skip" and not "pass".

## 1. The bare grep that never fired

The pattern is a one-liner: in a `set -euo pipefail` CI step, `! grep -F "error" "$log"`.
Bash does not treat an inverted status as an error under `set -e`. If the grep matches, the
pipeline returns 1 and the script carries on. The "no error in the log" gate
never fires. We recorded this as the lesson `a-bare-grep-never-fails-a-set-e-bash-step`
after the pre-push security review of PR #15950 flagged it in a new Journal launch
smoke, which had copied the idiom from the blocks above it in `ci.yml`.

The new block uses the explicit form (`if grep ...; then exit 1; fi`) and the
workflow's unit test pins that form. The older blocks were left for a follow-up,
because tightening them could expose unrelated failures. That is the honest ending
for this one: counting on main as we write (`43904daec3`), `ci.yml` still has nine
lines that start with `! grep`. We inspected five of them, and each is followed by
further commands in the same step, which is the shape in which the inversion
cannot fail the step. We have not yet established whether any of those logs
currently contain the forbidden string, which is exactly what makes this kind of
hole dangerous: it is silent in both directions.

## 2. 84 crates that CI never saw

The build tool discovers packages by finding BUILD files. Eighty-four crates
under `code/packages/rust`, plus five under `code/programs/rust`, had none, so
their tests were never compiled, their assertions never run and clippy never
applied. Nothing failed, because nothing ran. A workspace build kept them
compiling, which looked like coverage.

PR #12153 added BUILD files for 67 of them and, more importantly, a gate. The
gate has to scan the filesystem, because the existing validator inspected the list
of packages and a package is only in that list because it had a BUILD. The
blindness was structural. Its design is a catalogue of ways a gate fails open, and the
pre-push security review found six of them in the first version, each now a
regression test:

- A path in the exemption ledger could use `..` to probe outside the repository.
- A hardcoded scan root covered only a fraction of the 1,326 Cargo manifests.
- Running `touch BUILD` satisfied the check while compiling and testing nothing.
- Symlinked directories were skipped without a word.
- The `Cargo.toml` probe collapsed every stat error into "not a crate", so a
  permissions error made a directory disappear. The PR's phrasing is the rule: a
  gate must not read "I could not tell" as "clean".
- `BUILD_windows` and other platform files were not recognised.

Exemptions need a written reason, and a stale exemption fails the build, so the
ledger cannot outlive the problem it describes.

## 3. The assurance report that was written by hand

PR #19054 started as an audit of `rust/ct-compare`, a constant-time comparison
crate, and what it found was not a code bug. The assurance report was a literal
in the report tool. It claimed 10,000 property cases, but none ran against
ct-compare, and the only "property test" compared `a == b` with `a == b`. It
claimed 100,000 fuzz iterations when the real figure was 300 to 500. Its proof
certificate was a placeholder made from a commit hash and an ellipsis. It
excluded memory-safety CWEs because "the analyzer proved no unsafe blocks", while
the crate has two declared `unsafe` blocks.

The repair replaced the literal with a report computed from evidence that real
runs write, and made `--check` fail on unknown, failing, duplicate or stale
evidence, on count or digest drift, on uncovered claims, and on `unsafe`
contradictions found by scanning the source. The same PR kept some limits visible
rather than hiding them: its own "known limits" list says the proof certificates
are trivial miter refutations and nine static attestations still have no tool
behind them. A report that tells you what it has not proved is the point.

## 4. A control built from the same selector

A lesson amended in PR #15407 states the general version: a control built from
the same selector as the measurement is not a control. The case was small. A
positive control arm, meant to confirm that a sentence had reached `main`,
returned 0, and so did the negative arm. The control needle spanned a line wrap,
so a raw substring search could not match it. The control and the measurement
shared one blind spot, so their agreement certified nothing. This overlaps with an
earlier lesson about a changelog resolver whose assertions looked at the same
bullets as the resolver itself: when a transform selects a subset, do not verify it
with the same selector.

## The aggregate that must not shrug

All of these feed one required check. The `ci-gate` job in `.github/workflows/ci.yml`
`needs` 26 other jobs and runs with `if: always()`. If it were an ordinary
dependent job, GitHub would skip it when any dependency fails, and a skipped
required check can be mistaken for success. With `always()` it runs regardless and
inspects every upstream result:

- Every one of the 26 results must be `success` or `skipped`. Anything else, including
  `cancelled` and `failure`, sets the failure flag.
- A job that is selected by the planner may not skip. For the neural-framework
  conformance job the gate matches `required:result` pairs, and
  `true:skipped` is not among the accepted ones.
- When a PR is sharded, the aggregate build matrix must have succeeded.
- If the PR's head moved since the workflow started, the gate exits 0 with a
  notice, because the run is superseded and its cancelled dependencies are noise.
  That deserves attention: it is a deliberate fail-open, justified because the
  newer head has its own run.

## Skip counts as failure

The same stance applies inside a job. Kiln's sandbox tests need unprivileged
user, mount, PID and network namespaces, and they skip where the kernel refuses
them. On a CI runner that would be a green run that tested nothing. So the
`kiln-sandbox` workflow sets `KILN_REQUIRE_SANDBOX=1`, which turns every skip into
a failure, and then asserts from the JSON test stream that each named test ran and passed.
A neighbouring lesson, about a book-compile script that skipped any track it could not
build figures for, states the reusable shape: keep the lenient local
behaviour, add a strict mode that fails and names the missing dependency, fail
when zero items were verified, and have the lenient mode say out loud that it is
weaker than CI.

## What we do now

1. Prove the red. A gate that has only been seen passing has not been seen
   working. PR #12153 shows its gate failing with the exemption ledger moved
   aside, and that is the habit.
2. Treat "could not tell" as red, and name what could not be told.
3. Never verify a transform with its own selector.
4. Let the aggregate be dumb and strict, and put the intelligence in the jobs.

The bare-grep case is the reminder that none of this is finished. We know
the rule, we recorded the rule, and the rule is still unapplied in places.
