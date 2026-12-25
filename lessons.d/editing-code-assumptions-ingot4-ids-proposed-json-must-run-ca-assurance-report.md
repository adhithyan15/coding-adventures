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
#22678 has since registered `code/assumptions/`, and every other file the
crate reads outside its package, as `ca-assurance-report` repository inputs in
the build tool, so diff-based CI now schedules it.

**Do differently.** This is a specific case of
`a-drift-test-that-compares-against-files-outside-its-package-never-runs`.
When a test there starts opening a new
repository file, add it to `caAssuranceExternalFileInputs` or
`caAssuranceExternalTreeInputs`. `git grep -l <file name>` over `code/packages` and `code/programs`
finds every test that reads the file.
