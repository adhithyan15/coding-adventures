# B+ tree leaf split

`Split` checks links and key order, then evaluates every boundary that leaves records on both pages. It minimizes used-byte imbalance and retains the smaller-left boundary on ties. The left page links to the reserved right page; the right page retains the source leaf's successor.

The result includes detached canonical page bytes and a detached copy of the first right-side key. Refusals return a zero result.

Run `sh BUILD` from this directory.
