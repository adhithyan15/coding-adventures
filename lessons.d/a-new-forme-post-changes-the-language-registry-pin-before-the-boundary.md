---
category: CI & GitHub Actions
---

# A new Forme post changes the language registry pin before the boundary sync

A Forme post and its identity sidecar are exact TypeScript build inputs.
Adding them to the language source-input registry changes its canonical digest.
The first boundary sync rejected the new blog inputs because its source
registry pin still described the previous registry.

Refresh the language registry and its checked projections first. Update the
boundary's language registry pin, the source-collection fixture, and the
explicit site-input inventory in the corpus test. Then run
`build_tool_conformance.py sync-boundary` to refresh the dependent boundary
projections and digests. Check both `sync-boundary --check` and
`validate-corpus`. A successful local Forme build does not exercise these
cross-language selection contracts.
