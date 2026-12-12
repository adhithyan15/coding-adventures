# DB-E170 — Publish Go B+ catalog lookup and captured path admission

Release the read-only lookup from the persisted catalog, its detached
root-to-leaf capture and the validator for a captured update path.
These packages provide a common entry point for future insertion and
deletion planners.
[Lookup](DB13c5b-go-bplus-catalog-lookup.md) · [Catalog capture](DB13c7b3-go-bplus-catalog-path.md) · [Path admission](DB13c7c1-go-bplus-path-admission.md)

Carry the lookup implementation from `928799cc17f`, the capture
extension from `30e3f4ec84e`, and the path admission package from
`2ae60959064`. Introduce each contract before its implementation.

Confirm that root lookup follows the persisted catalog and retains
vacancy, page-zero, alias and refusal behavior. Compare the exact
captured bytes and chosen physical reads on a stable device, including
real memory and HDD restart. Check that each captured parent names the
next page, all tracked page IDs are distinct, and every key lies
within the intersection of the selected child ranges.

Validate the exact Go closure on the release base. Run both command
lists, race, vet, tidy, guided tests, clean mutation controls and the
repository metadata suite. Verify selected native jobs and both
required gates, then compare every reviewed path on fetched main
after merge.
