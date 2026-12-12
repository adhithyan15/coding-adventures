# DB03c5 — Verify complete modeled NAND block histories

Exercise the real modeled page read, page program, and block erase in
one history. Compare each observable result with a real Go DB01 block
and a separately implemented byte, marker, and wear model.
[Page sense](DB03c4a-go-nand-cell-block-page-read.md) · [Page program](DB03c4b-go-nand-cell-block-page-program.md) · [DB01](DB01b-nand-flash-go.md)

## Scope

Add the test-only Go package `nand-cell-block-history`. Use one physical
block, one byte per page, and 1–8 pages in the guided cases. Use distinct
admitted cell thresholds by word line and bit line. Choose a pass gate so
every unselected cell conducts. Compare raw page bytes under that stated
pass assumption. The existing word-line reader evidence covers cutoff
diagnostics outside this assumption.

For each operation compare the exact native error to its documented
class and compare the entire retained state with the independent model.
Observe bytes, markers, wear, and lower results after success and refusal.
For Go DB01 use its actual read, program, erase and snapshot operations.
For the modeled block call the real page adapters and real erase.
Check that each captured modeled input block still yields the prior
state after producing or refusing a successor. Keep the independent
model in simple byte, boolean, and count terms.

## Bounded histories

At two pages and each erase limit 0, 1, and 2, enumerate all histories
of length 0 through 4 over these nine operations.

| Kind | Input |
|---|---|
| Read | Page −1, 0, 1, or 2. |
| Program | Page 0 with `00`, page 0 with `ff`, page 1 with `5a`, or page 2 with `a5`. |
| Erase | The retained block. |

This yields 22,143 histories, including empty ones. Recheck each prefix
and its successor. Add longer histories with varied byte values, consumed
all-ones pages, erase then reprogram, budget exhaustion, and refused
addresses. Use independently decoded guided inputs for repeated operations.
Keep named controls that confuse consumed `ff` with a free page and drop
an erase count from observed state. Run both recipes, offline tidy,
native race/vet, 100,000 guided inputs, Linux/386 execution, and Windows
AMD64 compilation.
