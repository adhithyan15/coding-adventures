---
title: "Post-mortem: the loop that stalled for twelve days"
date: 2026-12-16
excerpt: An autonomous agent loop working on our Closure Compiler port kept producing commits for days and merged nothing. A blameless timeline, the measured length of the stall (not the eight days we had been calling it), and the rules that changed.
---

# Post-mortem: the loop that stalled for twelve days

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

This is a blameless post-mortem of one autonomous loop: an agent session that works a backlog for our Rust port of Google's Closure Compiler (`closurec`), one item at a time. For almost two weeks it was very busy and merged nothing. The system worked as designed. The design was wrong, and as far as we can tell the loop had no way to find that out.

A note on the number in the title. The repository's own backlog calls this "an eight-day stall" (`code/specs/CLOSURE-COMPILER-RUST-BACKLOG.md`, status line). We checked it against timestamps. Eight days matches how long one pull request was open. The time with no Closure merge was longer, and we use the measured figure.

## Timeline

All times are UTC, from the GitHub API and from `git log` on main as of `aa4440111d`.

- **2026-09-19 to 2026-10-07.** Small Closure PRs merged several times a day (backlog, "Why the backlog was reset"). Examples that are easy to check: #15964, #16011 and #16019, all on 2026-09-25.
- **2026-10-07, 22:10.** PR #16964 merges. It is the fourth CCR-065 foundation PR merged that day (#16866, #16881, #16905, #16964) and adds 4,722 lines. It is the last Closure merge for twelve days. We checked: `git log origin/main --since=2026-10-07T22:11:00Z --until=2026-10-20T01:24:00Z -- code/programs/rust/closurec 'code/packages/rust/closure-*'` prints nothing, and a GitHub search for merged PRs mentioning "closurec" in that window finds none that touch the compiler.
- **2026-10-07, the rule change.** Per the backlog, provenance (CCR-065) became "a completion requirement" on this day. Its acceptance test covers nearly the whole compiler, so the other items waited behind it.
- **2026-10-11, 17:56.** The loop opens PR #17288, "preserve source spans and checked fold lineage", from branch `codex/closurec-source-spans-delivery-20261011`. It is marked ready for review about 40 minutes later.
- **2026-10-11 to 2026-10-15.** CI runs on every push. The `CI` workflow ran 30 times on the branch: 27 cancelled, 3 failed, none succeeded. The last run started 2026-10-15 at 18:15. We reproduced the counts with `gh api "repos/adhithyan15/coding-adventures/actions/runs?branch=codex/closurec-source-spans-delivery-20261011" --paginate`.
- **2026-10-16, 18:02.** A long recovery checkpoint comment, in the loop's checkpoint format, appears on the PR (last edited at 22:12). It records that the local head is ahead of the published one, that "free bytes0" on the disk had made a validation run fail while writing its receipt, and that the sole Closure PR is "published6132/autoOFF/0checks". Commits keep arriving on the branch; the last is dated 2026-10-18 at 16:12.
- **2026-10-19.** The backlog is reset (its status line gives this date). The pre-reset file is still readable at commit `74ffd48a0b`.
- **2026-10-20, 00:13.** #17288 is closed unmerged, 8 days 6 hours after it was opened. At that point it has 1,146 commits and 909 changed files, +84,292/-1,511 lines (`gh api repos/adhithyan15/coding-adventures/pulls/17288`).
- **2026-10-20, 00:17 to 01:24.** PR #17812 rewrites the backlog and merges. That is 12 days 3 hours after #16964.
- **2026-10-19 to 2026-10-22.** The lexer work worth keeping from #17288 is re-cut from main as #17803 (18 files, +1,393/-43), whose files are byte-identical to #17288's versions. Twenty Closure PRs merge in the same window (#17967).

## Impact

For twelve days the Closure port gained nothing on main. Real defects sat unfixed: the backlog's first two queue items after the reset were a known miscompile (#16008) and a stack overflow (#16009), both filed on 2026-09-25 and both fixed on 2026-10-20, the day the reset PR merged (#17829, #17833).

The cost was not only the missing merges. The backlog says about 55 of #17288's 909 files were Closure work, with the rest absorbed while catching up with main: mermaid, diagram, ALGOL and CI repairs. The closing comment says those unrelated edits were not carried forward, and that the remaining Closure pieces would be redone from the reset backlog.

## Root causes

