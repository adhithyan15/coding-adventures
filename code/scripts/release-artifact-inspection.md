# Release artifact inspection

`release_gate.py` uses the
[VER35c profile](../specs/VER35c-artifact-inspection.md) to inspect `.crate` and
`.tgz` inputs without extracting or executing their members. The gate supplies
the expected archive root from the package metadata it is checking. A different
root, unsafe/duplicate path, special entry or unsupported extension blocks the
artifact check.

`inspect_artifact` returns member bytes and the compressed SHA-256/length from
the same opened file. The gate records those identities in its artifact object;
it does not reopen the path to hash potentially different bytes.
`artifact_members` remains a convenience wrapper, using the crate filename stem
or npm's `package` root. The gate uses the complete inspection result.

Compressed, expanded, payload, header, extension, path-index and read-operation
budgets are independent. The reader checks both tar zero-block termination and
the gzip checksum, including buffered/trailing input. Standard bounded PAX and
GNU long names are supported under the profile; conflicting, duplicate,
orphaned or unqualified attributes are refused. A lexical POSIX path check is
not qualification of Windows/macOS filesystem aliases.

The initial host reader requires POSIX descriptor-relative no-follow opens
through every ancestor, a regular single-link file and stable descriptor
metadata. Unsupported safe opens fail explicitly. The caller must own/seal its
staging snapshot; the reader does not create an atomic snapshot or defend
against a compromised host. Publication must still recheck approved bytes.

These checks do not authenticate reports, establish source/artifact
correspondence or authorize publication. Existing report/ASSURANCE/license,
normalized-manifest, review, tier and hardware-signature checks remain in force.
The stronger VER35 capability baseline still needs independent evidence checks.

Run from the repository root:

```sh
python3 -m unittest discover -s code/scripts/tests -p test_release_artifact_inspection.py
python3 -m unittest discover -s code/scripts/tests -p test_release_gate.py
ruff check code/scripts/release_gate.py code/scripts/tests/test_release_gate.py \
  code/scripts/tests/test_release_artifact_inspection.py
```

The archive regression suite is also registered through a portfolio-check shard.

[VER35ev](../specs/VER35ev-original-archive-budget-controls.md) replaces four
legacy parser/identity spies or lowered-limit sites with direct original-byte
controls. The separate `test_release_archive_budgets.py` registered suite uses
real per-member8MiB, total64MiB, expansion128MiB, header20000, PAX/path/index and
read-operation100000 policies; each refusal names its intended stage. Large
expanded fixtures are built in owned compressed chunks and no archive member
is extracted or executed. Metadata tests bracket the actual16MiB index ceiling;
a PAX body at64KiB reaches its tighter schema refusal rather than pretending
to be a valid maximum document. Compressed oversized sparse input and direct
budget helpers have explicitly narrower premises than whole-archive acceptance.

These local fixtures explicitly stage temporary `.crate` files; they are not
pure core or native/SDK tests. The existing suite's three host facility/fdopen/
fstat fault methods retain their separately tracked legacy patches. Only its
existing allowance row shrinks7->3; no global enforcement/allowance changes or
runtime-isolation/source/effect/origin/release qualification follow. Production
parser, pinned reader, all limits and public behavior are unchanged.

[VER35ew](../specs/VER35ew-owned-archive-input-seams.md) is a DESIGN-ONLY
follow-up for the remaining three host fault controls: explicit owned pinned
input leases, borrowed read/metadata views and private wrapper construction. It
changes no production API/limit/policy or supported host and supplies no new
backend. Preserve pin-before-readable-open, exact descriptor identity, owner
cleanup and trusted procfs/staging assumptions. CAS02 storage profiles do not
replace the stricter input pin. Actual interface/lifecycle/error contracts and
meaningful owned failures must be committed/reviewed before implementation;
generated Python host-interface enforcement remains an explicit migration gap.

[VER35ex](../specs/VER35ex-owned-archive-input-contract.md) implements the
owned composition for #22113. Public inspection still selects the same pinned
native input adapter; callers receive no new backend option. The existing
parser body moves mechanically behind a borrowed read/snapshot port. All fixed
limits/path/PAX/budget helpers and pinned input code remain unchanged, with
original parser/cleanup AST correspondence checked separately. Native FileIO
and fstat stay in the application adapter. The legacy borrowed BinaryIO view
retains its descriptor lifetime and closefd=False behavior.

The three remaining archive-test patches are replaced with owned unavailable
lease, wrapper-failure and metadata-mutation controls, plus real harmless owned
descriptor cleanup and file-mutation observations. The archive allowance row is
deleted only after the scoped scanner observes zero sites; unrelated policy and
legacy pinned-input patch suites stay unchanged. New read/view-exit/owner-exit/
interrupt controls refuse usable output on failure. Fake metadata is a branch
control, never evidence of a kernel event or race freedom.

The manual read/metadata bridge is an explicit Python generation gap. Injected
reads can carry file authority/effects from the selected adapter; this is not
a pure-compute or sandbox qualification. No source/effect/origin/consumer/F8/
F13/release claim, wider resource grant, source SDK or registry action follows.
Run `test_release_archive_owned_inputs.py`, the original archive suite and
`test_release_archive_budgets.py` for these owned local fixture controls.
