# MED11 — Selected model/export/grounding identity join

Before heldout input or deployment, compare actual exported artifact bytes to
independently verified DEV-selected model identities. This byte-only extraction
of frozen F3 artifacts.py does not select a checkpoint, decode NumPy archives,
run inference, read a heldout or grant resource authority.

Require exact parent and candidate raw/canonical manifest hashes, selected
weight hash/step/threshold, unchanged architecture/config/schema/parameter count,
and the same frozen raw/canonical grounding table for both audited readers and
the export. Audited identities originate from separately qualified numerical
sessions and source epochs. They are input evidence, not authenticated tokens;
a malicious caller who forges both sides is outside this comparison's claim.

Bound each manifest/table to1MiB and weights to64MiB before parsing/hashing.
Reject duplicate keys, invalid UTF8/nonfinite JSON, bool numeric identities,
invalid digests, changed metadata and mismatched bytes. Return a closed immutable
artifact ticket only when every join holds. No fallback/threshold search/retry,
provider discovery, native operations or numerical dependencies are included.

Freeze F3 provenance in the package. JSON validation and byte identity cannot
establish finite/shape-correct arrays, clinical labels, model quality, runtime
source honesty, provenance authenticity or complete training/history. Those
remain separately qualified upstream obligations; no receipt alone permits TEST.
