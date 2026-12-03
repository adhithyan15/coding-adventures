---
category: BUILD files & dependency management
---

# Bind a Go BUILD command to its module root and exact source bytes

While auditing the legacy Go build-tool test command, I initially relied on a
same-named `BUILD` from a different Go program and recorded the wrong flags.
The pinned `code/programs/go/build-tool/BUILD` actually runs
`go test -timeout=15m ./... -v`. This was caught before any tests or source
files were changed.

A `BUILD` basename does not identify the owning Go module. Before using a build
command as evidence, record its absolute checkout path and exact committed
bytes together with the command's working directory, Go version, and
`go list`'s `Dir`, `Root`, and `Module.Dir`. Verify the bytes against the pinned
commit, for example with `git show <commit>:<path>`. If those identities do not
line up, stop and correct the source before running tests or timing the command.
