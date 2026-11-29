# ftl-checkpoint-bank-selection (Go)

This read-only package selects the current FTL checkpoint from two physical NAND banks. It reads A then B, preserves exact lower read and validation errors, checks geometry and unsigned generation ordering, and prevents a newer generation from regressing the mixed-record rank. Returned candidates retain the lower reader's detached checkpoint snapshot. Selection performs no writes.
