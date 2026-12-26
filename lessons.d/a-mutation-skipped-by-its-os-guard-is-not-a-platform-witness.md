---
category: Cross-platform & Windows BUILD_windows
---

# A mutation skipped by its OS guard is not a platform witness

A mutation runner can name a real native-only test and still fail to prove the mutation on another OS. In the bounded locked-create inventory controls, two witnesses use a test guarded to skip unless the host is Linux. Selecting those controls from the Windows recipe caused the mutation runner to report that the expected witness was missing after the test command itself succeeded.

Keep the full mutation set in the Linux recipe. Give the Windows recipe an explicit allowlist of controls whose witnesses run there, and keep the runner strict: unknown selections, missing witnesses, successful mutants, and build failures must remain errors. Do not turn a skipped test into a successful mutation result. Confirm native platform execution from the actual required CI job; a local cross-compile is compile evidence only.
