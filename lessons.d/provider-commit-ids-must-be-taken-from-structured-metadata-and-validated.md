---
category: Repo policy / workflow reminders
---

# Provider commit IDs must be taken from structured metadata and validated

When a provider API returns a commit identifier, use that returned value as data and validate that it is exactly a 40-hex commit ID before fetching files. Hand-transcribing a visually similar SHA can produce a plausible-looking but nonexistent ref and silently bind a review to stale local bytes.

Record the provider ref lookup and each canonical blob SHA alongside the static-validation report; a local blob hash alone does not establish that the source was fetched from the requested provider revision.
