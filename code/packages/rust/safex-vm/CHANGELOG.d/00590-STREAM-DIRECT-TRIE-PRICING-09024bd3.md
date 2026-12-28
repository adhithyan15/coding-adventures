# Stream direct-literal trie prices

- Count immediate literal words and UTF-8 bytes through a borrowed iterator
  during original validation, without building temporary words/other-arm
  vectors just to price a trie.
- Preserve conservative duplicate-word fees, opaque arms, checked overflow,
  malformed-IR priority and exact compile-budget edges. Actual lowering,
  matching, runtime budgets and receipts retain their existing paths.
- Add finite legacy-model comparisons, wrong-price witnesses and resource-edge
  controls. Functional qualification and affected current-main checks are recorded in
  `STREAM-TRIE-PRICE-QUALIFICATION.md`, including the uncovered defensive
  overflow return and unresolved baseline analysis. Allocation removal alone
  makes no latency or broad engine-parity claim.

- Integrate the merged deferred-peek main while retaining both README additions.
  Fresh affected checks cover the combined source; original full-BUILD and
  coverage observations retain their separate bindings and analysis gaps.
