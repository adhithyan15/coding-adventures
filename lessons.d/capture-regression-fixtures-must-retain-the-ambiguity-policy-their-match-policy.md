---
category: Testing & coverage
---

# Capture regression fixtures must retain the ambiguity policy their match policy requires

A shared test constructor unconditionally changed ambiguity handling to
`report`, then reused that constructor for captured leftmost-longest patterns.
The checker correctly rejected the inconsistent policy before those fixtures
could exercise runtime accounting. Passing unrelated noncapture cases did not
make the suite qualified.

Keep the default `reject` policy when the fixtures are already unambiguous.
Only request `report` for a test that actually needs that different contract.
Retain the failed setup run, rerun every affected capture/resource case, and
separate fixture corrections from changes to the production optimization.
