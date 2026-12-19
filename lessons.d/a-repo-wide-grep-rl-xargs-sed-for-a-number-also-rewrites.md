---
category: Repo policy / workflow reminders
---

# A repo-wide grep -rl | xargs sed for a number also rewrites other files that contain it as a substring

**What went wrong.** While updating a test count in the ADJ110 README and CHANGELOG, I
ran `grep -rl "89 tests" code/specs | xargs sed -i 's/89 tests/96 tests/g'`. The grep
also matched `589 tests` in `code/specs/PF00-portfolio-refresh.md`, so sed rewrote a
portfolio figure to `596 tests`. `git status` showed the stray file before commit, and
`git checkout --` restored it.

**Do differently.**
* Name the exact files you own when replacing text, for example
  `sed -i ... path/to/README.md path/to/CHANGELOG.md`. Never pipe a repo-wide `grep -rl`
  into `sed -i`.
* If you must search, anchor the pattern with word boundaries (`\b89 tests\b`) and
  review the file list before editing.
* Run `git status --short` before every `git add`, and stage paths explicitly rather than
  with `-A` on a wide directory.
