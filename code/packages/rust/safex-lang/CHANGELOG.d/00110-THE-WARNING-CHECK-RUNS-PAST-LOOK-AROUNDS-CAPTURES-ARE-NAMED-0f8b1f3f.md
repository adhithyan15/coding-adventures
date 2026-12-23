## The warning check runs past look-arounds; captures are named

- A pattern with `after`, `before` or `as a whole word` no longer reports
  `SFX-LIM-007-W` for that reason: the look-arounds are set aside for the
  harmless-split check, and a split found that way is said to be one that
  **may** be there.
- `SFX-CAP-002` names the capture, so two findings are never the same line.
- The `replay_corpus` example reads only regular files of at most 2 MiB, never
  follows a link, and exits with status 2 on anything else.
