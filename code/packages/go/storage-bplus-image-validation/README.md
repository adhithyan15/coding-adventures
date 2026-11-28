# B+ image validation

`Validate` checks one captured catalog-rooted B+ image without device I/O. It decodes the catalog, walks each child in order, validates inherited key intervals and equal leaf depth, checks the in-order leaf chain, and refuses any unvisited supplied page. `ValidateReachable` applies the same checks through a callback, reading only reached pages and returning the first callback error unchanged. Successful results report the root, leaf height, page count, and leaf count. Inputs are read-only and refusal results are zero values.

Run `sh BUILD` or the equivalent commands in `BUILD_windows` from this directory.
