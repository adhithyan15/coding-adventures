# DB-E168 — Publish persisted Go B+ page codecs and key routing

Build the two node formats over the canonical slotted page and
key-value record. Each format has a narrow contract. A lookup uses
the leaf format for an exact key and the internal format for a child
ID and its ordinal.
[Leaves](DB13a1-go-bplus-leaf-page.md) · [Internal pages](DB13a2-go-bplus-internal-page.md) · [Search](DB13a3-go-bplus-page-search.md) · [Child ordinal](DB13c7b1-go-bplus-child-ordinal.md)

Publish the validated leaf and internal runtime from `42e91357dc3`
and `f8919ce9725` with their v1 manifests from `3dcab851bed`.
Publish the search package from the normalized `9331da0be81`
implementation and the separately specified `fa2ee91c588` extension.
Each format or operation has a specification before its change.

Confirm exact bytes, boundary keys, malformed record refusals,
leaf links, the ordered child interval and ordinal. Run both native
lists, race, vet, tidy, guided inputs, mutation controls and all
metadata checks on the reconciled release archive. Verify selected
native jobs and both required gates, then confirm the reviewed
paths on fetched main.
