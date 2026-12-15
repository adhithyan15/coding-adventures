---
category: CI & GitHub Actions
---

# Run the focused prelaunch lint so W70 I001 failures do not reach W71 acceptance

The W70 prelaunch check caught an I001 import-order failure that the focused
tests could not expose; W71 was accepted only after the strict Ruff check was
clean. Keep the lint result separate from runtime evidence and do not call a
postimage accepted while that guard is red.
