## Unreleased — `nib-conformance` has a `riscv32` column (#23340)

Every Nib corpus program now also runs as a `compile_file_to_riscv32_bin`
image on `riscv-simulator`, compared with the reference interpreter and
ratcheted in the same ledger. The Twig `42` smoke test pins the entry stub and
the value, no longer every word of `main`.
