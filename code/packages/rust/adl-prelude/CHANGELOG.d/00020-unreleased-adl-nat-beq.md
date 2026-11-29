# ADL Nat equality layer

Add the ordered `adl-nat.pif` file with `Adl.Nat.beq` and four universal
constructor equation theorems. The generator imports both exact prior files;
the kernel and reviewed printer check the committed output. A separate
proof-side regression checks the four theorem types against independently built
expected types. Universal `Adl.Nat.beq_spec` remains pending.
