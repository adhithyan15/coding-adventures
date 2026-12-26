## Unreleased — one-line refusals

### Changed

- REPO01 1b: every refusal the CLI meets is reported as one line,
  `doc-shard-cli: <message>`, with exit code 1. A malformed shard name, a
  symbolic link where a file belongs, or a file squatting on a shard
  directory's name used to escape as an uncaught exception, and Node printed
  a source excerpt and a stack around the line that mattered.
- A newline or carriage return inside a refusal's message is written as
  `\n` or `\r`, so text from a contributor-written file cannot forge a second
  report line.
- `--check` with no path catches each document's refusal on its own and goes
  on to the next, so one broken document no longer hides the state of the
  rest. The per-document check is now `checkPlan`.
