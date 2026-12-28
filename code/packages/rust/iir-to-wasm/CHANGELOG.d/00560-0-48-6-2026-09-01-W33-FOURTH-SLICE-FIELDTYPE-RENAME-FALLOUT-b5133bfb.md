## [0.48.6] — 2026-09-01 (W33 fourth slice — `FieldType` rename fallout)

No functional change — `wasm-types` 0.1.17 renamed `FieldType.val_type:
ValueType` to `FieldType.storage: StorageType`; this crate's one
`FieldType`-construction site (`make_lispy_pair_struct_type`) updated
to `FieldType::plain(...)`, byte-for-byte identical output.

