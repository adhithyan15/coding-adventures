---
category: Rust
---

# A comment edit in a file that a proof receipt hashes with include_str! changes the receipt

During the ING05 K2 crate split, a doc-comment path in `ingot4-proofs/src/stack_spec.rs`
(`datapath::mux_tree` to `hnl_bricks_comb::mux_tree`) was updated along with the imports. That file is
hashed whole with `include_str!` into the `spec` field of the stack receipts, so `ingot4-proofs check`
failed with "the receipts are stale: line 16 differs" even though every netlist and module hash was
unchanged. The fix was to revert the comment edit.

Next time: in a slice that must change no receipt, do not touch any `*_spec.rs` / `stack_inv.rs` file that
`ingot4-proofs/src/lib.rs` hashes with `include_str!`, not even comments. A stale comment there is the price
of a hash-identical slice. Regenerate the receipts to a scratch path (`gen --receipt <tmp>`) and diff to see
which field moved.
