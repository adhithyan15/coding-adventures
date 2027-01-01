# NN38f — Bounded sparse checkpoint membership

A reader opened under NN38c can issue an opaque `SnapshotAnchor` for its
validated root and training profile. Consume a reader to start a
`MembershipScan` over its captured root and up to four additional retained
anchors from the same profile. The application supplies a source with access
to all these immutable roots and retains their reachable records until the scan
ends. The scan uses the captured anchors even if the authoritative root changes.

Admit one through sixteen distinct nonzero `RecordAddress::Node` or
`RecordAddress::Page` candidates in caller order. A completed report carries
the input anchors and a membership bit for each candidate in that order.
The bit describes whether a typed address is reachable from any supplied root
using the V1 node and page roles. A referenced page counts by its address.
Its payload may still fail a selected-page read. For a backing that shares
physical keys across roles, the reader's typed bits stay separate. An
application assessing physical liveness combines both roles for that key.

Advance in quanta of one through 128 descriptor visits. Walk nonempty roots
depth-first and verify every visited node using the NN38c extent, digest,
magic, level and reserved-byte checks. A leaf reference consumes one visit
without a page-body read. A quantum requests at most 128 node records of
528 bytes each. The maximum pending stack is five roots plus fifteen siblings
at each of five levels. Duplicate root digests need only one traversal.
The scan may revisit shared subtrees and retains a bounded candidate bitset
and pending stack regardless of checkpoint occupancy.

A bad quantum refuses before reading and can be retried. A node or source
failure closes the scan. A source panic propagates. A caller that catches the
unwind still observes a closed scan. Finishing early or after failure returns a typed error
without publishing bits. The scan makes its report available only after
completion and never refreshes the authoritative root. Its report
does not authorize deletion. Pin acquisition, freshness, physical candidate
identity and deletion settlement remain with the application.

Verify empty and multiple captured roots, exact candidate role and order,
quanta boundaries, refusal and missing or malformed node controls. Compare
membership across retained generations to a full-tree reference and use
selected reads to confirm leaf identities.
