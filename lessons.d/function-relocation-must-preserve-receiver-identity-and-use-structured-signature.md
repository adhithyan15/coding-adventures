---
category: Repo policy / workflow reminders
---

# Function relocation must preserve receiver identity and use structured signatures

While extracting the Go action-key brick, a temporary text-based mover keyed
functions only by their method name. Two unrelated `Read` methods therefore
collapsed into one. A greedy signature match also put a result type into a
forwarding call. Source inspection caught both before tests or publication.

Use the Go syntax tree for signature-dependent changes. Track methods by both
receiver and name, retain the original files in git, and compare the complete
old assertion inventory across the resulting test files. Formatting checks
syntax, not argument resolution or preserved method coverage; compile and run
the focused packages after reviewing the move.
