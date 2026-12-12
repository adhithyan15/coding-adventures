---
category: Python
---

# Shared Python conformance helpers must not import test-only runners at runtime

A package can call a shared conformance helper from its ordinary `BUILD` even
after its own tests have moved off pytest. Importing pytest at module scope in
that helper still makes pytest a runtime dependency for every consumer. Keep
assertion-only exception checks on the standard library when the helper is
shared with dependency-clean package builds, and verify both the owner and a
consumer in an environment without pytest.
