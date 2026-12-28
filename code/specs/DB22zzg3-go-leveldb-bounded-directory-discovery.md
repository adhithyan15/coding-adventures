# DB22zzg3 Discover LevelDB catalogs from one bounded directory snapshot

Extend the existing Go LevelDB directory-recovery package with
`DiscoverBounded(directory fs.FS, comparatorName string, limits
storageleveldbheldversionrecovery.Limits, open
storageboundeddirectorylisting.OpenFunc, maxEntries uint64) (Discovery,
[]string, error)`. The caller supplies an `fs.FS` for CURRENT and the held
manifest, plus an opener for one owned directory stream. The caller guarantees
that both views refer to the same stable held directory during discovery. The
API must not acquire native filesystem authority or derive paths.

Recover CURRENT and its manifest before opening the listing stream. If that
recovery refuses, do not call the opener. Otherwise pass the opener and count
cap unchanged to `storageboundeddirectorylisting.Collect`. The collector owns
the stream and closes it on every path after acquisition. The count cap applies
to entries; name byte lengths remain a caller/source bound.

After successful collection, validate each detached name as one basename, then
bind live table names and select WAL names from the same sorted snapshot.
Return a detached copy of all admitted names, including names unused by either
catalog. Any collector, basename, table, or WAL refusal returns zero
`Discovery`, nil names, and the original error. Catalog construction is
atomic: a table refusal prevents WAL selection, and a WAL refusal publishes no
partial table or name result.

Keep `Directory`, `Discover`, `DiscoverWithFileNames`, and `Recover` behavior
unchanged, including their historical entry order and error precedence. Share
only the table/WAL binding operation between old and new paths. In particular,
retain inline legacy nil-entry and basename checks so legacy validation occurs
in its existing per-entry order before either catalog is called. The bounded
path validates the collector's sorted string snapshot after collection.

Tests must show recovery-before-open ordering, no open after manifest refusal,
stream close ownership on collection and later catalog errors, exact single
snapshot use for every catalog and returned name, detached name results,
count-bound behavior (without a name-byte promise), and error identity/order.
Existing APIs must retain their prior observable results. Use fixed-seed
property/fuzz coverage over a large local sample, plus named regression cases
for all failure boundaries. No capability grant changes are needed because the
new API takes narrow caller-supplied views and opener callbacks.
