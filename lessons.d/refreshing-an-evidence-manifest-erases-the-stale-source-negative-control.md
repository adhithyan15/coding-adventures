---
category: Testing & coverage
---

# Refreshing an evidence manifest erases the stale-source negative control

When adding a root attribute to the shared fixture source, I updated an older test that deliberately changes `src/lib.rs` without refreshing `evidence/test-manifest.json`. That test stopped exercising the stale-source check and failed its expected `CC08` assertion.

Keep the fixture's new required attribute in the modified source, but leave the manifest stale when the test's purpose is to prove source-digest mismatch. Refresh the manifest only in tests that need the changed source to reach a later rule.

