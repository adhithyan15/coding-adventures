# DB05e4c10c3g7c3f10 — Select from two mixed-version checkpoint banks

Cold selection admits either FTLC checkpoint format in either bank. The
selected candidate carries its decoded frame, authority, and predecessor
evidence through a power cycle. Match the existing two-bank order and
compare both admitted banks by one common summary.

## Go boundary

Add `ftl-checkpoint-mixed-bank-selection` with:

```go
func Select(
    area ftlmetadatacheckpointlayout.Layout,
    read ftlcheckpointbankreader.ReadPage,
) (ftlcheckpointmixedbankreader.Candidate, error)
```

Call the mixed bank reader for A and then B. A refusal returns the exact
error with a zero candidate, leaving any later bank unread. The existing
reader determines the order of reads within each bank and whether a bank
has an authority. After both are observed, call the shared bank chooser
with the presence of each candidate, its logical and physical geometry,
unsigned authority generation, and exact final mixed sequence. Return the
selected candidate as received, including predecessor generation and wear.

The caller owns exclusive access to the captured media view. The method
has no program or erase effects. Any interrupted erase is an ordinary read
refusal on this path. A follow-up versioned recovery method will admit only
an explicitly qualified incomplete lead.

## Evidence

- Publish physical candidates in both versions, both orientations, and
  both generation orders. Test equal generation, decreasing final rank,
  different geometries, only one authority, and both banks uncommitted.
- Observe the public selection after authority-prefix cuts and after the
  authority bytes reach media with lost acknowledgement. Preserve the exact
  decoded terminal record, rank and predecessor evidence of the winner.
- Exercise both competing lower callback refusals, especially an earlier
  bank error with an available younger candidate behind it. Record exact
  read order and verify the returned candidate is owned.
- Compare the method with a separate finite model of two physical banks.
  Use named controls for reversing observations and choosing before the
  second bank's admission. Run both recipes, race, vet, offline tidy,
  100,000 guided cases, affected Go targets, Linux/386 and Windows compile.
