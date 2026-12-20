---
category: Testing & coverage
---

# Generated conformance pins include derived counts as well as digests

A source-boundary provenance check correctly verified the exact new row and
projection rendering, then wrongly expected every digest-pin file to differ
only by the digest string. The C# hasher test also contains derived boundary
counts, so that assertion failed before later preservation/policy checks ran.

Apply the existing sync tool's exact digest and count pin rules to base source
when deriving the expected file. Keep exact whole-file equality after those
known changes; do not waive the file or accept unrelated edits. Rerun every
check that the failed guard prevented, and distinguish this verification
premise error from a source or native conformance failure.
