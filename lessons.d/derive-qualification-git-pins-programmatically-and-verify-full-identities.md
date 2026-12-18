---
category: Rust
---

# Derive qualification Git pins programmatically and verify full identities

A qualification helper's workspace-lock blob pin was copied from a Git command by hand and lost its final two characters. The reviewed spec had the correct 40-character object ID, but the helper held a 38-character value, so two helper tests correctly rejected otherwise valid preflight evidence. The first diagnosis blamed stale test fixtures; comparing the expected helper identities with `git rev-parse <trusted-base>:<path>` showed that the helper constant itself was truncated.

Derive every pinned Git blob from the trusted base programmatically, require exactly 40 hexadecimal characters, and compare the entire expected identity table against Git objects before testing. Keep content SHA-256 values distinct from Git blob IDs. When a test reports an identity mismatch, inspect the pin and measured object before attributing it to a fixture; preserve the failing log and correction record.
