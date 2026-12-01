---
title: We found an RCE in our own books workflow
date: 2026-12-08
excerpt: A pull request could add one file and run Perl on our CI runner. How it happened, how a review that runs before every push found its siblings, and why the fix deleted the call site.
---

# We found an RCE in our own books workflow

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

Our rule is that a sub-agent performs a security review of every diff before it is pushed. This post is about three bugs from August 2026 that the rule is meant to catch, and one of them is the kind of bug you do not want to find in your own CI: a pull request could add a file and get arbitrary code running on the runner.

## The hole: #12758

One workflow, `human-languages-books.yml`, compiled every human-language book with:

```
cd "$book_dir"
latexmk -xelatex -interaction=nonstopmode -halt-on-error book.tex
```

`latexmk` reads a `latexmkrc` (or `.latexmkrc`) from its working directory and passes it to Perl's `eval`. The working directory is repository content, `code/learning/human-languages/<track>/book`. So a pull request that adds `<track>/book/latexmkrc` runs arbitrary Perl before TeX parses a single line. The same command also ran with TeX Live's restricted shell escape enabled.

We did not argue about whether this was exploitable. We proved it with a benign marker `latexmkrc` that writes a file and prints a warning, against latexmk 4.88:

| invocation | `latexmkrc` | shell escape |
|---|---|---|
| `latexmk -xelatex ...` (what CI ran) | executed | restricted, enabled |
| `latexmk -norc -xelatex ...` | not read | restricted, enabled |
| `latexmk -norc -r latexmk-safe.rc -xelatex ...` | not read | disabled |
| `shell_escape=f latexmk -xelatex ...` | executed | restricted, enabled |

Rows two and four are the useful ones. `-norc` alone does not turn shell escape off, and turning shell escape off alone does not stop the rc file from being read. Neither implies the other, and the matrix now lives as a comment next to the invocation so nobody has to rediscover it.

## How bad was it?

The PR description separates the cases, and so should we.

- A **fork PR** gets a read-only `GITHUB_TOKEN` and no secrets, so it is not a repository compromise. It is still arbitrary code on an ephemeral runner with open network egress.
- A **same-repo branch PR** is the severe case, and it is how almost every change reaches this repo. The `build-and-publish` job had `contents: write`, and `actions/checkout` stores that token in `.git/config` by default, inside the workspace that `latexmk` had just entered. The Perl could read the token off disk and push with it.

That second point changed the scope of the fix. Adding `-norc` would have let us write "RCE closed" while the valuable target stayed one step away: the same job ran `npm ci` with install scripts enabled, a TypeScript build and several `node` scripts, all driven by pull-request content.

## Why the fix deletes the call site

The safe flags already existed: `-norc -r code/scripts/latexmk-safe.rc` was present in several other scripts that compile books. It was missing only from the workflow, the one place the books are built at scale. Our grep for the protection looked reassuring, because the protection was everywhere. The grep that found the hole was over the invocation: `grep -rn 'latexmk\|xelatex\|pdflatex' .github/workflows/`. We swept every workflow and this was the only unhardened call.

So the workflow no longer maintains a `latexmk` command line at all. It calls `check-book-compile.sh`, and there is exactly one `latexmk` invocation in the repository. The PR also split the job: the build job now has `contents: read` and `persist-credentials: false`, and a separate publish job holds `contents: write`, runs no repository code, and runs only on a push to main.

There was a second finding in the same PR. The script that proves the books compile was not called by any workflow, and with no SVG converter installed it printed `compiled 0, skipped 1, failed 0` and exited 0: success having verified nothing. The fix adds `--strict`, which turns every "could not verify" into a failure that names the missing dependency. We checked both directions, because a gate you have only seen pass has not been seen working.

## Three rounds of review, three real findings

The PR records three rounds of `/security-review`. Every round found something, and the later ones are the instructive ones, because they were gaps in our own fix:

1. A regression we had introduced: the publish step re-derived its file list with `find`, so a PR adding only a `book.pdf` with no `book.tex` would have had an attacker-authored file published. The compile step now writes a manifest and the collector reads that.
2. A symlink guard on `book.pdf` locked one door of nine. `openout_any=p` vets file names but not link targets, so `book.aux -> ~/.ssh/authorized_keys` was an arbitrary write that needed neither shell escape nor an rc file. We banned the category, any symlink under the book tree, rather than one name.
3. The symlink ban lived only in a lint that CI ran, and the documented local script never called it. A control protects only the call sites that invoke it, so the script now carries its own check.

A fourth lesson sits underneath: a skipped security test reads as a pass. The symlink suites skip where a filesystem cannot create links, which is silent on a runner. CI now sets `REQUIRE_SYMLINK_TESTS=1` and the skip becomes fatal.

## The sibling bugs

### #12543: a Windows path check that was right on Linux

Six generator CLIs read a path from a checked-in manifest and write a file there. Their containment check assumed that if `path.relative(root, resolved)` does not begin with `../`, the target is inside the root. On POSIX that holds. On win32, when the two paths are on different roots, `path.relative` cannot express the journey as `..` steps and returns the target unchanged. Measured on Node 24:

| manifest `output` | `fromRoot` | old verdict |
|---|---|---|
| `../../../evil.tex` | `../../evil.tex` | rejected |
| `D:\evil.tex` | `D:/evil.tex` | accepted |
| `\server\share\evil.tex` | `//server/share/evil.tex` | accepted |

The last two write onto another volume or an SMB share. Our traversal tests had covered `..`, POSIX absolute paths and same-drive absolutes, but never a different drive or a UNC path. The fix stops inferring the input's shape from the output: it checks that a manifest path is relative before resolving it, and applies both extra patterns on every platform so a Linux CI box cannot pass something that a Windows machine would reject. The PR notes that the bug was found by `/security-review` on a neighbouring PR (#12542) and reproduced independently before fixing.

### #11881: a cap that needed to be a sum

Our WebAssembly interpreter capped each memory at 65,536 pages (4 GiB) but allowed up to 64 memories, so one small module could grow each to the cap and ask for roughly 256 GiB. #11881 (2026-08-17) makes `memory.grow` reject any growth that pushes the total across all memories past the same 65,536-page bound the validator already enforces at declaration time. It mirrors an earlier fix for `table.grow`. The arithmetic is factored into a pure function so a unit test can check the threshold without allocating 4 GiB, and a temporary revert (stubbing the check to always return false) reproduced the predicted failures.

## What we take from it

- Search for the dangerous invocation, not for the protection. Protection coverage is a claim; the invocation list is a fact.
- Fix the neighbourhood when the neighbourhood is the real target. Flags alone would have been a half-measure that read as complete.
- A gate must be seen failing. Every check above was run in both directions before it was trusted.
- Pre-push review pays for itself most when it reviews the fix, not only the bug.

None of this makes the repository safe. It makes mistakes loud, early and findable, which is the same friction-engineering bet we described in the previous post.
