### Added

- BVMS-33/40/43: declare and hash the explicit external inputs for the native
  `rust/board-vm-protocol` and `rust/board-vm-ir` Warrant adopters, including
  their evidence bindings, generator outputs, embedded TFV table copies,
  manifests, runners and mutation controls. Keep the CRC fixture directory as
  the protocol-owned recursive tree and the locked Warrant generator source
  dependencies as typed trees for the matching native consumers.
- Route the six CRC/IR TFV fixture and generated-copy files through the shared
  `rust/warrant-grammar` compatibility provider, with exact-path selection
  compiled into production code and real provider-hash regressions. The
  declared Board VM provider routes and tested paths are scoped to these
  adopters and inputs; this entry does not
  claim a repository-wide inventory of every Warrant consumer or external
  input.
- Include the Python oracle in the shared `warrant_negctl.py` routing fixture
  while keeping `test_warrant_negctl.py` scoped to its three Rust BUILD
  consumers.
