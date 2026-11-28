# B+ tree page search

`Route` validates a persisted internal page and selects the child of the greatest separator not greater than the query. `Find` validates a persisted leaf and returns a value only for an exact key match. Both use unsigned lexicographic byte ordering and leave input buffers unchanged.

Refusals preserve the complete lower codec error. A miss returns `(nil, false, nil)`, while a stored empty value returns `(nil, true, nil)`. Returned nonempty values are detached.

Run `sh BUILD` from this directory.
