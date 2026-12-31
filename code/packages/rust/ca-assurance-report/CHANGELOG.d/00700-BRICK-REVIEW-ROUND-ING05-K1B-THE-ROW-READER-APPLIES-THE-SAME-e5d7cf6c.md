- **Brick review round (ING05 K1b).** The row reader applies the same value grammar per head field as
  `hw-proof`'s (ids, digests, numbers, `domain`, `iface` shape, `collapsed`, `control`, the exact
  labels, at most 256 cites) and the `chip`, `budget` and `enum-bits` lines; the damage corpus now
  covers every word of five whole rows. A chip receipt may not hold a `gate/brick/` row; brick ids have
  at most 16 non-empty segments; `brick-cite` lines are strictly ascending; one brick key may not be
  claimed in two pinned receipts; `claim-sha` is over `brick-claim-sha 1`, the kind and the rows; a
  step row must cite every invariant base; a citation's `relies` must be closed under row cites. One negative test per refusal of `cross_check`, each
  confirmed to fail when its check is removed. Formatting-only churn in files this slice does not
  change was reverted.
