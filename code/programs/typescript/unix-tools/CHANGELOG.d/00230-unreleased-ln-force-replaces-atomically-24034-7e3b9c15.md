### [Unreleased] `ln -f` replaces atomically (#24034)

#### Fixed

- `ln -f` and `ln -sf` removed the destination before making the link, so a
  failure (`EXDEV`, `EACCES`, `ENOSPC`, a race) lost it. The link is now made
  under a temporary name in the same directory and renamed over the
  destination. On failure the temporary is removed and the destination is left
  as it was.
- `ln -sfn v2 cur`, with `cur` a link to a directory, ignored `-n` and created
  `v1/v2`. It now retargets `cur`, as GNU does.
- `-n` was also ignored with three or more operands: `ln -sfn a b cur` wrote
  into the directory `cur` leads to. It now says `cur` is not a directory.
- The temporary name is removed after the rename too, because `rename` does
  nothing, and succeeds, when both names are already the same file.

#### Changed

- `run` takes its filesystem calls and temporary-name randomness as `LnOps`;
  `node-io.ts` supplies the real ones.
- The README records that `ln -f` still refuses to replace another hard link to
  the source, unlike GNU.
