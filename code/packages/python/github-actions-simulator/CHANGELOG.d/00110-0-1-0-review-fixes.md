### Security

- Scripts are split into lines as bash does: `\n` only, spaces and tabs only,
  and no comment's trailing backslash joins the next line. Control characters,
  unusual separators and doubtful continuations make a workflow unresolved.
  Before, they could hide a command inside an accepted publisher.
- A publishing job is unresolved if a download or another checkout may write
  where the publisher runs from, if any step but the publisher and the re-run
  check sets `env`, or if the workflow sets `env` at all.
- The script publisher's step may set `GH_TOKEN` and the variables its command
  names, and nothing else.
- Looking for a stray `git ... push` is linear in the script's length.
