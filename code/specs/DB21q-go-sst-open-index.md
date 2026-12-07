# DB21q — Open a checked SST index

Add `storage-sst-open-index`. Accept an io.ReaderAt and signed file size.
Open the table directory with the admitted footer opener, which both
reads the exact tail and constrains its two block extents. Use the
checked index extent for a second exact read with a private frame
buffer. Decode the uncompressed trailer before decoding the index.

Resolve each decoded data handle through the ordered data-extents
package. Use the start of the metaindex as the exclusive bound.
Report the directory and entries in physical input order, with one
opaque separator key and checked data extent per entry. Keep all
keys detached from inputs and results of separate opens. An empty
valid index yields an empty entry list. Every failure returns a zero
result and preserves the applicable lower error.

The complete I/O trace for a successful call has one footer read and
one framed index read. Metaindex and data-block contents remain
unread. The format supports ordered gaps between frames. Key
comparison and seek policy belong to the consumers of the index.

Check exact real file and synthetic-tail opens, never reading hidden
trailing bytes. Exercise index CRC and kind errors, incomplete frame
and secondary physical errors, joined EOF, malformed restart and
handle bytes, data-block overlap, order and metadata crossings,
empty indexes, the maximum index entry count and signed file limits.
Run both recipes, race, guided fuzz, negative controls, Linux/386,
Windows cross-compilation and the exact affected build graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
