---
category: BUILD files & dependency management
---

# A nested Go module workdir requires module-relative paths for formatters

Running `gofmt` from a nested Go module with monorepo-root-relative file names
fails because those names are resolved from the module directory. Use absolute
paths for shared formatting commands, or keep the command and paths relative
to the same working directory. The Go test command should still run from the
directory containing its `go.mod`.
