---
category: Supply chain & CI pinning
---

# Retain remote object responses before asserting their identities

A remote tree request failed an expected-identity guard before its response was
retained. That established an unverified response, not that the server actually
created a different tree. The guard correctly prevented later commit/ref writes.

Retain each response before inspecting it. An identical idempotent retry can
then be checked against the exact expected identity without inventing evidence
about the lost response. Verify tree and ordered-parent identities before
updating any published branch; keep operational records outside public artifacts.
