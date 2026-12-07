# Storage LevelDB WAL Point

This package resolves a snapshot across completed WAL runs in increasing log
number order. It queries each immutable `FrozenRun` and combines the visible
revision using LevelDB's sequence and value-kind priority. A newer deletion
shadows older values, a value wins over a deletion at the same sequence, and a
later log wins when both sequence and kind are equal.

`Choose(a, b)` exposes this pure winner rule for already-detached candidates.
It returns one input by value without allocating or copying its detached value
bytes; an exact log/kind tie keeps the right candidate deterministically.

```go
point, err := storageleveldbwalpoint.Lookup(recovered.Runs, userKey, snapshot)
if err != nil {
    return err
}
switch point.Point.Kind {
case storagelsmversionedmemtable.ReadValue:
    use(point.Point.Value)
case storagelsmversionedmemtable.ReadDeleted:
    // The key is deleted at point.Point.Sequence.
case storagelsmversionedmemtable.ReadMissing:
    // No run contains a visible revision.
}
```

The input run slice and user key are borrowed and must remain stable during the
call. Returned value bytes are detached. An empty run list still validates the
query's internal-key limits before returning a miss.

Run `sh BUILD` and `sh BUILD_windows` for package checks. The guided fuzz and
named mutation controls are:

```sh
go test -run=^$ -fuzz=FuzzLookupMatchesIndependentFoldModel -fuzztime=100000x -parallel=1
python3 tools/check_mutations.py
```
