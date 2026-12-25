---
category: Repo policy / workflow reminders
---

# Discover existing source paths before assuming artifact or evidence module names

An investigation guessed `ver35_artifact.py` and `ver35_evidence.py`; neither exists. The actual byte and evidence boundaries are spread across specifically named modules. Discover paths with `rg --files` first, then read the exact returned files and their public definitions. A conceptual role is not a reliable source filename.
