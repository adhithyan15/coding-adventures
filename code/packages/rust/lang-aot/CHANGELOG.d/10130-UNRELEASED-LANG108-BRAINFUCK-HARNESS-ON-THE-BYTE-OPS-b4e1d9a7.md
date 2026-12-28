### Unreleased — LANG108: the Brainfuck conformance harness uses the byte ops

The harness arrived with main (#23356) and still served `putchar` and `getchar`.
Its VM and JIT columns now grant the two byte capabilities and its Wasm host
imports the two host byte ops. The regenerated ledger records six CLR cells
(#23323) and one BEAM cell (#21505) as passing.

