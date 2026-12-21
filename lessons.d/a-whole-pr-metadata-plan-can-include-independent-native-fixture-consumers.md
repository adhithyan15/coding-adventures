---
category: Testing & coverage
---

# A whole-PR metadata plan can include independent native fixture consumers

The fresh production build-tool dry run succeeded, but the inspection script
wrongly expected its whole-PR affected set to contain only the TypeScript
generator. This PR also adds a shared source-collection case and changes the
conformance model pins. The existing fixture selector intentionally adds native
readers across language lanes and their prerequisites, producing 47 entries.

Keep narrow selector semantics in the focused fixture tests. For the whole-PR
metadata observation, assert the required consumer is present and report the
actual expanded set with its cause. Do not remove legitimate reader selection
or mistake an over-narrow inspection assertion for a production CLI failure.
