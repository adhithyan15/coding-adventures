---
category: Testing & coverage
---

# A shared-data count assertion must have an explicit producer pin

A boundary registry change updated the digest and generated tables, but the
same registry's literal row-count assertions in Swift, C#, and the Python
corpus test remained stale. The checked projection still matched byte for byte,
so the producer had no reason to repair those independent count checks and CI
failed only after the change reached another platform.

Keep the count assertions literal so each consumer independently checks the
shape of decoded data. Make the synchronizer own every such assertion with a
unique fail-closed anchor, derive row, input, and distinct-path counts from the
validated canonical document, and test a new boundary with a unique input. The
producer regression should verify regenerated projections and digests,
missing/duplicate-anchor refusal, and idempotence. Updating current numbers by
hand only repairs one revision and leaves the next canonical change exposed.
