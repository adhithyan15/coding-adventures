---
category: Repo policy / workflow reminders
---

# Read the exact graph specification path from the warehouse diff before importing it

The #22012 delivery preflight guessed VER35ee-strict-mapping-graphs.md,
which does not exist. The exact warehouse diff lists
code/specs/VER35ee-symbolic-mapping-graph-data.md. Read that path from the diff
and preserve its normative prefix rather than reconstructing a document name
from a branch, issue label or informal description. The failed read changed
no source or policy state. Discovery and recursive import closure checks must
precede copying source/test dependencies into a fresh main-based delivery.
