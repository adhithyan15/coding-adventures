# Frozen helper-only native code observations

Source bdf6f657dd3f8be9e4e6f21702edc8ede6525269 and baseline 40bd are bound by
build-manifest.json. Source, compiler, dependencies and flags are recorded;
complete selected disassembly and symbol sizes are retained for each variant.
These observations are not timing results or a portable instruction contract.

| Symbol | Control bytes | Helper-only bytes |
| --- | ---: | ---: |
| shared scan | 3092 | 3085 (one body) |
| literal::run | 892 | 1598 (both selected paths, shared error exits) |
| workspace_bytes | 733 | 733 |

The linked .text grows by 252 bytes (2363077→2363329), versus 3644 bytes in the
separate held generic-scan experiment. Aggregate data/BSS and layout also change;
none of these sizes establishes latency or an improvement.

In this artifact, literal::run reads the Record/Omit discriminant once at entry
(0x1eb7d5) and chooses its path before the character loop. Omit calls the full
workspace model at 0x1eb7e3; Record writes entered-Bulk metadata at 0x1eb8aa and
calls the same model at 0x1eb8b3. Each selected path retains its dynamic workspace
comparison/Usage assignment, start charge and live admission. The separate
character paths preserve decode/work checks and stores. The Record path retains
the saturated scalar receipt update; the Omit path has no such update. Shared
refusal exits preserve typed errors. No workspace result is cached.

Addresses/register offsets describe only this binary, not a Rust ABI promise.
The fresh baseline benchmark, differential and focused-test executables are
byte-identical to the frozen first control. All 17 rlib object members are also
identical; only lib.rmeta differs. This is artifact identity, not cross-pair
timing equivalence. Both variants pass their public controls and exact functional
snapshot comparison. Only separately coordinated native samples can determine
tradeoffs, especially tiny/empty and Reference/reported controls.
