---
category: CI & GitHub Actions
---

# Editing code/assumptions/ingot4-ids.proposed.json must run ca-assurance-report's tests by hand, because diff-based CI does not schedule them

**What went wrong.** A5 (#22658) added a thirteenth proposed id,
`tcb.hw-proof.boundary-check-correct`, to
`code/assumptions/ingot4-ids.proposed.json`. `ca-assurance-report`'s
`tests/test_hardware.rs` reads that file through `PROPOSAL_PATH` and asserted
exactly 12 ids. A5's CI was green because the build tool does not list the
proposal file among `ca-assurance-report`'s repository inputs, so the crate's
tests never ran. `main` then failed `the_proposal_is_unsigned_and_never_discharges_anything`
(`left: 13, right: 12`) on the next PR that did build the crate (W2 slice 8, #21644).

**Fix.** The test now expects 13 ids and checks the new id's bucket and floor.
Registering `code/assumptions/` as a `ca-assurance-report` repository input in
the build tool is #22678; until it lands, diff-based CI still will
not catch this.

**Do differently.** This is a specific case of
`a-drift-test-that-compares-against-files-outside-its-package-never-runs`.
Before pushing any change under `code/assumptions/`, run
`cargo test -p coding_adventures_ca_assurance_report` (or that crate's BUILD)
yourself. `git grep -l <file name>` over `code/packages` and `code/programs`
finds every test that reads the file.
