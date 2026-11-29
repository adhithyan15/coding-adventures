# DB05d1 — Classify the remaining NAND erase budget

Expose the remaining budget of each physical erase block to future
allocation and wear-leveling policies. Use the completed-erase count
as the observable accounting unit. DB04d increments it at full media
completion, including a completion without acknowledgement. A partial
erase preserves the count and leaves work to resume.

## Pure assessment

Implement `code/packages/go/ftl-erase-budget` using the standard library.
The input has one state per physical block in ascending block order.
Admit one through 128 entries. Both the ceiling and completed counts
are exact unsigned integers through `9007199254740991`.
The zero ceiling is a valid budget.

```go
type State struct {
    CompletedErases uint64
    IncompleteErase bool
}

type Eligibility uint8

const (
    Ready Eligibility = iota
    ResumeOnly
    Exhausted
)

type Assessment struct {
    CompletedErases uint64
    RemainingErases uint64
    IncompleteErase bool
    Eligibility     Eligibility
}

func Assess(blocks []State, ceiling uint64) ([]Assessment, error)
```

Validate the number of blocks first, the ceiling next, and then the
completed counts in block order. A completed count above the ceiling
is invalid. Use `ErrBlockCount`, `ErrCeiling` and `ErrCompletedCount`.
A refusal returns a nil slice and preserves the caller's input.

Every admitted result reports `ceiling - completed`. At zero
remaining erases, the eligibility is `Exhausted` regardless of the
incomplete marker. An incomplete block with remaining budget is
`ResumeOnly`. A complete block with remaining budget is `Ready`.
Report the marker independently from eligibility. Preserve the order
and return a new result slice.

The assessment concerns erasure. Reads of valid live pages follow
their existing media and mapping guarantees. The next wear slice
sets explicit retirement and allocation transitions.

## Composition and evidence

Use the admitted DB04d block erase model and DB05c3b2 controller at
`e733d2dbb5fd` in tests. Compare the physical counts, incomplete
markers and eligibility after before-accept, prefix, after-media and
acknowledged cuts. Verify an incomplete block with available budget can
complete exactly once on retry. Fill and erase two blocks independently
and confirm live reads and predecessor state through the same trace.

- Exhaust small count/ceiling combinations and marker vectors
  against a separate exact-integer oracle. Verify zero budget, the
  final permitted erase, independent blocks, maximum geometry,
  constructor refusals and result ownership.
- Use `ftl-erase-budget.json` with schema
  `coding-adventures.database-media.ftl-erase-budget.v1`.
  Enforce exact decoded keys, token kinds and portable counter bounds.
  Validate model declarations before replaying the candidate.
- Run native coverage, race/vet, 45,000 fixture and 110,000 bounded
  state inputs, Linux/386 emulation and Windows/amd64 compilation.
  Demonstrate clean controls and named witnesses for off-by-one
  exhaustion, ignoring the incomplete flag and reading a neighbor's
  completed count. Queue the exact fixture route after review.
