## Unreleased

### Fixed

- Discovery opened whatever a BUILD name led to: a pipe hung the tool, and a
  link to `/dev/zero` grew memory without bound. Every BUILD read now accepts
  only a regular file of at most 1 MiB, and anything else stops the run, naming
  the file.
