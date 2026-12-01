# DB05e4c8 — Measure the complete suffix of a NAND checkpoint bank

Mount knows the exact checkpoint width from its admitted authority.
Use the bank layout to count every following log slot before replay
reads any of them. The current reservation already defines their
physical order.
[Bank layout](DB05e4c1-go-ftl-checkpoint-bank-capacity.md) · [Bank selection](DB05e4c7-go-ftl-select-checkpoint-bank.md)

Extend Go `ftl-metadata-checkpoint-layout`.

```go
func (layout Layout) SuffixCapacity(bank Bank, frameBytes int64) (int64, error)
```

Check the layout, bank and frame width in the same order as Reserve.
Take the ceiling of frame bytes divided by payload width and add
one authority page. If those slots exceed bank capacity, return
zero and the existing insufficient-space error. Otherwise subtract
them from the bank capacity and return the count. A bank with room
for exactly the checkpoint and authority has zero suffix capacity.

Share the bank, frame-width and capacity rules with Reserve. Preserve
Reserve's existing negative suffix refusal after frame-width admission
and before the capacity decision. The count has no allocation
side effects. Passing it into Reserve yields every coordinate from
the authority's successor through the last page of that bank.

Enumerate small disjoint block partitions, exact-fit banks and both
integer limits. Verify count and coordinates against a separate model,
including interleaved bank blocks and the maximum FTLC width. Check
that requesting one more slot fails and that existing Reserve
errors and detached outputs retain their behavior. Run both build
lists, race, vet, tidy, 386, guided inputs and clean controls for
omitting the authority slot and counting the other bank's pages.
