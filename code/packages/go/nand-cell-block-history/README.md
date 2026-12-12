# NAND Cell Block History (Go)

This test-only package composes the modeled cell-block page reader, page
programmer, and erase operation. It compares each complete state with DB01's
in-memory byte-page model and an independent byte, marker, and wear model.

The deterministic suite enumerates all 22,143 operation histories through
length four for two-page blocks and erase limits zero through two. The guided
history fuzzer decodes short operation sequences with widths from one through
eight pages.

Run `BUILD` with Go 1.26.1. `tools/check_mutations.py` confirms that the suite
detects an all-ones marker being mistaken for a free page and a missing erase
count update.
