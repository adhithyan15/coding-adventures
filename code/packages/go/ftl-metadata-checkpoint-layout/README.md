# ftl-metadata-checkpoint-layout (Go)

This pure planner partitions metadata-reserved blocks into disjoint ordered
checkpoint banks. It reserves checkpoint-frame fragments, one independent
authority page, and the requested next-log suffix in physical block/page order.
`SuffixCapacity` reports the remaining suffix slots for a frame width using the
same admission rules, without allocating coordinates.

The lower metadata layout validates geometry and the protected block set. The
checkpoint codec supplies the minimum and maximum frame lengths. A reservation
is returned only when the selected bank can hold every requested slot.

Run `sh BUILD` with Go 1.26. Callers can check the complete remaining bank
capacity before reading suffix records.
