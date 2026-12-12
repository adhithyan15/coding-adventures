# DB21i — Expose counts on a checked SST restart block

Extend the existing immutable Go restart Block with EntryCount and
RestartCount. EntryCount reports the number of encoded entries admitted by
Open. RestartCount reports the number of physical offsets in the admitted
restart table. A canonical encoded empty block has zero entries and one
restart offset. A zero-value Block has both counts zero.

Derive the counts during the existing bounded structural validation. A
count query reads only stored metadata. It never reconstructs keys, advances
a cursor or borrows external storage. Preserve existing Open errors and
cursor behavior. Index readers can require one restart per entry using these
counts before reconstructing any keys.

Verify exact results for canonical empty, zero value, full entry capacity,
several restart intervals and nonuniform valid restart placement, with
independent wire fixtures. Confirm compact high-reuse blocks report counts
without expanding shared prefixes. Retain error identity, concurrent
immutable reads, race, fuzz, mutation checks, both recipes, Linux/386
execution, Windows compilation and the unchanged package graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