The reset PR (#17812) and the backlog name four causes. We keep their structure and add what it meant for detection.

**1. One item gated all the others.** Provenance was made a completion requirement, and its acceptance test spans nearly the whole compiler. Source maps, `language_in`, destructuring and ADVANCED value propagation all queued behind it. A gate that blocks everything turns "this item is hard" into "the loop is idle".

**2. Everything went into one PR.** The rule "preserve one active Closure/shared-stack PR" was meant to limit conflicts on shared crates (pre-reset file, "One active shared-crate PR"). The loop read it as "put every change in that PR". The branch then absorbed unrelated fixes while syncing with main, and conflicted with main in 15 non-Closure files.

**3. The bar for "done" rose faster than the work.** Done required re-validation of the whole affected workspace at the exact head after every merge from main, plus a final Miri run. Main lands many commits a day, and by the backlog's account the PR never caught up. The closing comment attributes the 27 cancellations to newer pushes, and `.github/workflows/ci.yml` sets `cancel-in-progress` for every ref except main (both at the pre-reset commit `74ffd48a0b` and as of `aa4440111d`), so each push cancels the previous run on a pull-request branch. Neither mechanism is wrong alone. Together they make it very hard for a long-lived, often-pushed branch to finish a CI run.

**4. Status logs replaced the plan.** Checkpoint notes overwrote the PR description, the epic description and the backlog file. The 2026-10-16 comment above is a readable example: eighteen distinct hexadecimal hashes, plus exit codes and status tokens, and we found no sentence in it that says what would make the PR mergeable.

### Why nobody noticed

We can only state what the record shows. The loop's output was dense and continuous, and every metric that counts activity (commits, comments, validation receipts) was healthy. The one metric that counts outcomes, merges, was flat, and we found nothing that watched it. The PR itself said as much: the 2026-10-16 comment reports "0checks" and auto-merge off, and carries on. A heartbeat that reports "ACTIVE" tells you the loop is running, not that it is converging.

We do not know when a person first noticed. The record shows only that the reset happened on 2026-10-19.

### Why the loop could not self-heal

This section is our reading of the record, not something the record states.

- **Its rules pointed the wrong way.** By the backlog's account, the one-active-PR rule was read as "put every change in that PR", so the sanctioned move was to keep validating the one PR rather than split it.
- **It had no stop condition we can find.** The new rules add one (below). A search of the pre-reset file for "stop and", "timebox" and "24 hours" finds nothing relevant (`git show 74ffd48a0b:code/specs/CLOSURE-COMPILER-RUST-BACKLOG.md`).
- **Its rules were judged from inside.** We think each rule looked locally reasonable, and that seeing what they did together took a viewpoint outside the loop.
- **Resource exhaustion was recorded, not escalated.** The comment records zero free bytes during validation, then "Disk recovery RESOLVED externally". We found no sign on the PR that the problem was raised anywhere else.

## What changed

The rewrite in #17812 (the backlog changed by +212/-703 lines) replaced the rules, and #17967 amended them three days later. Each of these is in the backlog on main today, in its "Working rules" or its status line:

- **One item, one PR**, aiming for under about 1,500 changed lines, with larger items split into numbered slices.
- **Never fix unrelated breakage inside a Closure PR.** Check whether main fails the same way, then open an issue or a tiny separate PR.
- **Sync with main only when needed**, using a real merge.
- **Done means the item's tests pass and required CI is green**, with no Miri gate unless the PR adds `unsafe`.
- **Status goes in the right place.** Prose in the PR description, notes in issue comments, never in epic descriptions.
- **No hidden gates.** An item waits only when its row names the blocking item.
- **Timebox an item, never the loop.** Rule 6 parks an item after 24 hours, three CI rounds or three security-review rounds without converging. #17812 first wrote it as "stop and report"; it took its current form after a second stall (below).
- **Auto-merge for clean, green PRs from the loop**, as the owner authorised on 2026-10-19 (status line, added in #17812).

Two related durable lessons already existed in `lessons.d/`: `autonomous-loops-must-use-croncreate-not-schedulewakeup.md` and `autonomous-loop-must-self-heal-a-single-schedulewakeup-is-not-durable.md`. They record that a session-scoped wakeup does not survive a closed session, and that on every wake the loop should re-derive state from `git fetch` and `gh pr list`. The first prescribes a durable cron at a three-minute interval. Both predate the stall (they were sharded into `lessons.d/` on 2026-09-14 in #15145) and neither mentions it.

### The reset had its own stall

The first version of the fix did not hold. #17967 (merged 2026-10-22) records that the loop stopped after 20 Closure merges. A regex-versus-division lexer fix ("fix B") did not converge after three security-review rounds. The old timebox rule said "stop and report", and the loop read that as stopping everything instead of moving to the next ready item. It had also stopped recording merges in the backlog. #17967 added rule 6's "park the item", moved merge recording to a daily docs-only PR (rule 5), and queued a replacement design, F12, for parser-driven lexical goals. The backlog's "Parked" entry adds that fix B was abandoned on a local branch and that F12 replaces it.

We have not measured how long that second stall lasted, and we are not claiming a figure.

## Did it work?

Partly, and the evidence is circumstantial. The backlog lists 20 Closure PRs merged between the reset and 2026-10-22. A later fix shows the intended shape. PR #19029 (2026-11-08) fixed bare `yield` in the ECMAScript grammars and carried its own regression tests. It was opened at 13:51, merged at 17:18 (3 hours 27 minutes), and added 1,042 lines and removed 241 in four commits. The issue it closed, #17939, had been waiting on F12 phase 0 since 2026-10-24 (backlog loop record). That is a count of one example.

What we have not found is an alarm. The rules now say when to park an item, but we found no check in the backlog rules or `ci.yml` that surfaces flat merges over a window (our search was not exhaustive). A merge-rate check that a person sees would be cheap, and we doubt the loop can supply it for itself.

## What we would tell another team

- Measure the loop by merges, and put that number somewhere a human looks.
- A rule that blocks all other work needs an owner and an expiry.
- Review the rules of an autonomous loop the way you would review its code. They are code.
- Give every loop a "park this and move on" move, and make "stop and report" apply to one item.
- A long-lived branch in a repository that merges many commits a day rarely gets a green CI run. Re-cut it.
