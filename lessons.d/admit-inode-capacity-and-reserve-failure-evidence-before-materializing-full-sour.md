---
category: CI & GitHub Actions
---

# Admit inode capacity and reserve failure evidence before materializing full source copies

The first full/cone declared-package comparison admitted more than 8 GiB of
free byte space, but omitted inode admission. A partial full checkout created
250,797 files and 555 directories before the shared filesystem reached zero
free inodes. About 14 GiB of byte space remained. Creating the command's
stderr/result files then failed too, so its precise Git exit and stderr were
not retained. No tests, builds or parity controls ran.

Budget tracked files and distinct parent directories for both copies, plus
Git metadata/index rewrites, evidence sinks and tool temporary/output files.
Reserve evidence directory entries and bounded failure/status streams before
setup. Sample both byte and inode capacity with headroom; sampling is not a
global reservation and concurrent work can still exhaust either resource.

Record such a run as failed setup, preserving unknown results as unknown.
Remove only known regenerable disposable materialization to recover capacity,
preserve source objects/logs and existing warehouses, and obtain a new decision
before retrying. Preserve the executed harness too: an unexecuted `_core.py`
control typo in this attempt must be corrected to actual `core.py` in a
separately reviewed revision, rather than rewriting the failed evidence.
