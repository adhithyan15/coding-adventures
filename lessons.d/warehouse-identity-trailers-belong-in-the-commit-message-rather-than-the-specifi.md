---
category: Repo policy / workflow reminders
---

# Warehouse identity trailers belong in the commit message rather than the specification

Warehouse identity trailers added to a specification become part of the durable
technical contract, while the commit itself can still have no warehouse
trailers. Put `Warehouse-Branch` and `Warehouse-Parent` in the commit message's
final paragraph. Before handoff, inspect `git show -s --format=%B HEAD` and
confirm the trailers name the actual branch and parent. If a spec commit was
already made with misplaced trailers, preserve that commit by an immutable ref,
then amend the unpublished commit so the spec text is clean and the message
carries the trailers.
