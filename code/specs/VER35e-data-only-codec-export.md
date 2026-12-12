# VER35e — Data-only codec export correspondence

**Parent policy:** [VER35b](VER35b-wasm-leb128-export.md), introduced in
[metadata PR #21246](https://github.com/adhithyan15/coding-adventures/pull/21246).
**Work items:** [#21183](https://github.com/adhithyan15/coding-adventures/issues/21183),
[#21172](https://github.com/adhithyan15/coding-adventures/issues/21172).

## Boundary

Add a pure Python checker for the closed `wasm-leb128` Cargo export profile.
Its inputs are already bounded, independently inspected archive members and
an immutable byte mapping of selected files from an independently admitted
source revision, plus the trusted expected revision/version. It opens no
files, launches no commands, imports no candidate modules and invokes no
package manager. Candidate manifests and reports are data only.

The caller owns source admission and snapshot authenticity. Comparing an
archive with a candidate-supplied copy is not independent source admission.
This helper establishes only correspondence for this export profile; it
neither reproduces compressed Cargo archive bytes nor qualifies source safety,
evidence truth, public API completeness or registry upload. Do not wire it to
F13 yet. The floor remains unavailable.

## Closed profile

Require exactly the thirteen selected files in VER35b, including ASSURANCE.md.
Require all selected payload bytes unchanged; Cargo.toml.orig must equal the
source Cargo.toml. The normalized Cargo.toml and generated Cargo.lock/VCS data
are checked independently as bounded TOML/JSON, with unknown fields refused.
Thus the archive contains exactly sixteen regular file payloads. The existing
VER35c reader owns archive paths, types, framing and compressed identity.

The source manifest admits only the current package metadata, explicit include
list, empty dependencies, three exact validation-only path dev-dependencies
and two exact validation test targets. The installed manifest admits only
the corresponding name/version/edition/description/license/repository/include,
README.md, build=false, all automatic targets disabled, one lib at src/lib.rs
named wasm_leb128, and empty dependency tables. No features, hooks, workspace
inheritance, extra targets/configuration or dependencies are admitted.

Require Cargo.lock format 4 with exactly this package and no dependencies.
Require VCS data to name the trusted expected full lowercase commit and exact
monorepo package path, with no dirty/unknown fields. Validate the expected
version as canonical SemVer. Reject duplicate JSON keys, malformed metadata,
non-byte payloads and oversized metadata before parsing. JSON/TOML booleans
must not stand in for numeric fields. Bound the complete input mappings to
their fixed member counts and the reader's existing per-file/total limits.

## Acceptance and remaining isolation

Use harmless fixtures to mutate selected source bytes, omitted/extra files,
original and normalized manifests, hooks, dependencies, targets, lock and VCS
identity. Verify no subprocess or host operation is needed for correspondence.
Exercise real Cargo diagnostic data: an export lacking ASSURANCE.md
must be refused. Synthetic complete data may exercise success without
asserting truthful assurance or publication eligibility.

This is the first bounded building block for #21183. The workflow still needs
separate candidate preparation, immutable handoff, trusted source admission
and a publisher that transfers the exact approved archive without executing
candidate configuration with publication identity. #21189 separately owns
first-instruction runtime isolation. Neither issue is closed by this helper.
