---
title: One lesson per file: how 2,392 agent mistakes became rules
date: 2026-12-04
excerpt: Most of this repository is written by coding agents. Every mistake they make, and every CI failure, becomes a lesson file the next agent reads before it starts. Here is how that ledger is laid out, three lessons end to end, and where it falls short.
---

# One lesson per file: how 2,392 agent mistakes became rules

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

Most of the code in this repository is written by coding agents. The
workflow is recorded with Claude models and with OpenAI Codex, and the human
job is mostly to set direction, review, and make sure the same mistake is not
paid for twice. This post is about the last part: the ledger of lessons, why it
is one file per lesson, and what it has and has not bought us.

A note on the number in the title. `python3 code/scripts/lessons.py validate`
reported 2,392 lesson shards when we took our portfolio snapshot on
2026-11-30. On main as we write this it says 2,393 shards, 0 problems. The count
moves every day, so treat every figure below as a dated measurement. Also, "mistake"
is loose: a lesson is sometimes a mistake, sometimes a trap someone walked up to
and stepped around.

## The rule

Two lines in `CLAUDE.md` carry the whole practice. Rule 7 says that before
starting any implementation work an agent reads `lessons.d/_meta.md` and the
categories its work touches. Rule 8 says that if a mistake is made or a CI
failure occurs, it is recorded immediately:

```bash
python3 code/scripts/lessons.py new "The claim, as a sentence" --category Rust
```

The title is the claim. "A grep for a shape finds the shapes it can see" is a
lesson; "Regex bug" is a filing mistake. The reader skims titles, so the title
has to be the thing they need to know.

## How it got to one file per lesson

It did not start this way, and the history is the argument.

Originally there was a single `lessons.md`. By late April 2026 it held 138
entries across 3,562 lines, and the same lesson kept being re-learned: the
"BUILD files must install every transitive dependency" rule had been written
about ten times, once per language and date. PR #1621 compacted it to 227 lines
by merging duplicates into one canonical entry each and dropping lessons that had
since become CI checks.

Compaction is a one-time fix for a continuing process, and the file grew back.
By September `lessons.md` was a 640 KB, 7,309-line file. The new problem was not
length for its own sake but concurrency: CLAUDE.md requires every PR that hits a
CI failure to append a lesson, so every pair of concurrent PRs edited the same
file. The collisions were always additive, were always resolved by keeping both
sides, and always blocked auto-merge. When we measured the four PRs open at the
time, the lessons file was the only conflicted file in two of them. PR #15145
(2026-09-14) split it into `lessons.d/`, one Markdown file per lesson.

Two design choices in `lessons.d/_meta.md` are worth stating, because both are
negative choices:

- **The filename is the identity.** It is derived from the title. Two branches
  writing different lessons never conflict. Two branches writing the same lesson
  land on the same filename and conflict loudly, which is correct, because they
  need reconciling.
- **No ordinal prefix and no `id:` field.** Both had already failed here. An
  ordinal scheme elsewhere in the repo renamed 21 files on a single insertion,
  and a separate `id` field once let two branches write `MR-EXT-038` into two
  differently named files, which git merged silently because only the filenames
  were compared.

The migration itself was checked by reconciliation, not sampling. Every
non-whitespace character of the old body had to land in exactly one shard: 540,840
characters in, 540,393 out, and the 447-character difference was accounted for
by 432 characters of bucket headings and 15 of preamble. The script refuses to
write if that does not balance. That care is itself inherited from a lesson: an
earlier changelog resolver kept every line matching `^- `, silently deleted a
90-line prose section, and passed its own assertions, because they only looked
at bullets.

`lessons.md` still exists, but only as `lessons.py render` output, generated
and gitignored. A committed aggregate would reintroduce the shared file.

## What is in there

`lessons.py index` lists every lesson with its category. On current main the
largest categories are Testing and coverage (488), Repo policy and workflow
reminders (365), Rust (224), CI and GitHub Actions (200), Compiler, VM and
language pipeline (156), Cross-platform and Windows BUILD (109), BUILD files and
dependency management (83), and Security boundaries (78). 328 lessons carry no
category at all.

## Three lessons, end to end

**1. A package with no BUILD file is invisible to CI.** The build tool discovers
packages by scanning for BUILD files. A Rust crate without one was never built,
never tested and never linted, however many tests it had. Being a workspace
member kept it compiling whenever a sibling depended on it, which hid the
omission: compiling is not testing. The lesson file names two crates (`lang-aot`
and `twig-aot`) that were concealing red suites this way, and advises that when
you add a BUILD to a long-unwatched package you should expect to find existing
breakage.

The fix landed as PR #12153. It found 84 crates under `code/packages/rust`, plus
5 under `code/programs/rust`, with no BUILD file, and broadening the scan found
91 orphans in all. It added 67 BUILD files, each verified locally before it was
added, and fixed the two live clippy errors that had been sitting on main. It
also added a gate: `build-tool -validate-build-files` now fails on any directory
with a `Cargo.toml`, no covering BUILD, and no reasoned entry in
`code/BUILD-EXEMPTIONS`. Stale exemptions fail too. The mistake became a rule,
and then the rule became a check that does not depend on anyone remembering it.

**2. A bare `! grep` never fails a `set -e` step.** Bash's `set -e` ignores a
command whose status is inverted with `!`. So `! grep -F "error" "$log"` that
matches returns 1 and the script carries on. The gate never fires. The pre-push
security review of PR #15950 caught it in a new Journal launch smoke that had
copied the idiom from existing blocks. The lesson states the explicit form,
`if grep ...; then exit 1; fi`, and says to pin that form in the workflow's
unit test. This one is only partly closed, and we come back to it in the next
post.

**3. A build step with no timeout lets one hung child consume a whole CI job.**
On 2026-11-14 one BUILD command for `rust/lzw` hung on Windows CI and the job idled
for 4 hours 47 minutes until GitHub's 300-minute step limit killed it. The build
tool ran each line with `cmd.Run()` and no deadline, and buffered each package's
output, so the log never said which command hung. PR #19483 bounds every BUILD
command with a 90-minute default deadline, kills the whole process tree (a process
group on Unix, `taskkill /T /F` on Windows), and fails the package with a message
that names the package, the command index and the command text. The lesson
generalises it: anything that spawns a child in CI needs a deadline well under
the job limit, a kill that reaches descendants, and a failure message that says
what was running.

## Honest limits

- **328 of the lessons are uncategorised**, and many are narrow. A lesson about
  one lexer's treatment of one shebang is true and nearly useless to anyone not
  touching that lexer.
- **Reading has a cost.** Rule 7 asks agents to read the relevant categories, but
  a category like Testing is 488 files. `_meta.md` points at the categories
  rather than a curated shortlist, and we have not curated.
- **Validation checks form, not truth.** `validate` confirms every shard parses,
  has a category from the list and keeps one heading per lesson. It cannot tell
  you a lesson is right, or that anyone read it.
- **Duplicates still happen.** The sharding PR found one the big file had been
  hiding, and the filename-as-identity rule only catches duplicates whose titles
  match exactly.
- **The reading step is a convention.** It lives in `CLAUDE.md`, not in a CI
  check.

What we can say is narrower than "agents learn": the BUILD-file case shows the
path we want, where a recorded mistake turns into a check that no longer depends
on anyone reading anything. We have not measured how often that happens across the
other 2,000-odd lessons. The ledger's job is to make the next fix cheap; whether
it does is still an open question we are only partly able to answer.
