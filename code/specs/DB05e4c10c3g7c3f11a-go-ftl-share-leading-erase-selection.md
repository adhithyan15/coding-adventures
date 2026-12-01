# DB05e4c10c3g7c3f11a — Share the leading-erase selection rule

A committed successor can qualify selection past an interrupted erase of
the other bank's leading block. Share the existing typed selection procedure
so that a subsequent mixed-version selector uses the same media order and
the same narrowly scoped preliminary evidence.

## Go boundary

Extend `ftl-checkpoint-bank-selection` with a typed helper for an admitted
candidate and its pure summary projection:

```go
type VersionedSummary struct {
    Summary
    PredecessorGeneration uint64
    PredecessorLeadErases uint64
}

func SelectWithLeadingErase[T any](
    area ftlmetadatacheckpointlayout.Layout,
    read ftlcheckpointbankreader.ReadPage,
    observe ObserveLeadErase,
    readCandidate func(ftlmetadatacheckpointlayout.Layout, ftlmetadatacheckpointlayout.Bank, ftlcheckpointbankreader.ReadPage) (T, bool, error),
    summarize func(T) VersionedSummary,
) (T, error)
```

Supply the existing `ReadVersioned` and typed authority/geometry fields
from `SelectVersioned`. The loader owns the exact bank-level decoder and
uses the provided physical callback. The projection is pure and is called
only on admitted candidates. If either adapter is nil, return a dedicated
`ErrNilVersionedAdapter` before media access. Preserve the loader's observed
layout and nil-reader refusal precedence on the existing entry point.

Read A first. A hard refusal returns immediately. Defer only if the final
bank refusal and the first physical read are both the exact incomplete
erase sentinel, and an observer is available. The current A-first policy
retains A's original refusal when a deferred A is followed by a B refusal.
If one bank succeeds, it can stand in for the other bank's eligible cut
only when it has a nonzero adjacent predecessor generation. Observe the
first physical slot from the refused bank once. The observed erase must
be incomplete with exactly the stored predecessor wear. An observer
refusal, mismatched wear, missing predecessor and an uncommitted candidate
preserve the original read refusal. When both banks are ordinarily
readable, use the shared `Choose` rule and preserve the returned candidate
intact. Refusals return its type's zero value.

The caller supplies one exclusive, stable media capture. This is a selection
procedure. A later cold recovery contract uses the committed erase intent
and captured block roles to authorize any write or erase.

## Evidence

- Keep every existing `SelectVersioned` test and exact lower error identity.
  Compare old and shared code over bounded fault combinations and exact
  physical read/observe traces. Include nil callbacks and competing
  refusals at the first physical fragment, later fragment, and authority.
- Exercise callbacks independently with unsigned generation extremes,
  missing candidate evidence, predecessor adjacency, exact nonzero wear,
  and failures returned by the observation read.
- Use named controls for deferring a later-slot refusal, weakening the
  predecessor predicate, sidestepping the observed wear, and reordering
  inputs. Run both recipes, race, vet, tidy, guided inputs, affected Go
  suites, Linux/386 and Windows compilation.
