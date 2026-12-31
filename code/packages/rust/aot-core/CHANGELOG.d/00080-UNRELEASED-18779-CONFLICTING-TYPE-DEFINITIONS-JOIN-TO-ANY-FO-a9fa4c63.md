## Unreleased — #18779: conflicting type definitions join to `any` for GC rooting

- `infer_types`: when a register destination is defined multiple times with conflicting types across blocks or instructions, the flow-insensitive join yields `"any"`. This ensures a register defined by both a heap-producing instruction and an integer instruction is classified as a GC root rather than dropping out of the stack map when an integer definition is processed last.
- Test: `infer::tests::multiple_definitions_with_conflicting_types_join_to_any`.

