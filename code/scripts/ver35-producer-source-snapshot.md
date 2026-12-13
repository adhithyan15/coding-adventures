# A fixed source snapshot retains bytes for a later build

`ver35_producer_source_snapshot.snapshot_producer_sources(*, expected_sha256)`
is a Linux host application boundary over one fixed repository source root.
Only an external manifest digest enters. There is no public directory, backend,
profile, command or report override. The default source directory may remain
absent until native source authorship; this infrastructure supplies no producer.

Exactly `manifest.json`, `main.rs`, `statements.rs` are admitted. The root walk
and all leaf pins reuse the shared no-follow/O_PATH/type/link guards; readable
opens use only the exact pinned inode through trusted fixed `/proc/self/fd`.
All three leaf pins precede reads. Physical inode aliases refuse independently
of link counts. Directory enumeration stops immediately on unknown/duplicate
entries instead of materializing an unbounded list or following DirEntry links.

Retain bounded immutable bytes, repeat directory/root checks, re-pin each fixed
leaf and compare its original stamp, then reopen the fixed root through the
no-follow walk and compare its original identity. Feed only those retained bytes
to the unchanged pure bundle receiver and separate pin. Reader and pin final
stamp checks remain active while the result is returned: a late refusal closes
everything and prevents the snapshot from escaping. Future builders must stage
these retained bytes, never reread source paths.

Frozen snapshot descriptions retain source-set/member identities and all pure
unknowns, adding only `observed-fixed-roles-matched` physical data. Host/procfs
control, immutable staging, unseen ABA and atomic multi-file snapshots remain
explicit assumptions/limits. Matching bytes or observed layout never establish
compiler read completeness, source semantics, build origin, effects or release
eligibility. Errors/descriptions omit private paths, source text and descriptors.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_producer_source_snapshot.py

Tests cover complete inert positives/retention, pin-before-read, exact pure
re-admission, actual link/FIFO/missing/extra/budget refusals, bounded enumeration,
physical aliases under an incomplete link-count premise, byte-identical swaps,
independent root/leaf reopens, changed stamps, failures and final-admission
changes with descriptor closure. No actual producer source/build/native coverage
is claimed. See [VER35cv](../specs/VER35cv-producer-source-snapshot.md),
#21348/#21331/#21349 and #21161/#21184. No package execution, registry/key/account
operation, release qualification or F13 availability follows.

The separately authored [bundled builds](ver35-bundled-driver-build.md) consume
this snapshot; they retain distinct source-set/build/measurement identities.
