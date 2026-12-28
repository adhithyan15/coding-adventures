## Unreleased - portable hardened-git tests (#22497)

The hardened-git tests from #21847 failed in the daily cross-OS full build
on both Windows and macOS. No production code changed.

- **Windows: the test crate compiles again.** Eight test items were used
  only by `#[cfg(unix)]` tests, so `-D warnings` rejected them as dead code
  and no build-tool test ran on Windows. `Hostile::tripped`,
  `Hostile::mkfifo`, `FETCH_REFUSED`, `failed_on_missing` and
  `partial_clone_with_trapped_upload_pack` serve only tests whose trap is a
  POSIX shell script or a FIFO, so they now carry `#[cfg(unix)]` with that
  reason beside them. `get_changed_files_within`,
  `analyze_ci_workflow_changes_within` and `DIFF_TIMEOUT` gained a test that
  runs everywhere, `bounded_entry_points_answer_in_full_when_nothing_blocks`.
  It checks that the bounded entry points give the full answer, not the
  timeout answer, when nothing blocks.
- **macOS: the grafts fixtures are acyclic.** Both grafts tests wrote one
  graft line, `base X`, where X's real parent is base. That made base and X
  each other's ancestors, and git's date-ordered merge-base walk then
  answered by which second each commit landed in. On the macOS runner the
  CLI test's negative control saw both packages and failed. X is now also
  given a parent (base's parent in the unit test, none in the CLI test), so
  the forged history is a DAG and the attack works whatever the dates are.
  Each test first checks that the graft file is well formed. It then asks
  git which parents base now has, and requires the negative control to be
  fooled whenever the graft took. If a git is built without grafts, the
  test prints a warning after checking the hardened answer.
- **New: `replace_refs_cannot_hide_a_changed_package`.** This test makes the
  same forgery with `git replace --graft`, which every supported git
  honours. Its negative control is always required, so on every host the
  CLI is shown to defeat a forged-ancestry attack. That attack is what
  `GIT_NO_REPLACE_OBJECTS=1` defends against.

