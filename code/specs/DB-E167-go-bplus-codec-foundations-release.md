# DB-E167 — Publish the Go byte formats beneath persisted B+ pages

Release a fixed-width page with stable slot ordinals and a bounded
record for opaque key and value bytes. The B+ leaf and internal
page packages will compose these canonical encodings.
[Slotted pages](DB11c1-go-slotted-page-codec.md) · [Key-value records](DB10c-go-key-value-record.md)

Use the runtime and tests from `1b24bb47335` and `38b5e8aed9c` with
their admitted v1 manifests from `3dcab851bed`. Put each specification
before the matching package. The release uses the already published
page addressing contract and leaves later slot edit operations and
persisted B+ page types for their own slices.

Compare exact canonical bytes and malformed records at portable
boundaries in the current release archive. Run both build lists,
race, vet, tidy, guided inputs, clean mutation controls, and the
full metadata suite. Confirm native build selection for both packages,
then verify both required gates and the merged scope against the
reviewed head on fetched main.
