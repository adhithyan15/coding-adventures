---
category: Cross-platform & Windows BUILD_windows
---

# A fresh evidence controller must canonicalize its temp parent for a path-guarded writer

The Rust CRC and IR evidence controllers created `WARRANT_EVIDENCE_OUT` under
Python's default system temp path and required a new regular manifest. Both
controllers passed their build steps on Linux, but the macOS job reported that
the fresh manifest was missing even though the Rust evidence TAP and package
tests passed. The Rust manifest writer intentionally refuses symlinked parent
components. On macOS the temp path spelling `/var/folders/...` traverses a
symlink to `/private/var/folders/...`, so the writer rejected the output path
and returned after printing its refusal.

Resolve the selected system temp parent before creating the unique output
directory. Keep the writer's path guard, absent-output requirement, regular-file
check, and exact committed-byte comparison. Test both default temp-root
selection and an explicitly supplied symlinked parent with a bounded child that
checks its received path and writes a small known manifest. Do not infer that
the controller works on macOS from Linux's real `/tmp` path; a macOS CI rerun is
still required.
