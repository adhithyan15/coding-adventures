---
category: BUILD files & dependency management
---

# An empty inline env assignment in a BUILD line fails detect; clear the variable in the harness instead

**What went wrong.** The nib-conformance PR's `lang-aot/BUILD` line began
`JAVA_TOOL_OPTIONS= _JAVA_OPTIONS= NIB_CONFORMANCE_REQUIRE_TOOLS=... cargo test ...`.
The test passed locally. On CI the `detect` job failed before any build ran.
`validateWindowsEnvAssignments` (`code/programs/go/build-tool/internal/validator/validator.go`)
rewrites a package's BUILD lines into cmd's `set "X=..." && cmd` form when the
package has no BUILD_windows, and it rejects an empty assignment (`X= cmd`),
because `cmd /C` has no form that runs it.

**Fix.** Drop the prefix. Clear the variables in the child process that needs
them clean; here that was the harness's `java_cmd`, which calls `env_remove` on
`JAVA_TOOL_OPTIONS`, `_JAVA_OPTIONS` and `JDK_JAVA_OPTIONS`. That holds on every
platform and for any caller, not only for the BUILD line.

**Do differently.**
- Before pushing a BUILD change, run the build tool once locally, for example
  `./build-tool -diff-base origin/main -dry-run` from the repo root. It runs
  the same BUILD validation as `detect`.
- An inline `X=value` with a non-empty value is fine.
- To unset a variable, do it in code, or write a BUILD_windows by hand.
