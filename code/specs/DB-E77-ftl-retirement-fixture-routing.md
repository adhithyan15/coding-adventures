# DB-E77 — Route the permanent allocation ledger vector

Use the verified DB05d2a Go ledger at `aae49579bfb`. Its shared
`code/specs/fixtures/database-media-v1/ftl-allocation-retirement.json`
has SHA-256
`a1643b2a5ebb15bd27b8e900606b653b59e99a932ebe9be7abe8d49eb7c3012d`.
The runtime SHA-256 is
`0b1a7f4191c227c3c446081a6b2722271ce5957eee319766e7f4ad387c87ad1e`.

Register one exact boundary named
`repository-database-media-ftl-allocation-retirement-fixture-inputs`
with sole reader `code/packages/go/ftl-allocation-retirement`.
Register the sole file as `cross_package_exact` under the existing
repository boundary owner. Route direct selection, fallback hashing
and Kiln to that same file. Add change and deletion witnesses, exact
language filtering, discovery and adjacent-path isolation.

The ledger's composition test also opens the admitted DB04c2
`code/specs/fixtures/database-media-v1/nand-factory-bad-blocks.json`
vector (SHA-256
`a08ecc4cafe6f1d2c9a9badccaacd1907a0acaa4d78232a906b57701455f678d`).
Add the ledger root to the existing exact factory-bad vector rule
and describe both readers. The factory vector selects both packages
and enters both direct hashes and Kiln inputs. The retirement vector
selects the ledger alone. An edit or deletion of either applicable
file selects the ledger once.

Use the module's declared Go dependency edges for changes in factory,
page-map and erase-budget source. The erase-budget vector remains
a direct input of its own reader. Verify both direct files on the
actual exported ledger graph entry and preserve isolation from the
erase-budget vector and nearby paths.

Regenerate the canonical projections, framed pins and census on the
cumulative route base. Run the native ledger, Go and vet, C#, Swift,
Python, synchronization and corpus checks. Compare the exact native
runtime and fixture with their reviewed revision.

The E83 integration includes the subsequent admitted block-fence
observation at `327377af6b8`. Its ledger runtime SHA-256 is
`f4eeee6a2120793087f8eea615e0f21a206a0151a2e6fc29e6129d54eab71360`.
The retirement and factory fixture digests above still apply.
