# ftl-metadata-append-prefix (Go)

This pure transition admits one decoded NAND metadata slot into an append-only
checkpoint-bank prefix. Erased and spent pages preserve the physical scan
boundary, while committed mapping and erase-intent frames advance the shared
mixed replay cursor. The transition is immutable: refusals return the exact
prior value, and it performs no media reads or writes.
