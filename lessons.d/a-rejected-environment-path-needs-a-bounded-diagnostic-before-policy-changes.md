---
category: Security boundaries
---

# A rejected environment path needs a bounded diagnostic before policy changes

A Windows D174 run refused a Cargo-added `PATH` entry, but the refusal log did
not identify that entry. The failure does not prove whether the entry is a
legitimate runtime directory or an unsafe path, so it is not enough evidence to
change the allowlist.

On the existing refusal path, report only the environment variable name, added
entry ordinal, bounded escaped path (or truncated prefix/suffix, byte length and
SHA-256), and the validator's existing containment, pinned-runtime and
reparse/validity results. Keep the refusal and checks unchanged, and do not dump
the environment. Use a native Windows run to observe the actual value before
proposing any policy change.
