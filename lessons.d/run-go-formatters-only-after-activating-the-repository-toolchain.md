---
category: Repo policy / workflow reminders
---

# Run Go formatters only after activating the repository toolchain

The system `PATH` may omit the repository's pinned Go installation, so a
direct `gofmt` call can fail with `command not found`. Source
`/workspace/.coding-adventures-tools/activate.sh` in the formatter command to
use the configured Go toolchain; this also keeps `go test` and `go vet` on the
same version.
