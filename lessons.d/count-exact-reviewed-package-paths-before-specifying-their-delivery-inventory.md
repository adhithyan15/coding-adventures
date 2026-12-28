---
category: Repo policy / workflow reminders
---

# Count exact reviewed package paths before specifying their delivery inventory

The standalone catalog delivery spec called the original package fifteen
files before counting its exact Git tree. `git ls-tree -r --name-only` shows
fourteen. Correct the specification before source copying and derive the
allowlist from that reviewed tree; an informal file count is not provenance.
