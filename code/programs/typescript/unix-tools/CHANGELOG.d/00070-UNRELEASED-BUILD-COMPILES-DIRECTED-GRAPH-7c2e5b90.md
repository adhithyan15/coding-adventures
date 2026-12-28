### [Unreleased] BUILD compiles directed-graph

#### Fixed

- `directed-graph` gained an `exports` map that sends a plain Node import to
  `dist/`, so every tool run as a program failed with `ERR_MODULE_NOT_FOUND`.
  BUILD now compiles `directed-graph` after installing it.
