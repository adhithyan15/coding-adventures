## Unreleased — strict encoded integer input (CLR13)

Extend only `lower_typed_scalars_to_cil` with i64 `input_i64` and `input_more`
builtins, emitting the simulator's exact reserved MemberRef tokens. Preserve
strict flow validation and i64 local metadata, reject malformed names, shapes
and result types, and keep all legacy encoded input gates unchanged. Artifact
and execution tests cover exact bytes, wide values, sequential reads and peeks.

