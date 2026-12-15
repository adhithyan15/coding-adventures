# bsp3d-quake-c-bridge

Deterministic, zero-allocation (steady-state) 3D BSP traversal, PVS visibility culling, `raster3d-soft` renderer, and hardened QuakeC (`progs.dat`) bytecode lifter targeting `InterpreterIR` and `vm-core` for Rust.

Part of the **Coding Adventures** polyglot monorepo historical game engine collection (`GAME35`, Era 3 of [`GAME00`](../../../specs/GAME00-historical-game-engine-roadmap.md)), building on `raster3d-soft` (`GAME33`), `math3d` (`GAME30`), `pixel-container` (`IMG00`), `interpreter-ir` (`LANG01`), and `vm-core` (`LANG02`).

---

## Overview

1. **Hardened Quake v29-Style 3D BSP (`QBSP` v29) Loader, PVS & Zero-Alloc Traversal:**
   - `parse_bsp3d_from_bytes` validates header magic/version, checked lump offsets/strides (`checked_mul`/`checked_add`), strict CWE-400 caps (`MAX_PLANES`, `MAX_VERTICES`, `MAX_FACES`, `MAX_NODES`, `MAX_LEAVES`, `MAX_PVS_BYTES`), finite/non-zero plane normals, and iterative cycle/depth verification (`<= MAX_BSP_DEPTH = 64`).
   - `find_bsp_leaf`, `is_leaf_visible_in_pvs`, and `render_bsp3d_into` perform zero-recursion, zero-heap-allocation iterative front-to-back traversal (`[i32; MAX_BSP_DEPTH + 2]`), PVS bitset visibility culling, frustum AABB culling, and `raster3d-soft` Z-buffered perspective triangle rasterization into caller-owned `BspRenderScratch` and `PixelContainer`, returning a canonical 64-bit FNV-1a frame digest (`bsp_frame_digest_fnv1a`).
2. **Hardened QuakeC (`QCP6` v6) Lifter & Sandboxed `vm-core` Execution:**
   - `lift_quakec_to_iir` validates header magic/version, `MAX_QC_STATEMENTS`, `MAX_QC_FUNCTIONS`, `MAX_QC_GLOBALS`, `MAX_QC_STRINGS`, `MAX_QC_ENTITIES = 512`, global/vector slot indices, and intra-function jump targets before lifting QuakeC opcodes (`ADD_F`/`SUB_F`/`MUL_F`/`DIV_F`/`ADD_V`/`SUB_V`/`MUL_V`/`MUL_FV`/`MUL_VF`, comparisons, `GOTO`/`IF`/`IFNOT`, `LOAD`/`STORE`/`ADDRESS`/`STOREP`, `CALL0..8`, `RETURN`/`DONE`) into `interpreter_ir::IIRModule`.
   - `QuakeCWorld::tick_entity_fn` executes lifted modules on `vm_core::VMCore` under strict `MAX_VM_STEPS` (`100_000`) enforcement, finite `f64` entity state validation, and atomic rollback on any error.

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json` (`PureCapabilities`).
- **`CAP002` (Zero Unsafe):** `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`.
- **Zero Steady-State Heap Allocation (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.
- **Security Controls:** CWE-20 (finite inputs & normals), CWE-125/787 (checked lump/index/entity-field bounds), CWE-190 (checked offset/length arithmetic), CWE-369 (near-zero normal & zero-divisor guards), CWE-400/835 (strict BSP/QuakeC caps & `MAX_VM_STEPS`), CWE-502 (binary header/lump validation), CWE-674 (iterative acyclic BSP verification & traversal).

---

## Usage

```rust
use bsp3d_quake_c_bridge::{
    clear_depth_f64, clear_framebuffer, parse_bsp3d_from_bytes, render_bsp3d_into,
    BspRenderScratch, DepthBufferMut, Mat4, PixelContainer, RasterConfig, Vec3,
};

# fn demo(bsp_bytes: &[u8]) -> Result<(), bsp3d_quake_c_bridge::BspQuakeError> {
let bsp = parse_bsp3d_from_bytes(bsp_bytes)?;
let mut scratch = BspRenderScratch::bsp_scratch_for(&bsp)?;
let mut fb = PixelContainer::new(64, 64);
let mut zb = vec![1.0_f64; 64 * 64];
clear_framebuffer(&mut fb, [0, 0, 0, 255])?;
clear_depth_f64(&mut zb, 1.0)?;

let cam = Vec3::new(0.5, 0.0, 0.0);
let view = Mat4::look_at(cam, Vec3::new(0.0, 0.0, -5.0), Vec3::unit_y())?;
let proj = Mat4::perspective(std::f64::consts::FRAC_PI_3, 1.0, 0.5, 50.0)?;
let vp = proj.mul(&view)?;
let cfg = RasterConfig::raster_config_new(vp)?;

let stats = render_bsp3d_into(
    &bsp,
    &vp,
    cam,
    &cfg,
    None,
    &mut scratch,
    DepthBufferMut::F64(&mut zb),
    &mut fb,
)?;
let _digest = stats.frame_digest;
# Ok(())
# }
```

---

## Testing

```sh
cargo test --locked -p bsp3d-quake-c-bridge -- --nocapture
cargo test --locked -p bsp3d-quake-c-bridge --release -- --nocapture
cargo clippy --locked -p bsp3d-quake-c-bridge --all-targets -- -D warnings
```
