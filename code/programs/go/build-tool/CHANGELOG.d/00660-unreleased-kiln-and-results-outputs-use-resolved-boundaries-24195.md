## Unreleased - Kiln and results outputs are bounded like the build plan

- `-emit-kiln-graph`, `-emit-kiln-steps` and `-emit-results` wrote into the
  output path's parent with `os.CreateTemp`, and removed an older results or
  steps file with `os.Remove`: both followed a linked parent, so a committed
  `esc -> /outside` let a run delete and replace a file outside the checkout.
  They now go through `boundaryOf` and an `os.Root`, and such a path is refused
  by name.
- The repository root is found before these flags are checked.
- A replaced Kiln graph keeps its permissions; a new export is still 0644.
