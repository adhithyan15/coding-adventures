---
category: Repo policy / workflow reminders
---

# A closed CI gate is a reason to shelve and keep working, not to wait

On 2026-12-26 a session had four finished branches ready while the repository's
queued-run count stayed between 54 and 70, above the owner's limit of 50.
For about six hours it did nothing but re-arm an hourly gate check. No new work
started, and the four branches were never even merged together to see whether
they conflicted.

When the owner asked, the branches were merged into one local warehouse
branch in a few minutes. That surfaced one real conflict: two branches had each
changed the doc-shard plan list. Work then continued on top of the warehouse.

A closed gate blocks delivery, not work. Shelve the finished branch with
everything its PR needs, schedule the next gate check on a long timer, and
start the next piece of work in the same turn. A backup push of a shelf still
waits for a passed `/security-review` of exactly what it pushes; only the CI
gate is waived. The procedure is the warehouse spec, CI-S19 (#23728).
