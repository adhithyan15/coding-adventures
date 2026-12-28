---
category: Repo policy / workflow reminders
---

# A fixed bootstrap seed still belongs to an explicit sampling provider

The first unqualified R1 grouped-uncertainty draft called `random.Random(seed)`
inside reusable metric code. A fixed seed made replay predictable but still
acquired a host service inside the core. This was found before publication or
model TEST inference and logged under #23885. Preserve the source epoch rather
than silently relabeling its structural qualification as a new-source proof.

Supply only `draw(group_count, round_index)` to the arithmetic core. Validate the
returned bounded tuple before using it, propagate provider failures, and qualify
the actual sampling distribution/seed at the selected application boundary. Tests
can pass a recorded in-memory transcript. An interface and valid output shape do
not establish uniform randomness or clinical independence. This does not require
new numerical dependencies or a broader capability grant.
