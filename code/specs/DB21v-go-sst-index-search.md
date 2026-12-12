# DB21v — Admit ordered SST separators and find a lower bound

Add a standalone `storage-sst-index-search` package. Accept a list
of separator key bytes and a caller-selected comparator of the form
`func(left, right []byte) (int, error)`. A comparator defines a stable
strict total order and treats both key slices as read-only. Its
result has the sign of the comparison; it may report a typed
decode failure for keys outside its domain.

Construct an immutable index with owned separator bytes. Reject a
missing comparator first. Check the index-profile limits of 16,384
keys and one MiB of total key bytes before copying. Admit each key
using the comparator and require adjacent keys to be strictly
increasing under that order. Preserve comparator errors and return
a zero index for a refusal. An empty index with a valid comparator
is allowed.

Find the first separator that compares greater than or equal to
the query with binary search. Return its ordinal and true, or the
key count and false when the query follows every key. Validate the
query with the comparator and propagate its errors. The zero index
uses the missing-comparator refusal. Store no query bytes, and
share an index across independent queries when its comparator
supports concurrent calls.

Compare the binary result with a linear oracle using unequal,
equal, before-first, after-last, and empty cases. Check descending
collations, comparator errors, repeated separators, detached input,
bounded comparator calls, concurrent queries, both recipes, fuzz,
mutations, Linux/386 execution, Windows compilation and exact graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
