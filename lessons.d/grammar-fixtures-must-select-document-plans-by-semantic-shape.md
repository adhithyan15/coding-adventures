---
category: Testing & coverage
---

# Grammar fixtures must select document plans by semantic shape

A document-sharding test used the first registered plan as if all plans split
at headings and had pinned legacy entries. Registering a compact bullet-list
document first exposed both assumptions: a heading diagnostic assertion failed,
and legacy fixtures indexed an absent hash map.

Select a plan by an explicit path or by the semantic property the fixture needs.
Before reading a pinned corpus, assert that the selected plan has a nonempty
allowlist. Keep generic grammar fixtures separate from registry-order tests, and
continue running real-document checks across every registered plan. Never
reorder production registrations merely to satisfy a fixture that depended on
their previous position.
