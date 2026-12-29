---
category: Repo policy / workflow reminders
---

# A gitignore pattern can silently drop a source file; verify a branch from a clean extract

A new module was named `compile.rs`. The repository's `.gitignore` has
`compile.*` (meant for build outputs), so `git add <directory>` skipped the
file without a word. Build, tests, clippy, coverage and the capability
analyzer all passed, because every one of them reads the working tree. The
committed branch did not build at all: `lib.rs` declared a module that was not
there. A security review found it.

What to do differently:
- After adding files, run `git status --ignored --short` and account for every
  ignored path under the package.
- Before reporting a branch as done, `git archive HEAD` into an empty
  directory and build and test from there.
- Rename the file; do not add a `.gitignore` exception.
