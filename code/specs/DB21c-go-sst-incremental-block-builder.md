# DB21c — Build a bounded SST restart block incrementally

Add a single-owner incremental builder to the existing SST restart-block
package. Create a builder with an admitted restart interval. Append one
opaque key/value entry at a time using the existing canonical prefix, varint,
and restart format. Admit exactly the same ordered sequences and encoded
size limits as the whole-block encoder. Reuse existing prefix and encoded
length helpers so both API paths use one sizing rule.

Define block capacity using the current entry payload plus the candidate entry
and the final restart table. A refused append preserves the entire previous
builder state, including the previous key, entry count and restart positions.
Distinguish the existing entry-count and byte limits with their typed
refusals. Validate and size the candidate before changing any stored state.
Keep at most the packed data and the last key's retained bytes rather than
retaining all logical keys and values. The builder owns all retained bytes.

A snapshot of the builder returns a detached complete payload identical to
encoding the same accepted entries with the whole-block encoder. The empty
builder produces the canonical eight bytes. Repeated snapshots preserve the
builder. Callers can start a fresh block when an append would exceed the
current block's capacity. Block publication and memtable traversal belong to
an adapter.

Test exact bytes against the existing whole-block encoder and an independent
wire oracle. Include malformed interval, same and differing prefixes, empty
keys/values, exact and one-over byte/count limits, footer growth at a restart,
failed append preserving the next entry's compression basis, source mutation
and output detachment. Verify repeated snapshots also open in the checked
reader. Run both build recipes, coverage, race, vet, tidy, guided fuzz, named
controls, Linux/386, Windows compilation and exact affected build graphs.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
