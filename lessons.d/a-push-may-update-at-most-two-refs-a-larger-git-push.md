---
category: Repo policy / workflow reminders
---

# A push may update at most two refs: a larger git push is rejected whole (GH013)

A warehouse update and three archive refs were sent in one `git push`. GitHub
rejected every ref (`GH013`, repository rule violations), so nothing was
preserved. An earlier note that the limit was five new branches was wrong.

Push one branch per `git push`, and count nothing as preserved until
`git ls-remote` shows the expected SHA. Do not change repository rules or
force-update a ref to get past a batch-size rejection. See
[CI-S19](../code/specs/CI-S19-warehouse-pattern.md).
