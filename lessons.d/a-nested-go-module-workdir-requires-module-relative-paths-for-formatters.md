---
category: BUILD files & dependency management
---

# A nested Go module workdir requires module-relative paths for formatters

Running `gofmt` from a nested Go module with monorepo-root-relative file names
fails because those names are resolved from the module directory. Use absolute
paths for shared formatting commands, or keep the command and paths relative
to the same working directory. The Go test command should still run from the
directory containing its `go.mod`.

During native snapshot work, combining repository-root formatting and Go tests
in one command repeated the inverse failure: formatting succeeded, but Go
found no module at the repository root. Split those commands into tool calls
with explicit working directories; do not initialize a module to repair a
command issued from the wrong directory.
