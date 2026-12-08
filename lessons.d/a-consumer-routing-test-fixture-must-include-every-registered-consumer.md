---
category: Testing & coverage
---

# A consumer-routing test fixture must include every registered consumer

A merged source-input registry added shared Warrant consumers for a process
supervisor, but an existing v2 routing test still supplied only the previous
consumer roster. The production selector correctly failed closed because the
fixture omitted the newly required Rust protocol and IR packages.

When multiple branches add consumers for one shared input, merge the routing
test rosters as well as the selector expectations. Keep all consumers in the
fixture, assert the union for all-language plans, and assert the filtered
subsets separately. A fail-closed test failure here is an incomplete fixture,
not evidence that a provider edge should be removed.
