---
category: Python
---

# Do not edit or auto-fix a source file whose sha256 a running training job will record as code_sha256

**What went wrong.** A training job that writes `code_sha256` (the sha256 of `adj106_core.py` at the moment the job *finishes*) was running for ~100 minutes. During that window an inference-only bug (`snap_and_trim` indexing past the end of the input) was fixed in the same file. The job's training path was untouched, but its recorded `code_sha256` is now the hash of code it did not start with. A blanket `ruff check --fix` run in the same directory could have rewritten the file silently too.

**Fix / disclosure.** The file was frozen after that single edit, the edit is disclosed in FINDINGS, and both replica runs saw the identical file history, so their bit-for-bit comparison is still valid.

**Rule.** Hash the code at job *start* (write it into the meta file before the first step), keep hashed modules read-only while a job runs, and run formatters/auto-fixers only on files that are not hash-pinned. Put bug-prone inference helpers in a different file from the training code, or finish the inference path before launching.
