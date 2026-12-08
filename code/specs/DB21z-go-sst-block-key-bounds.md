# DB21z — Expose checked SST data-block key endpoints

Extend the Go `storage-sst-block-lower-bound` package with
`KeyBounds(block, compare) (Bounds, bool, error)`, where Bounds
contains First and Last byte keys. It validates the whole checked
block and returns its first and last ordered keys. The next writer
step will qualify index separators against these endpoints.

Preserve LowerBound and its refusal order. Use the same internal
full key-order scan for both operations. Refuse a missing comparator
and an unopened zero Block before touching keys. Admit individual
key encodings and require strict ordering between each adjacent
pair. Preserve exact typed lower comparator failures. The canonical
empty block returns a zero Bounds and false. A refusal returns
zero Bounds and false, even when the first and last supplied keys
look ordered.

A block with one or more valid entries returns true. Bounds hold
detached keys independent of the checked block, caller input and
the other bound, including for a singleton. An empty key is valid
when admitted by the comparator. Keep only the current, previous
and needed output entries. Use the admitted cursor and its existing
bounds. Keep the additional API free of I/O, query-specific fake
keys and new package dependencies.

Replay ascending, descending and typed internal-key comparators,
singleton and empty keys, absence, full entry bounds, late malformed
keys and order errors, and independent output mutation. Re-run the
existing lower-bound oracle unchanged. Check both recipes, race,
guided inputs, clean mutation controls, i386 execution, Windows
compilation and exact graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
