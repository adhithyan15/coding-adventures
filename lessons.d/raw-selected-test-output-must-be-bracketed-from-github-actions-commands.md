---
category: CI & GitHub Actions
---

# Raw selected test output must be bracketed from GitHub Actions commands

Build tools may buffer successful stdout and stderr instead of printing them.
If a later diagnostic feature writes that captured text into a GitHub Actions
log, a test line such as `::warning::...` or `::add-mask::...` can be parsed as
a runner command rather than ordinary output.

When exposing captured output in Actions, emit `::stop-commands::<token>` before
the raw sections and resume with the exact matching token after their final
newline. Generate a fresh cryptographically random token for each emission; do
not derive it from the output or fall back to a fixed value. If token generation
fails, suppress only the optional diagnostic and keep the build result intact.
Outside Actions, no guard lines are needed.
