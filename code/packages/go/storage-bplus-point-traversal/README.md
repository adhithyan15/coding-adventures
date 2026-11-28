# B+ tree point traversal

`Lookup` opens the supplied page layout, follows at most 64 persisted internal-page links, and searches the reached leaf. It detects a repeated page before another read and preserves exact errors from the pager, slotted codec, page codecs, and page search.

The operation is read-only. It returns a detached value on a hit, preserves empty-value presence, and returns a nil value for a miss. The caller must keep the device image stable during lookup.

Run `sh BUILD` from this directory.
