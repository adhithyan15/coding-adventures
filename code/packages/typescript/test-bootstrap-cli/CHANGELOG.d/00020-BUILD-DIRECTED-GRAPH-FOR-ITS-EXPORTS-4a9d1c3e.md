## [0.1.0] - BUILD compiles directed-graph

`directed-graph` gained an `exports` map that sends a plain Node import to
`dist/`, so this package's BUILD and BUILD_windows now compile it before the
command runs.
