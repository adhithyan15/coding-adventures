# DB05e3b1 — Apply one mapping record to temporary replay ownership

Combine the durable sequence cursor with an immutable logical owner set
for the same geometry as the admitted page map. Each live entry carries
the logical and physical addresses, the publication sequence, and the
block's completed erase count recorded at publication. Keep this state
separate from raw page availability. [Recovery gates](DB05e3b-ftl-replay-ownership-boundary.md) · [Sequence cursor](DB05e3a-ftl-replay-sequence.md)

Expose an empty constructor for installed logical and physical page
counts, a value-returning operation for one record, and a read-only
owner query. A fresh state begins with an empty cursor and no owners.
Validate geometry with the same signed bounds as `ftl-page-map`.
Owner observations return scalar copies. Any snapshot of all owners
must be detached and use ascending logical address order.

For each operation, qualify the state and use the admitted sequence
cursor. Forward its typed error or exact-duplicate outcome. An exact
duplicate preserves both the cursor and owner state. For a new record,
check that its logical address and physical ordinal are within the
installed geometry, in that order. Compare the record's prior
publication sequence to the current owner, using zero for an unowned
logical address.

| Record | Semantic checks | Successor |
| --- | --- | --- |
| `Publish` | The prior sequence matches, and the target physical page has no current owner. The prior publication of the same logical page also counts as an owner. | Replace the prior entry with the new sequence, coordinates and generation. |
| `Lose` | The prior sequence, current physical address and recorded erase generation all match the selected owner. | Remove only that logical entry. |

Report distinct typed refusals for incompatible history and an occupied
publication target. Every refusal returns the original state and zero
outcome so the next correctly repaired record can use the same rank.
Publish the cursor successor together with the owner successor.
Remember the erase generation from the admitted record. A separate
step checks the terminal media for all remaining owners, including
proof of the reclaimed historical-page case.

Test state replay with independent exact observations. Cover first
publication, repeated exact records, replacement, loss, physical reuse
after a previous owner is gone, conflicting current owners, invalid
positive coordinates, a skipped rank and simultaneous refusals. Check
the exact retained state's cursor and owners after failure, detached
snapshots, and separate terminal validation. Run bounded and seeded
histories, fixed coverage-guided fuzz, clean-controlled mutations,
both command lists, race, vet and architecture checks.

## Go verification

The independent replay matched 1,034,171 decisions, including 21,156
accepted records, 8,895 exact retries, and 1,004,120 typed refusals.
It checked 88 constructor inputs and 1,830,742 detached snapshot
observations. The runtime SHA-256 is
`fb1f2ef42d1fbe7c68f08386535848b48214b5c4d9f12117499413e77a4a0985`.

Both command lists passed on Linux at 95.2% statement coverage. Race
and vet passed. Guided histories completed 100,000 inputs, and the
four mutations failed their designated assertions after the clean
control passed. Linux/386 ran in QEMU and the Windows/amd64 test
binary compiled. Native Windows execution remains pending.

The emitted recipe passed from a clean path with spaces. The package
adds the mapping codec, sequence cursor and page map as its only
repository dependencies. All 5,975 prior package records and 5,974
Linux recipes matched the earlier export.
