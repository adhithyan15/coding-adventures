---
category: Rust
---

# Locate the current item boundaries before moving an inline Rust test module

A local source-move script assumed the next item was an implementation block.
The test module was actually after that block, so the script stopped before
writing anything. Inspect both boundaries in the current source and use a
verified unique following item. Check the resulting diff and formatting; do
not infer item order from where a prior generic patch was intended to land.
