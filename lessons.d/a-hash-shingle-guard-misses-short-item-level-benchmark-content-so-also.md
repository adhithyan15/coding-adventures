---
category: Testing & coverage
---

# A hash-shingle guard misses short item-level benchmark content, so also flag item IDs in benchmark data directories

The benchmark content guard matched hashed 8-word windows of item text, so it
passed a findings file that listed item IDs next to gold values, per-item
result grids keyed by item ID, and tables of model answers per named item.
None of those contain eight words of an item, yet each identifies and leaks
exactly what the benchmark owners ask to keep out of training corpora.

Do instead: treat item references as item-level content. Reference items by
letter or a one-way hash, record only counts and rates, and keep a path-scoped
check for ID-shaped strings in benchmark data directories (see
`ITEM_ID_REFS` in `code/scripts/benchmark_content_guard.py`, exemptions only via
`benchmark_guard_allowlist.txt`, never an in-file marker). A text-similarity guard is necessary but not
sufficient: also review for short, high-signal leakage (IDs, gold values,
per-item descriptions), and give the guard a sabotage test with a planted ID.

A path-less "flag every 24-hex string" rule failed CI on about 80 legitimate files (nonces, Xcode object IDs). Scope ID checks by directory, or by a same-line item word elsewhere, and test the guard on the full tree, not a sparse checkout.
