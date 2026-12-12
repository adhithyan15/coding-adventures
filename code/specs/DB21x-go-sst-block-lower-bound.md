# DB21x — Check block key order and locate a lower-bound entry

Add `storage-sst-block-lower-bound` for a checked restart block.
Accept an immutable block from the restart codec, query bytes, and
a comparator of the form `func(left, right []byte) (int, error)`.
Use the block's public cursor. A comparator defines a stable total
order, treats key slices as read-only and may refuse a key encoding.

Validate a missing comparator and the unopened zero block before
iterating. Validate the query's reflexive comparison. Check every
decoded key's comparator admission and strictly increasing order
between adjacent keys. Keep the first entry whose key is at least
the query according to that comparator. Continue checking the
remaining entries before returning the candidate.

A successful result contains that detached cursor entry and true.
A query beyond the block returns a zero entry and false. Preserve
typed comparator failures and refuse malformed comparator
reflexivity or key order with a zero entry and false. The canonical
empty block can be queried. Bound the scan using the admitted
block's entry, byte and key limits. This checked linear scan
provides the reference for a later restart-point seek.

Check exact, before-first, between, after and empty queries, reverse
order, malformed singleton keys and targets, and latent order or
comparator failures after a candidate. Check result detachment,
query independence, both recipes, race, fuzz, controls, Linux/386,
Windows compilation and exact graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
