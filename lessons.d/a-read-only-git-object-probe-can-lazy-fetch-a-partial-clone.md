---
category: Supply chain & CI pinning
---

# A read-only Git object probe can lazy-fetch a partial clone

A commit-existence check used `git cat-file -e` against a shared partial clone.
It looked like a read-only query, but the missing promisor object triggered a
lazy fetch and wrote a pack, index, reverse index, and promisor marker into the
shared `.git` directory. Interrupting the command did not undo those writes.

For qualification, do not query the shared partial clone. If a Git object
reader is required, run an immutable reader with transport disabled under the
source guard and pass the exact full object ID. Do not use revision-peeling
syntax or `status`/`fetch` against a shared partial clone. When a required blob
is absent, retrieve it through pinned REST, then verify its Git blob OID, size,
path, and mode against the authenticated tree inventory before use. Preserve
interrupted-fetch evidence and keep temporary views in RAM.
