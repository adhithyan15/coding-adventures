---
category: Repo policy / workflow reminders
---

# Activate the repository toolchain before invoking Go commands

**Category:** Repo policy / workflow reminders

### What happened

During the D187 registry-routing check, an unactivated `go test` invocation returned
`Go: Unknown option: test` and exited before running tests. The exact executable
resolved by that first invocation was not recorded, so the message alone does not
identify the underlying command or wrapper. After sourcing
`/workspace/.coding-adventures-tools/activate.sh`, the focused Go routing tests ran
and passed.

### Durable fix

For Go checks in this workspace, source the repository tool activation script before
the command. Verify `command -v go` and `go version` when the selected toolchain is
material to the check. A command's spelling does not establish that the intended
compiler or test runner was invoked; record a failed preflight as “no tests ran,”
then rerun only after tool identity is established.
