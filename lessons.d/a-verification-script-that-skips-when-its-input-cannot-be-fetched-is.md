---
category: CI & GitHub Actions
---

# A verification script that skips when its input cannot be fetched is a check the input's author can turn off

The Tiny Tapeout `checks/regen.sh` passed with a warning when the commit named in `PROVENANCE` could not be
fetched, so a pull request could name an unreachable commit and skip the comparison. It also ran the code of any
`claude/` branch, and its `cp` followed symlinks. A gate fails closed; code it runs comes only from `main`; and
the gate gets its own tests for the refusals (`tests/regen.rs` redirects the repository URL with
`GIT_CONFIG_*` `url.insteadOf`, so the script runs unmodified).
