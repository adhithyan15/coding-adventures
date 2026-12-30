# Native Go build-tool resolver CI fixture repair

## Source and scope

This test-only item starts from `main@6d70e0b51302712dac35dd299bb7c39e1af35771`.
The source pins are `.github/workflows/ci.yml@89d201535204f788bac70dba3d4a2f4b69f24881`,
`code/scripts/tests/test_go_build_tool_native_resolver_ci.py@52d19df979e802347ce50c4474508a46387a8e1a`,
and `code/specs/data/ci-gates.json@8e8d6a347ed9eac8977355107926d1159d792c82`.
The workflow and registry stay byte-identical. Only the test fixture's
environment setup may change, plus this planning spec, backlog and a bounded
verification receipt.

## Fixture contract

The workflow's Bash rollup reads `BUILD_TOOL_JAVA_REQUIRED`,
`BUILD_TOOL_KOTLIN_REQUIRED`, and `BUILD_TOOL_DART_REQUIRED` with `set -u`.
Both test-owned rollup environments, one for push/dispatch and one for PR,
must set all three to `false`. The Python detect guard also validates the
matching outputs from the build plan; its isolated fixture environment must
set `BUILD_TOOL_JAVA_OUTPUT`, `BUILD_TOOL_KOTLIN_OUTPUT`, and
`BUILD_TOOL_DART_OUTPUT` to `false`. These are nine test assignments to six
distinct variable names. None may default a missing production selector or
weaken the guard's fail-closed checks.

The unchanged main test suite provides the executed negative: six test
methods yield seven failing subtests, including an unbound rollup variable.
After the fixture correction, all six methods must pass. In particular, the
existing missing, null, non-Boolean, mismatched and selected-native-failure
cases must still reject through their original assertions; a passing suite
must not be obtained by suppressing or skipping those cases. Run adjacent CI
metadata tests for the unchanged workflow and registry as applicable.

## Verification and release bounds

Use a normal validated nonshallow Git-diff plan with no cache fallback, and
check the `go-build-tool-native-resolver` special-job verdict and all other
33-job flags. Run CI-S20, compiled document-shard checks, build-tool boundary
sync and corpus checks against the exact complete tree where their inputs
are present. Distinguish any inherited corpus detector failure on the branch
from a disposable integration with its separately reviewed P0 fix. SAT and
native Windows outcomes are not implied by a local Linux fixture test.

Review the exact staged tree before committing, then run CI-S19 history,
trigger, private and PR checks, verify a warehouse push by fresh independent
fetch, and run read-only exact-head preflight with a scanned queue body. A
formal queue request may name a truthful `after:` prerequisite; no direct PR
or hosted CI result is claimed by this spec.
