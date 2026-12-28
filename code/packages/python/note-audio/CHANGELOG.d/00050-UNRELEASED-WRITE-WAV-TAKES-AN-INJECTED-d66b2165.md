## [Unreleased] - write_wav takes an injected sink

- **Breaking:** the re-exported `write_wav` takes a `WavByteSink` instead of a path (see `wav-sink`), and `OutputPath` is no longer re-exported. This makes the package's empty capability list accurate.
