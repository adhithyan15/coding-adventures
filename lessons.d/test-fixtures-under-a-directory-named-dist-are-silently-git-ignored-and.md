---
category: Testing & coverage
---

# Test fixtures under a directory named dist/ are silently git-ignored and never committed

**What happened.** The PF02a negative-control fixtures (hand-written bad pages
the responsive gate must fail) lived in `code/sites/blog/fixtures/responsive/<name>/dist/`.
The blog's `.gitignore` begins with `dist/`, so every page was ignored; only the
two `manifest.json` files (outside any `dist/`) were ever committed. The tests
passed locally against files that never reached git, and CI could not have run
them: the gate's claims to fail on bad pages were unproven.

**How it was caught.** The fixture files vanished from disk with the working
tree, and no copy existed anywhere. Windows CI had earlier surfaced a related
path bug in the same test; that is how attention came to these files.

**The rule.** After adding fixtures, check `git status` and
`git check-ignore -v <file>`: every fixture file must show as new. Never name a
fixture output directory after an ignored build directory (`dist/`, `build/`,
`out/`) without an explicit negation such as `!fixtures/responsive/*/dist/`.
Also make sure CI actually runs the tests: tests that skip without
`CHROME_PATH` report NOT_RUN, not a pass.
