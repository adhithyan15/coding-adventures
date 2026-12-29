---
category: Testing & coverage
---

# Coverage runs need evidence-based time guards

A full package suite can take longer under branch coverage than its ordinary
run. A short wall guard that is below an observed clean-suite duration stops
the process before it reports a result, so it proves neither a product failure
nor a pass. Keep the stop as an invalid time-budget setup and size the next
bounded run from a measured clean runtime.
