---
category: Testing & coverage
---

# Validate complete source archives before extraction and distinguish size refusals from unsafe paths

A host-only Rosie reference acquisition combined path and per-member size checks
under one `unsafe archive member` error. The pinned archive contains a 21 MB
upstream test log; the 16 MB member cap correctly refused it, but the message
suggested a malicious path. Earlier members had already been extracted, leaving
a partial tree that the nonempty-destination guard then refused on retry.

Validate the entire member list before creating files. Report path, type, count,
expanded-size and per-member-size refusals separately. Inspect an exceeded bound
before changing it; retain a finite reviewed cap and the original archive hash.
Retry from a fresh extraction directory, retaining the partial tree until its
contents are confirmed reproducible from the downloaded archive. A local hash
identifies bytes; it does not establish independent upstream authenticity.
