# Parse `profile hardware` and gate it to the Rust lane (VER04w slice 2)

Adds `Profile::Hardware`, `TypeExpr::Bits { width, span }` (width 1..=16, range
checked on `u64` before narrowing) and the diagnostics W0808 (`Bits<` outside the
hardware profile), W0809 (unsupported in this lane), W0810 (construct or name not
admitted in the hardware profile: `op`/`vectors`/`input`/`bound`/`labels`/`ensures`,
`F32`/`F64`, reserved names `bits`/`to_bits`/`extract`/`zext`/`sext`) and W0811
(bad or missing width).

The lane gate is refuse-by-default. `parse_document`, `Checker::new` and
`Evaluator::new` refuse a hardware document with W0809; the opt-in entries are
`parse_hardware_document`, `check_hardware` and `Evaluator::new_hardware`.
Evidence, driver, domain and corpus entry points refuse with their own lane id.
`bits.rs` is the minimum stub of the slice-3 module. Every direct-scrutinee
wildcard arm over `TypeExpr`, `Type` and `EvalValue` was replaced by an explicit
variant list. `warrant-corpus-gen` refuses a hardware document with the corpus-v2
lane; `vos-link` gains a `Bits` arm in its exhaustive type match.
