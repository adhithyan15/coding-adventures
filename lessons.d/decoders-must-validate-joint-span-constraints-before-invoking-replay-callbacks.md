---
category: Security boundaries
---

# Decoders must validate joint span constraints before invoking replay callbacks

The evidence decoder checked each accepted/withheld interval independently but
missed overlap across the combined population. A self-consistent malformed wire
header could therefore reach CPU replay even though encoding rejected that same
record. Individually bounded fields do not establish a joint format invariant.

Validate both UTF-8 endpoints and the sorted union of all accepted and withheld
intervals. Parse and validate both arms before invoking any replay callback, so a
malformed second arm cannot trigger work for the first. Test every overlap family
and split-codepoint endpoint with an owned replay counter that remains zero.
Issue #24015 records the scoped format gap; matching hashes are consistency,
not source authentication. Preserve predecessor source epochs and requalify
byte-identical valid records through the corrected decoder.
