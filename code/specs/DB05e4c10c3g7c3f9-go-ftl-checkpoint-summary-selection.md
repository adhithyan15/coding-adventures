# DB05e4c10c3g7c3f9 — Compare the summaries of two admitted banks

Share the existing bank-ordering rules across checkpoint versions.
An already admitted snapshot supplies its geometry, generation and
final mixed sequence. The chooser uses those common fields.

## Native boundary

Extend Go `ftl-checkpoint-bank-selection`.

```go
type Summary struct {
    LogicalPages  int64
    PhysicalPages int64
    Generation    uint64
    MixedSequence uint64
}

func Choose(a Summary, hasA bool, b Summary, hasB bool) (ftlmetadatacheckpointlayout.Bank, error)
```

Use the same existing error identities and order. With neither bank
present return `ErrNoAuthority`. With exactly one bank present return
it. With both present check matching geometry, distinct generations,
and that the newer bank's mixed sequence is at least the older bank's.
Choose the greater unsigned generation. Return the zero bank with the
first exact refusal.

Use the shared comparison in the two existing bank selectors. Keep
their read order, typed admissions, and versioned incomplete-lead
qualification unchanged. The caller supplies each admitted summary.
This operation performs no media reads.

## Evidence

Replay both existing selection suites. Compare the shared ordering
with an independent finite model covering presence, geometry,
unsigned high and adjacent generations, equal ranks, and decreasing
ranks. Check exact refusal precedence with combined defects. Preserve
one explicit controlled witness for picking an older generation and
one for weakening the mixed sequence check. Run both recipes, tidy,
race, vet, guided inputs, affected consumers, Linux/386 and Windows
AMD64 compilation.
