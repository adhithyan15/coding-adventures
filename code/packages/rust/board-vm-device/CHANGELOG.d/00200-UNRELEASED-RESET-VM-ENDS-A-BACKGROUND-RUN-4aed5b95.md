## Unreleased — RESET_VM ends a background run

- New `reset_vm_between_polls_ends_the_run` (tests/background_sleep.rs): a
  `RESET_VM` that releases cleanly ends a paused background run, so the
  next poll resumes nothing. It kills the surviving mutation that removed
  `self.background = None` from `handle_reset_vm`. No code change.
