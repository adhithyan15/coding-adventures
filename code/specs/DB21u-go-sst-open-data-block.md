# DB21u — Open a checked SST data block by handle

Add `storage-sst-open-data-block` for the uncompressed restart-block
profile. Given the caller's ReaderAt, a wire block handle, and a
signed exclusive region end, use the admitted bounded block reader
to verify the complete framed extent and decode its trailer. Feed
the resulting payload to the admitted restart-block opener.

Return its immutable checked block so clients can create independent
cursors. Preserve the lower error and return a zero Block when the
read or codec fails. A valid handle reaches the device at most once.
A bad range is refused before I/O. The caller chooses the data-region
bound identified through table metadata. Comparator rules and SST
seek policy are later layers.

Check a real SST data frame, canonical empty and populated blocks,
multiple restart intervals, precise region and signed offset limits,
typed I/O and checksum failures, and malformed restart bytes with a
valid frame. Compare exact decoded entries with independent wire
fixtures and detach outputs from device storage. Run native recipes,
portable checks, race, guided fuzz, controls and exact package graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
