---
category: Testing & coverage
---

# Filesystem-mode tests must set fixture permissions explicitly instead of depending on the caller umask

The first declared-package adapter tests wrote source fixtures without setting
permissions. Under an owner-only umask they became 0600, so assertions about
0644 admission failed before exercising replay or stale-content checks.

Set fixture modes explicitly when a test needs a particular physical mode.
For source staging, distinguish canonical build modes from host read-access
permissions: the pilot normalizes readable non-executable sources to 0644 and
refuses executable/set-ID inputs. A checkout with owner-only read permissions
must not be mistaken for a change in the source's executable semantics.

Symlink refusal may raise the host's OSError before the adapter's validation
error; tests accept either explicit refusal and still require valid controls.
