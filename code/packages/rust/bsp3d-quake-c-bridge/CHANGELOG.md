# Changelog

All notable changes to `bsp3d-quake-c-bridge` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial implementation of `GAME35: bsp3d-quake-c-bridge` pure Tier 2 deterministic 3D BSP traversal and QuakeC bytecode bridge.
- Hardened `QBSP` v29 3D BSP loader (`parse_bsp3d_from_bytes`) with checked lump arithmetic, strict CWE-400 bounds, finite/non-zero plane normal validation, and iterative cycle/depth verification (`<= MAX_BSP_DEPTH = 64`).
- Zero-allocation iterative front-to-back BSP traversal (`find_bsp_leaf`, `is_leaf_visible_in_pvs`, `render_bsp3d_into`) with PVS bitset visibility culling, frustum AABB culling, `BspRenderScratch` reuse, `raster3d-soft` Z-buffered perspective rendering, and canonical FNV-1a frame digest (`bsp_frame_digest_fnv1a`).
- Hardened `QCP6` v6 QuakeC (`progs.dat`) parser and lifter (`lift_quakec_to_iir`) targeting `interpreter_ir::IIRModule`, covering scalar/vector arithmetic, comparisons, loops (`GOTO`/`IF`/`IFNOT`), `LOAD`/`STORE`/`ADDRESS`/`STOREP`, `CALL0..8`, `RETURN`/`DONE`, and bounded entity-field ops (`MAX_QC_ENTITIES = 512`).
- Sandboxed `QuakeCWorld::tick_entity_fn` executing lifted `IIRModule` on `vm_core::VMCore` under strict `MAX_VM_STEPS = 100_000`, finite `f64` state validation, and atomic rollback on error.
- Top-level Warrant contract entry points (`validate_bsp_tree_bounds`, `validate_bsp_pvs_bytes`, `validate_quakec_program_bounds`, `validate_quakec_entity_count`, `validate_vm_step_budget`) and formal verification artifacts (`code/specs/bsp3d-quake-c-bridge.warrant`, `assurance-profile.json`, `assurance_report.json`, `effect_certificate.json`).
- Conformance suite (`tests/conformance.rs`), hostile-input CVE proof & 2,000-case fuzz suite (`tests/hostile_inputs.rs`), zero-allocation `CountingAllocator` microbenchmarks (`tests/microbenchmarks.rs`), and `RCG001` runtime capability gate (`tests/runtime_capability.rs`).
