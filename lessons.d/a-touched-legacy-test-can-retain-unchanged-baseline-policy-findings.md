---
category: Testing & coverage
---

# A touched legacy test can retain unchanged baseline policy findings

The snapshot catalog package had zero policy findings in its four new TypeScript
files. A final scope check added the existing portability test, whose only edits
were four inventory constants, then wrongly asserted every scanned file was
clean. Its existing PY2 legacy mock at line309 correctly made that assertion
fail before later provenance checks ran.

Keep new-code zero findings separate from an exact base/candidate comparison for
touched legacy source. Prove its finding records and allowance metadata remain
unchanged, prove unrelated test code structurally identical, and rerun blocked
checks. Do not erase an existing finding, claim a global pass, add an allowance
or broaden the task into another owner's legacy-test migration.
