---
category: Security boundaries
---

# Public qualification evidence must exclude private operational records

An automatic upload review rejected a qualification manifest that included
internal workspace paths and connector lease/transport receipts. A general
request to land a feature does not by itself authorize publishing those
operational records. The upload stopped before commits or branch updates.

Keep the complete local evidence private. Publish only the necessary source,
tests, frozen semantic fixtures and a concise qualification summary containing
public repository object IDs, numeric outcomes and explicit limitations. Review
every intermediate unpublished tree as well as the final tree: removing a record
in a later commit does not make publishing its earlier version safe. Preserve
the original local history privately and obtain a fresh independent review of
the proposed public history before resuming upload.
