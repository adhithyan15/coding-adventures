### [Unreleased] `-c`: a list read from `/dev/stdin`, and an injected reader (#24004)

#### Fixed

- `-c /dev/stdin` (or `/dev/fd/0`, `/proc/self/fd/0`, a link to any of them)
  hashed the already used-up input for an entry named `-`, so a line holding
  the digest of nothing was reported `-: OK`. Such a line is now improperly
  formatted, as it is under `-c -`. Unlike GNU, this also holds for later lists
  in the same run. If standard input cannot be examined, a list is taken to be
  it.

#### Changed

- `checksum-check.ts` no longer imports `node:fs`: it reads through a
  `readFile` it is given. `ToolHost` gains `readFile` and `isStandardInput`,
  implemented in `node-io.ts`.
