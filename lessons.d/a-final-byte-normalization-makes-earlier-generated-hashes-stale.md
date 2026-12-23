---
category: Testing & coverage
---

# A final byte normalization makes earlier generated hashes stale

A generated artifact hash identifies the exact input bytes that were hashed. If
formatting or trailing-whitespace normalization changes an input afterward, an
earlier projection hash no longer describes the final artifact.

In a sharded changelog, the projection hash was captured before removing an
extra blank line at the end of the new shard. The new shard blob and complete
projection both changed after that normalization, while the historical prefix
still reconstructed byte-exactly. The earlier full-projection hash was stale
measurement, not a reason to preserve the extra blank line or rewrite history.

After the final byte edit, rerun the registered generator against the committed
sources. Record the full projection hash from those bytes, and verify the
historical prefix separately. Do not reuse a value captured before formatting.
