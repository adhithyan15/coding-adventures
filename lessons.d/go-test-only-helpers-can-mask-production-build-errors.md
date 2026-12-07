---
category: CI & GitHub Actions
---

# Go test-only helpers can mask production build errors

`go test ./...` compiled the build-tool package because a test file in the same
package defined `containsString`. Production `repository_inputs.go` then used
that helper, but CI's normal binary build excludes `*_test.go` and failed with
`undefined: containsString`. Keep production selectors on production or
standard-library helpers, and run `go build ./...` plus a CLI smoke command in
addition to tests whenever a production source file changes. A passing test
suite does not prove the non-test package compiles.
