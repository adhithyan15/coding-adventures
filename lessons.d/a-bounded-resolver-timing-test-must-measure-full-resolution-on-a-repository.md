---
category: Testing & coverage
---

# A bounded resolver timing test must measure full resolution on a repository-root fixture

The Windows `build-tool` job failed
`TestSecurityRound2LongContinuedEntriesAreRefusedQuickly`: the test reported
2.1099162 seconds against its one-second limit. The fixture had no `.git/HEAD`
marker and the test used the refusal helper instead of exercising the complete
resolver, so the timed path did not match the behavior the test was meant to
bound.

Keep the one-second limit. Build the synthetic fixture with the repository-root
marker, call `ResolveWithTestTriggers`, and assert the exact `CargoManifestError`
path and reason for both the large continued entry and the too-many-lines case.
Measure fixture setup separately from the complete resolution. Do not pass the
Windows failure by raising the threshold or by timing only a helper.
