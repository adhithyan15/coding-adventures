### Verified against fontTools

Our parser reading our own subset would share any misunderstanding with the
writer. `tests/fonttools_oracle.rs` hands the bytes to fontTools and asks
whether the retained glyphs still have the same outlines at the same ids,
including Tamil and Japanese — the scripts that force embedding in the first
place, so a subsetter checked only on Latin would be checked on the easy half.

Mutation-checked: dropping the composite closure makes fontTools report a
composite with 17 points where the original has 31.
