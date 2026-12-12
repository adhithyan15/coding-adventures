# #21187 fixture lifecycle contract

Review base: `adhithyan15/coding-adventures` main at `6ae7d3a698cfa7e5b8a640a7bfdf24d3c8f8f104`. This records the implemented fixture setup in the two existing Board VM control test modules. It does not change production controllers or the process supervisor.

## Scope and observed cause

The reset suite uses one disposable Git repository in `ResetControlSourceTests.test_committed_lock_guard_rejects_semantically_equivalent_dependency_reorder`. The BLE suite uses three disposable Git repositories: the nested BUILD spelling test, the admitted-byte loader test, and the source-inventory test. These fixtures perform real `git init`, `git add`, and, where needed, `git commit` operations. Earlier TRACE2 observations attributed detached `git maintenance run --auto --quiet --detach` children to commits in those temporary repositories. This observation applies to the traced fixtures only.

## Required setup

Each existing suite-local initializer:

1. Runs the pinned Git executable's real `git init` in the disposable repository.
2. Before the first fixture commit, sets only that repository's `.git/config` values `maintenance.auto=false` and `gc.auto=0` with `git config --local`.
3. Reads each value back with `git config --show-origin --local --get`, resolves the reported origin and `git rev-parse --git-path config`, and fails unless both identify the repository-local config and the value matches exactly.
4. Preserves the caller's environment, current working directory, commit identity, real add/commit/object checks, and pinned Git path/hash. The reset initializer passes its explicit fixture environment through every Git command.

The change is limited to the four audited initialization sites in the two existing test modules. The test modules remain the build inputs registered by the existing BLE BUILD/controller boundary; no shared helper file or production selector change is introduced. No global or system Git config, inherited process environment, supervisor admission policy, or cleanup behavior is altered.

## Verification and limits

The validation binds the test preimages and the controller, BUILD, Rust source, protocol fixture, Cargo config, and process-control helper inputs to the selected main base by both blob content and mode. It requires the standard guard to verify the exact source manifest before and after execution, and the standard outer supervisor to report a clean exit without adopted processes, stop events, or OOM events. The source map is a bounded candidate projection, not a complete repository namespace map.

The required focused positives are the RESET suite (18 tests) and BLE suite (29 tests), plus Ruff 0.17.4 on the two controllers and two test modules. Each positive run must use the source-bound guard and outer supervisor and must have outer exit 0 with no adoption, stop, or OOM event. The four deliberate supervisor negative controls remain part of the contract: `test_sigterm_to_the_checker_kills_the_command_tree`, `test_a_hang_is_killed_and_reports_what_it_printed`, `test_exited_parent_with_inherited_output_handle_is_not_a_timeout`, and `test_short_timeout_kills_grandchild_before_temp_cleanup`. Keep their intended descendant-rejection behavior distinct from clean positive runs; historical outer-125 results are rejection evidence, never clean positives.

The current scoped execution satisfies the required positives and clean outer conditions. It is limited to the named suites and does not claim a whole-repository pass or Windows/macOS execution. The run-specific manifest, synthetic test-repository identity, and result paths belong in the qualification evidence record rather than this stable contract.

The deliberate process-tree negative controls remain separate: the four named supervisor tests continue to require descendant cleanup or rejection. Historical runs where assertions passed but the outer supervisor returned 125 remain rejection evidence, not clean positives. These results cover the named suites and selected process controls only; they do not claim whole-repository test coverage or Windows/macOS execution.
