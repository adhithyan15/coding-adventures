---
category: Repo policy / workflow reminders
---

# Git sparse-checkout add reuses the configured mode and accepts path lists on stdin

This installed Git rejects `git sparse-checkout add --no-cone` before changing
the worktree. In a checkout already configured with
`core.sparseCheckoutCone=false`, `git sparse-checkout add --stdin` uses that
existing mode and reads repository-relative paths from standard input. After
an unsupported-option error, verify the command made no change, retry with
`--stdin`, and check both `git sparse-checkout list` and the worktree's full
index/status before editing. Do not assume a rejected option partially applied.
# Git sparse-checkout add reuses the configured mode and accepts path lists on stdin

category: Repo policy / workflow reminders

This installed Git rejects `git sparse-checkout add --no-cone` before changing
the worktree. In a checkout already configured with
`core.sparseCheckoutCone=false`, `git sparse-checkout add --stdin` uses that
existing mode and reads repository-relative paths from standard input. After
an unsupported-option error, verify the command made no change, retry with
`--stdin`, and check both `git sparse-checkout list` and the worktree's full
index/status before editing. Do not assume a rejected option partially applied.
