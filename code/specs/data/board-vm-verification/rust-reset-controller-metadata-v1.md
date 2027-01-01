# RESET controller metadata projection and file identities

## Status and scope

This specification defines a pure metadata boundary used by the canonical Rust client RESET negative-control controller. It validates committed file identities and the current selected-manifest projection. It does not change supervision, decide whether a compiled control passed, or establish that production code reached a checked path.

The consumer is `selected_manifest_projection()` in `code/scripts/board_vm_client_reset_controls.py`. It serializes its current result into the existing `canonical_selected_projection` and `canonical_selected_projection_sha256` receipt fields. Those keys and the sorted-JSON SHA-256 algorithm remain unchanged.

## File identity record

A file identity has exactly these keys:

- `path`: canonical repository-relative POSIX path without an absolute prefix, empty component, `.` or `..` component.
- `mode`: Git regular blob mode `100644` or `100755`.
- `git_blob_oid`: lowercase 40-character SHA-1 Git blob identifier.
- `sha256`: lowercase 64-character SHA-256 of the bytes.
- `bytes`: nonnegative integer byte count, measured after UTF-8 encoding for text.

For content `B`, the Git object ID is SHA-1 of `b"blob " + ascii(decimal(len(B))) + b"\0" + B`. Verification binds path, mode, byte length, SHA-256, and Git blob ID to the expected committed bytes.

## Historical projection replay

The literal fixture retains the full 10-package/25-edge projection from the pre-pilot canonical RESET receipt, including its historical Cargo workspace, lockfile, and config digests. Its recorded projection SHA-256 is `b4ff22cc07b62488bdf71a7b06ae399ad6b37b62cd7ff6e29333dab6550f3d80`. Tests replay that exact object through the closed schema and independently pin the sorted-JSON digest. This is a historical compatibility fixture; it is not an expectation that future workspace authorities keep the same hash.

## Live projection validation

The live consumer reads the current committed Rust workspace manifest, lockfile, Cargo config, root client manifest, and the fixed selected local package closure. Live tests independently read those committed files and derive their SHA-256 values, package identities, and 28 dependency edges from TOML. They compare the entire current projection and its sorted-JSON digest with that independently derived result. The selected 11 package names and versions are the bounded RESET closure. The eleventh is `board-vm-link-faults`, the test-only fake byte links of the transport-faults work: a dev-dependency of the client and of loopback, never a normal or build dependency. The frozen historical replay keeps its own ten packages and says so when it calls the validator; manifest, workspace, lockfile, config, and edge values come from current authorities. This prevents unrelated lockfile edits from turning the historical replay fixture into a brittle live oracle.

The public projection retains exactly these top-level keys: `root_package`, `root_version`, `resolver`, `workspace_manifest_sha256`, `lockfile_sha256`, `cargo_config_path`, `cargo_config_sha256`, `packages`, and `edges`. Package rows retain exactly `name`, `version`, `manifest_sha256`, and `features`; edges retain exactly `from`, `to`, `kind`, `target`, `alias`, `version_requirement`, `features`, `default_features`, and `optional`. Packages and edges have their established sort order. The current RESET policy admits only featureless, nonoptional path dependencies with default features and no target selector. Duplicate edges are rejected, including a duplicate inserted adjacent to an equal row so ordering validation alone cannot reject it.

## Import binding and interpreted source controls

Under Python isolated mode, each helper load reads the exact helper blob at the pinned source revision, compares it with the sibling file bytes, and executes only matching bytes. A valid current Git revision with a simulated `git show` response that differs from the current sibling bytes must be rejected with the exact source/blob mismatch diagnostic; an invalid/missing revision is not an adequate substitute for this mismatch case.

Four separate interpreted-Python source controls use fresh private Git copies of the final source. Each copy carries one exact helper mutation, a valid commit at `HEAD`, and the unchanged verified-loader path: file-identity postimage equality, expected package-manifest digest comparison, sorted-key projection serialization, or duplicate-edge uniqueness. Each matching named test must fail once with its specific oracle assertion and the Python child must return the expected unittest failure status. The serializer control exercises the controller's receipt-formation function and checks the resulting receipt digest against an independent literal algorithm at a named assertion. These are Python source-level sensitivity checks, not compiled Rust controls or evidence that a production runtime path is active.

## Verification and coverage record

The validation phase records exact executable-line counts for the metadata helper and controller module from Python line events and the interpreter's executable-line map, and identifies `selected_manifest_projection()` and the receipt-formation function as direct consumers. Each executable line is listed as hit or unhit; module maps remain separate, with no pooled percentage. The final source is checked with twelve metadata tests, nineteen existing controller tests, the canonical 24 Rust client tests, and two compiled RESET controls. Four Python source controls and two compiled RESET controls are reported separately.

Tests run with `/usr/bin/python3 -I -B`. The supervisor pins its source, Python/Git/Rust tools, selected workspace authorities, captures and resource limits; it does not install tools or access the network. The metadata tests and source controls establish projection/identity consistency and the sensitivity of their Python oracles. The Rust controls separately exercise their existing compiled RESET guards.
