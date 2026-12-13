---
category: Testing & coverage
---

# Compare retained JSON wire shapes without normalizing evidence bytes

A historical-result observer compared an in-memory native projection directly
with its retained JSON representation. The projection uses tuples while JSON
decoding produces lists. That container mismatch can refuse correspondence
even when the artifact streams and all projection values agree.

Preserve the original observer, failed log, frames and unvalidated result.
Use a separate read-only validator that re-admits original frames and compares
structured metadata in its retained JSON wire shape. Keep artifact/report/source
bytes, base64, lengths, hashes, statuses and identities exact. JSON container/key
representation is not permission to normalize evidence or coerce numeric types.
Add mutation controls for changed bytes, metadata types and projection values.
Repeat source/cleanup/data/historical checks before marking a run validated;
do not rerun native code solely to repair an unchanged-output reader mistake.
