# ftl-checkpoint-mixed-suffix-scan (Go)

This package reserves and scans the selected checkpoint bank's entire suffix
in physical order. It composes the checkpoint layout, three-family slot
observer, and validated append-prefix transition. Newly accepted FTLM, FTLE,
and FTLR observations are returned in order. Exact retries, spent pages, and
an erased tail consume physical slots without advancing or duplicating records.

The first erased coordinate is returned as `Next`. Read, format, physical, and
rank refusals return the exact lower error and a zero result. The callback may
reuse its page buffer after returning because observations own their frame and
record data.

Run `sh BUILD` with Go 1.26. `BUILD_windows` contains the same portable Go
command list. The module uses local first-party Go modules only.
