# ftl-checkpoint-bank-selection (Go)

This read-only package selects the current FTL checkpoint from two physical NAND banks. It reads A then B, preserves exact lower read and validation errors, checks geometry and unsigned generation ordering, and prevents a newer generation from regressing the mixed-record rank. Returned candidates retain the lower reader's detached checkpoint snapshot. Selection performs no writes.

`Choose` applies the same presence, geometry, unsigned generation, and mixed-sequence ordering rules to two already-admitted summaries without reading media.

`SelectWithLeadingErase` applies the same ordered A-then-B admission and narrowly scoped leading-incomplete-erase qualification to caller-supplied typed candidate readers. Its pure summary adapter is called only for admitted candidates. `SelectVersioned` uses this shared path while retaining the bank reader's layout, nil-reader, and exact refusal behavior.

`SelectVersioned` is an opt-in path for a predecessor bank whose first
protected read reports the exact incomplete-erase refusal. It defers only that
leading-page failure, validates the opposite bank as a complete successor,
then confirms the erased block's actual progress before selecting it. The
legacy `Select` path retains its version-one reader behavior.
