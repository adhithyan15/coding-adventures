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

Review round: the domain resolver (`DomainEnv::new`, `domain_of_type`,
`resolve_binders`, lane `rust-domain`) and `warrant-corpus-gen`'s `claim_domains`,
`resolve_claim`, `resolve_claim_in` and `enumerate_analysed` now refuse a hardware
file. `type_mentions`, `tuple1_field_flip_last_eligible` and `inout_descriptor`
fail closed; `validate_realizations` uses lane `realizes-binding`;
`derive_checked_state_roles` and `extract_example_case` are gated.
`check_hardware` refuses, with W0810, an AST that holds an unadmitted construct
or a reserved name, and error type and case names are reserved. The direct
wildcard arms over `TypeExpr`, `Type` and `EvalValue` are gone, but the
tuple-scrutinee, `if let` and `matches!` wildcards in `checker.rs` and
`codegen.rs` are **not** behind the lane gate for `check_hardware` and
`new_hardware`; VER04w section 14 lists them for slices 3 and 4.

Security round: `check_hardware`'s profile walk caps its own depth at 4,096
levels (W0602), so a hand-built AST of any depth is refused before it can
exhaust the stack (VER04w section 12). `op_post_slot` also refuses when the
`DomainEnv` it is handed was built from a hardware document, even if the file
passed alongside it is pure.
