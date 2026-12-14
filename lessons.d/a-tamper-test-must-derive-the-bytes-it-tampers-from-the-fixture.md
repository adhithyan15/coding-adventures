---
category: Testing & coverage
---

# A tamper test must derive the bytes it tampers from the fixture, not hard-code a hash prefix

**What went wrong.** `ca-assurance-report`'s `the_manifest_header_is_checked` upper-cased a receipt hash with `text.replacen("\"sha256\": \"6ccf", "\"sha256\": \"6CCF", 1)`. When `receipts/blocks.txt` was regenerated, its hash stopped starting with `6ccf`, the replacement silently did nothing, and the test failed with "the manifest was accepted". Worse, if a later hash had happened to start with `6ccf`, the test would have tampered with the wrong entry.

**The fix.** The test finds the first hash in the committed fixture, asserts it has a lower-case letter to change, and upper-cases all 64 digits.

**What to do differently.** In a tamper test, derive the bytes to change from the fixture itself, and assert that the tamper actually changed the input. That way a regenerated fixture cannot turn the test into a no-op.

