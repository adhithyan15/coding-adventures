---
title: Ways our build tool failed us
date: 2026-12-02
excerpt: Twelve classes of failure from the repository's lessons directory, each with one lesson and the change that fixed it.
---

# Ways our build tool failed us

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

The previous post described what the build tool got right. This one is the
other half. The repository keeps a directory of short, one-file-per-mistake
lessons (`lessons.d/`), and a large share of them are about the build. As
of this writing, `grep -rl BUILD lessons.d | wc -l` returns 325 files, and
`grep -rliE 'build[- ]tool' lessons.d | wc -l` returns 140.

We read them and grouped them into twelve classes. Each class below names
one real lesson file and the change that fixed or contained it. The files
are in `lessons.d/`; the numbers are pull requests in this repository.
Several of these are single incidents; where a class has many, we say so.

## 1. Dependency lists in the wrong order

*Lesson: `build-files-must-install-all-transitive-local-deps-in-leaf-to-root`.*

CI starts with empty `node_modules` and virtual environments, so a
`BUILD` file must install every transitive local dependency, leaf first.
The lesson says it was re-learned eight or more times across eight
languages. The fix was a validator (#362, on by default in #366) and a
scaffold generator that computes the closure. A close relative,
`don-t-install-sibling-deps-in-parallel`, is two packages racing
`npm ci` in the same sibling directory; #15871 added a lock around the
shared `node_modules`.

## 2. A package nobody was running

*Lesson: `a-package-with-no-build-file-is-invisible-to-ci-it-is`.*

Discovery is by `BUILD` file, so a crate without one is invisible. Sixty-seven
Rust crates had none and were not under CI at all. #12153 gave them
BUILD files and added a gate so the gap cannot reopen. Giving a long-unwatched
package its first BUILD file tends to expose existing breakage: #11247 did
it for `lang-aot`, which hid three red suites.

## 3. Shell dialects

*Lesson: `build-scripts-run-as-posix-sh-on-ci-not-bash`.*

Each `BUILD` line runs as its own `sh -c`, and on Ubuntu `sh` is dash. So
`set -euo pipefail` fails with an illegal option, `[[ ]]` does not exist, and
arrays and `local` are out. #15466 fixed a related trap: a bare
`set -e` preamble crashed the Windows lane.

## 4. Windows

*Lesson: `a-posix-env-assignment-prefix-in-a-build-line-breaks-on-windows`.*

On Windows, `BUILD_windows` lines run under `cmd /C`. In the lesson, a line
beginning `RUSTC="$(rustup which rustc)" ...` made `cmd` try to run a command
named `RUSTC`, which resolved to rustup's `rustc.exe` proxy and failed after
every test had passed. There are over a hundred lessons in this class (grep
`BUILD_windows` or `cmd /c`). The systematic fixes are validators that reject
lines `cmd /C` cannot run: #16437 (which fixed 18 offenders) and #18300
(PowerShell and batch-only lines).

## 5. Inputs outside the package root

*Lesson: `a-build-tool-consumer-is-selected-only-by-a-registered-external-input`.*

Selection maps changed files to packages by path. A test that reads a file
elsewhere in the repository, such as a shared fixture or grammar, is not
selected when that file changes, unless somebody has registered the
relationship. The fix was a registry of repository inputs. #14659 adopted a
language-neutral version of it in the Go tool, and later work made fixture
readers gate selection per test case.

## 6. Selecting too much

*Lesson: `a-package-local-metadata-file-may-stop-propagating-to-dependents-only-after`.*

A pull request that only added a JSON file and a changelog entry to one
Rust package selected 556 packages, because every changed file under a
package selects all of its dependents. #19180 names the package-root files
no dependent can read and stops propagating them. #19669 did the same for
edits to the front of a Rust package's BUILD file. A blunter relative is
`mass-build-changes-trigger-a-full-rebuild`: touch every BUILD in one commit
and you rebuild everything.

## 7. Two green pull requests, one red main

*Lesson: `a-squash-merge-can-combine-two-prs-that-each-passed-ci-into`.*

#19249 added a test that every file a repository-input rule accepts is
covered by a declared path. #19236 had just extended two rules without
declaring paths. Each was green alone. After both merged, main failed the new
test. This is a merge-time interaction, not a build-tool bug, and we want to
be straightforward that no change to the build tool prevents it. It is the
job of a merge queue.

## 8. CI that was mostly waiting

*Lesson: `ci-wall-clock-was-70-queueing-not-compute-measure-that-split-before`.*

Mean wall clock was about 91 minutes against about 48 minutes of execution,
and the first job waited a median 43 minutes for a runner. #13854 let the
planner decide which Actions jobs a change needs, which shortens everyone's
queue. The lesson's corollary is counterintuitive: sharding makes things
worse while the queue is the bottleneck. Sharding was refined
afterwards: #17759 assigned whole prerequisite closures using measured
durations, and #20413 added bounded Linux shards for large pull requests.

## 9. One hung command

*Lesson: `a-build-step-with-no-timeout-lets-one-hung-child-consume-a`.*

One `rust/lzw` line hung on Windows and the job idled for 4 hours 47
minutes until GitHub's step limit killed it. The executor had no deadline
and buffered output until a package finished, so the log did not even say
which command hung. #19483 added a default 90-minute per-command timeout
that kills the process tree, and failure messages that name the package and
command.

## 10. Shared state

*Lesson: `a-shared-cargo-target-dir-bakes-the-first-builder-s-repository-root`.*

Two worktrees shared one `CARGO_TARGET_DIR` to save disk. A tool that finds
the repository root at compile time was reused by the second worktree
and read the first worktree's files. The executor has the same problem at
CI scale: about ten hand-maintained `global:` locks, each added after
something broke. #17759 added an opam lock that replaced a serial `-jobs 1`.

## 11. A green that checked nothing

*Lesson: `go-test-result-caching-ignores-inputs-outside-the-package-root`.*

Go's test cache hashes only inputs inside the package root, so an
integration test that reads a sibling `BUILD` file can replay a cached pass
after that file changes. The lesson records a reproduction: after removing one
required line from a sibling BUILD file, the cached command still passed and
the same command with `-count=1` failed. #20488 added `-count=1` to the
build-tool's integration test line. Its relative,
`a-checker-run-without-its-baseline-reports-success-vacuously`, covers a
checker that exits zero when it has nothing to compare against.

## 12. Caches keyed on the wrong thing

*Lesson: `an-action-cache-keyed-on-a-workspace-wide-hashfiles-glob-can-fail`.*

On a pull request that bumped about 500 lockfiles and built about 490
packages, every package passed, and then the job failed in a post step: a
Flutter action's cache key hashed `**/pubspec.lock` across a workspace that
by then held every built package's dependencies, and the hash timed out at
120 seconds. The fix was one line in `ci.yml` (`pub-cache: false`). We
mention it because it is the same shape as class 5: a decision (here, a cache
key) made from a guess about what matters rather than a declaration.

## What the classes have in common

Read together, most of these are variations on four causes.

- **Undeclared inputs.** A step reads something the tool does not know
  about (classes 1, 5, 11, 12).
- **Shared mutable state.** Steps run in place, in real directories, next to
  each other (classes 1, 10).
- **Shell as the interface.** Every line is whatever the OS shell makes of it
  (classes 3, 4, 9).
- **Selection by file extension and path.** The tool decides what to run by
  guessing from where a change is (classes 2, 5, 6).

Classes 7 and 8 sit outside that frame and need merge and capacity fixes.
The next post is about the design that targets the first four.
