---
category: Repo policy / workflow reminders
---

# Minimal byte diffs can split identical policy record prefixes

A preservation check found the longest common prefix and suffix around a
single removed policy record. Adjacent records share indentation and the
beginning of their keys, so the minimal removed byte span started inside the
key rather than at the record boundary. Requiring that minimal span to contain
the complete key correctly stopped the check. The runtime source had been
committed and its scoped scan was clean; no policy write had occurred.

Select the complete uniquely keyed original record, validate its parsed key
and count, and prove removing precisely that whole byte block recreates the
reviewed result. Then require exactly one identical block in the fresh ledger,
remove only it and compare all remaining bytes. Never reserialize or replace
the whole current ledger to repair a failed diff assumption. Keep the stopped
observation separate from semantic expected-red and preserve upstream changes.
