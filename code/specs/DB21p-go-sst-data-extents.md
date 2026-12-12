# DB21p — Check the physical order of SST data block handles

Add the standalone `storage-sst-data-extents` package. It accepts an
ordered list of block handles and a signed exclusive region bound.
The caller can supply the start of metadata as the bound when validating
the data handles decoded from an SST index.

Resolve each handle through the admitted framed extent package. Require
each complete framed extent to end at or before the next one begins.
Adjacent extents and gaps are valid. Duplicate, crossed and overlapping
ranges fail. Preserve every typed lower error. Validate the signed
region and a portable list bound of 16,384 entries before allocation
or per-handle work. Use an empty successful result for an empty list
with a valid region. Failures return no partial slice.

Return detached checked extents in input order. Leave index
key ordering, block checksums and file I/O to their callers. This
primitive establishes only the completeness, order and containment of
the physical ranges.

Check exact adjacency, gaps, invalid first and final handles, signed
limits, overlap by one trailer byte, duplicate offsets, empty list
and full capacity. Compare to independently calculated arbitrary-
precision extents, with fuzz, race, mutation controls, both recipes,
Linux/386 execution, Windows compilation and exact graph qualification.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
