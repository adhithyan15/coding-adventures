---
category: BUILD files & dependency management
---

# Check the PowerShell prerequisite before claiming registry generator round-trip tests passed

The shared-catalog change passed its focused Go tests, production build and
vet. A broader internal/hasher run failed because the registry generator
round-trip test requires pwsh and it was not on PATH; graphdiff, plan and
discovery in that same invocation passed. This is a missing development-tool
prerequisite, not evidence of a hasher regression or a full passing suite.

Select an actual available PowerShell runtime or report that check blocked.
Do not skip/weaken the test, substitute a different generator, or call a
partial suite a whole-module pass. Keep native C#/Swift projection execution
separate from shared model/byte-copy checks and explicitly unexercised when
those toolchains are absent.
