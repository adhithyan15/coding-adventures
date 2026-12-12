# ftl-checkpoint-suffix-record-slot (Go)

This package observes one physical metadata slot as erased, spent, or committed.
Committed observations retain the exact 52-byte frame and the decoded FTLM,
FTLE, or FTLR record. The legacy metadata-slot observer remains the authority
for FTLM and FTLE; FTLR decoding is tried only after the committed legacy
inspector returns its exact unknown-family error for the FTLR prefix.

Returned frames and role masks own their bytes. Erased and spent slots have
`NoRecord` and zero record fields. Refusals return a zero observation and
preserve the exact lower error.

Run `sh BUILD` with Go 1.26. `BUILD_windows` contains the same portable Go
command list. The module uses local first-party Go modules only.
