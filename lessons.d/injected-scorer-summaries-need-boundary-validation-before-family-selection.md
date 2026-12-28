---
category: Testing & coverage
---

# Injected scorer summaries need boundary validation before family selection

An injected scorer can return a result with a wrong count, a boolean, a
negative metric, or NaN without raising. Validate the summary type, exact
integer count against the request, and finite nonnegative MAE and p95 before
storing it or using it to lock a family. Keep the scorer's valid metrics intact:
the core checks its boundary contract, while the injected evaluator owns its
scoring rule.
