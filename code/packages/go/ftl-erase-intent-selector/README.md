# ftl-erase-intent-selector (Go)

`SelectUnique` selects one sequence-admitted committed erase-intent observation
for an incomplete target identified by physical block and completed-erase
generation. Mapping records and intents for other target identities are
ignored. Zero exact matches return `ErrMissingIntent`; multiple distinct
sequence-admitted matches return `ErrAmbiguousIntent`, including records with
equal stale masks. This avoids inferring pre-erase state from erased marker
bytes or choosing a record by metadata page position.

The caller first reads protected metadata slots and advances H1 sequence order,
then passes the complete accepted window with duplicate outcomes omitted. This
package does not perform physical reads, admit journal order, impose a producer
fence, or bind roles. A selected result preserves the record's metadata block,
page, and metadata erase generation separately from its target identity, and
owns a detached stale mask. The selected-set binder remains responsible for
target geometry, marker compatibility, and role reconstruction.

`BindWindow` adds the retained physical image boundary: it rejects out-of-range
or future target identities in accepted-record order, then selects exactly one
current-generation intent for each incomplete block in ascending physical
order. It delegates the complete selection set to the existing role binder,
which returns detached roles and preserves its marker and image-shape errors.

The scan is linear in the supplied window. It holds one candidate during the
scan and allocates only one stale-mask copy on a unique match.

Run `sh BUILD` with Go 1.26. The runtime uses local first-party Go modules only.
