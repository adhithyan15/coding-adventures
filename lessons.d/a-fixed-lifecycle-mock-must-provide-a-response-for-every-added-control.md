---
category: Testing & coverage
---

# A fixed lifecycle mock must provide a response for every added control run

Adding VER35ai's invalid-mode control increased the fixed extractor lifecycle
from three runtime roots to four. A context-disagreement test still supplied
only three mock responses and raised StopIteration instead of exercising the
intended refusal. Extend every finite response sequence alongside the new
control and keep ordered run-count expectations consistent. The production
exception boundary should not swallow a broken test harness as an input refusal.
