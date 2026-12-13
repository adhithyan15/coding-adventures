### VER35bu distinct LLVM function and file line metrics

- Preserve the original strict same-count receiver and add a separately named pinned LLVM file-line profile with explicit function-group aggregate and unique-file metrics.
- Correct the first actual detail run assumption using pinned LLVM source: function summaries sum groups while DA records merge file segments; preserve failed evidence and keep independent mapping completeness/reconciliation open under #21303.
- Keep exact raw normalized-summary correspondence, all source/order/type/budget/runtime/cleanup guards and no qualification upgrade; add overlap/shared-guard regressions and update docs.
