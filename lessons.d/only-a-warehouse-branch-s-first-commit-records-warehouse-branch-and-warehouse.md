---
category: Repo policy / workflow reminders
---

# Only a warehouse branch's first commit records Warehouse-Branch and Warehouse-Parent

A follow-up commit on an existing warehouse branch was given both trailers,
with `Warehouse-Parent` naming the branch itself at its previous head. The
release preflight reads the newest commit carrying `Warehouse-Branch`, so it
took that commit's parent as the branch's base. It then refused to enqueue:
"parent ... has no merged PR". The pushed commit could not be amended.

CI-S19 puts the trailers in a branch's first commit only. `Warehouse-Parent`
names the branch it was built on, `main@<sha>` or a parent branch, never the
branch's own earlier head. Later commits carry only the attribution lines.
If a wrong pair has been pushed, a new commit that restates the original
pair restores the base, because the preflight takes the newest one.
