# ftl-metadata-checkpoint-fragments (Go)

This package packs bounded FTLC checkpoint frame bytes into ordered protected
NAND pages. `PackFrame` performs physical packaging without interpreting the
selected codec. `Pack` retains its legacy FTLC v1 validation before packaging.
Each page stores 52 payload bytes, erased-value tail padding, and a separate
zero commit marker. `UnpackFrame` checks width, page count, page widths, commit
markers, and final padding before returning an owned byte slice. `Unpack` then
applies the legacy FTLC v1 codec to those bytes.

The package computes page contents only. It does not issue media commands; the
NAND page-program cut model is used by tests to verify partial and durable cuts.

Run `sh BUILD` with Go 1.26.
