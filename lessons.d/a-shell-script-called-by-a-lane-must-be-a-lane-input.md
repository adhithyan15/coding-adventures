---
category: CI & GitHub Actions
---

# A shell script called by a lane must be a lane input even when it lives under tests

The macOS SwiftUI workflow runs
`code/scripts/tests/kiln_timing_shell_contract.sh` with `/bin/bash` to verify
timing behavior on the runner's Bash 3.2. The lane's path filter uses an explicit
`CI_SCRIPT_PATHS` list for scripts that have no package of their own. The list
omitted this test-directory script, so editing it did not select the lane; the
existing workflow contract test caught that mismatch.

Add every script directly invoked by the lane to its exact trigger list, even
when the file is under `tests/`. Keep the set-difference check that rejects
unregistered scripts and the script-only-change test that proves each listed
path selects the lane. Do not add a wildcard or exempt a test harness simply
because its path contains `tests`.
