# DB-E174 — Publish Go B+ whole-tree validation

Release validation over captured page images and the block-backed
read path. Check the catalog, every reachable page, inherited
key bounds and the exact in-order leaf chain.
[Image validator](DB13d1-go-bplus-image-validation.md) · [Reader validation](DB13d2a-go-bplus-page-reader-validation.md) · [Device image](DB13d2b-go-bplus-device-image-validation.md)

Carry the exact image validator from `7071d2b129a`, the ordered
reader extension from `e26d0c9f151` and the device adapter from
`add1e6211eb`. Introduce each contract before its implementation.

Verify catalog vacancy, root and child identity, aliases, missing
pages, malformed frame precedence, equal leaf depth, key ranges
and link order. Compare exact selected physical reads, short
blocks, error identity and durable state after restart. Test
captured-image and device validation on the same tree shapes.

Run both lists, race, vet, tidy, guided inputs, mutation controls
and the repository metadata suite on the exact release. Verify
the native jobs and required gates, then confirm the reviewed
bytes on fetched main.
