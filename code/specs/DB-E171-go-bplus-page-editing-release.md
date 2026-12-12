# DB-E171 — Publish Go B+ page edits and splits

Release single-key leaf edits, byte-balanced leaf splits and internal
separator insertion and splits. These are pure transformations over
decoded records and fixed-width page images. Later propagation commits
their results through the WAL.
[Leaf upsert](DB13c1-go-bplus-leaf-upsert.md) · [Leaf split](DB13c2-go-bplus-leaf-split.md) · [Parent insertion](DB13c3-go-bplus-internal-insert.md) · [Leaf plan](DB13c4-go-bplus-leaf-upsert-plan.md) · [Parent split](DB13c7a-go-bplus-internal-split.md)

Carry the verified runtime and tests through `bf15e437ad6`,
`ab7ce7c480a`, `aee27f70212`, `4690916d749` and `bf706b7da35`.
Use the current version-one manifests with each new package. Each
contract precedes the code that implements it.

Check sorted record edits, byte-fit splits, exact promotion,
leaf-link preservation and ownership, parent child order and
tie resolution. Include a replacement that grows beyond a page,
an unused invalid split ID on a fitting edit, and cases that
preserve the first typed refusal.

Run the exact release closure through both command lists, race,
vet, tidy, guided inputs, mutation controls and repository metadata.
Confirm the selected native jobs and both required gates, then
compare every reviewed path against fetched main after merge.
