---
category: CI & GitHub Actions
---

# Version pins must match the verifier normalization

A caller supplied a hash of raw tool-version stdout, including its trailing newline. The verifier deliberately hashes the decoded version text after trimming surrounding whitespace, so it correctly rejected the caller pin before building.

Generate a version pin from the exact normalization specified by the verifier. Preserve raw stdout and its raw digest separately as observational metadata. A raw output digest and a normalized version-text pin describe different byte sequences even when they identify the same tool version.

Keep the rejected attempt and its context intact. Correct the caller input and give the next attempt a new capture name; keep the verifier rule stable.
