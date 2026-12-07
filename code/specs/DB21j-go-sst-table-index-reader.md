# DB21j — Decode checked SST table index entries

Extend the standalone Go SST table index package with Decode. Admit one
bounded restart block through the existing checked reader. For a nonempty
index, require one restart offset per entry by using the admitted block
counts before walking any cursor. A canonical empty block yields no entries.

Decode each stored separator and handle in physical order. Treat keys as
opaque bytes. Each entry value must be exactly one canonical checked block
handle. Refuse trailing bytes within a handle value even though the lower
handle codec supports stream parsing. Return detached keys and scalar
handles. Preserve lower errors, return no partial results on a refusal,
and expose typed errors for index restart spacing and trailing handle
bytes. Comparator order and referenced file extents are separate contracts.

Compare exact generated and golden indices with the independent wire
oracle. Cover noncanonical and incomplete handle values, trailing bytes,
late failures, detached keys, canonical empty, full capacity and compact
blocks with large shared prefixes refused before expansion. Qualify both
recipes, guided fuzz, race, mutation controls, Linux/386 execution,
Windows compilation and the exact admitted graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
