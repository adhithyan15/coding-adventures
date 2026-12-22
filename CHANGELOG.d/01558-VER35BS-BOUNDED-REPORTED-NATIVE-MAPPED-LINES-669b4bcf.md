### VER35bs bounded reported native mapped lines

- Add a host-free fixed LCOV line-data receiver with bounded rows/transport, canonical uint64 counts, sorted unique source line IDs and immutable retained data.
- Normalize through the independent summary receiver and require exact mapped/hit totals; retain reported uncovered mapped lines without inferring unmapped behavior or native execution.
- Add format/source/type/budget/count/immutability/no-host/privacy controls, docs and CI registration. Isolated detailed export, source/ELF/tool binding and qualification remain separate.

Standalone delivery #22004 composes explicitly on #22003 and keeps production
parsing unchanged. CI-S16 controls use actual row boundaries and honest outer
transport-stage refusals, with closed arguments and independent descriptions.
No global limits, host functions, parsing allowance or qualification gate change.
