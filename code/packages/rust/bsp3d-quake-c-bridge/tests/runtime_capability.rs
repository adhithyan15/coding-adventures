//! # VER08b runtime capability conformance for `bsp3d-quake-c-bridge`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Phase A keeps the framebuffer at `32x32` (`< 1 MiB`) and pre-sizes `checks`
//! and scratch buffers so Phase B remains strictly zero-alloc on the BSP hot path
//! and free of `mmap`/`mremap` syscalls inside seccomp `RCG001`.
//!
//! On non-Linux hosts the gate reports `NOT-LIVE` (`RCG010`); set `RCG_STRICT=1`
//! on Linux to enforce live seccomp/Landlock sandboxing.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use bsp3d_quake_c_bridge::{
    bsp_frame_digest_fnv1a, clear_depth_f64, clear_framebuffer, encode_bsp3d_to_bytes,
    encode_quakec_to_bytes, find_bsp_leaf, is_leaf_visible_in_pvs, lift_quakec_to_iir,
    parse_bsp3d_from_bytes, render_bsp3d_into, validate_bsp_pvs_bytes, validate_bsp_tree_bounds,
    validate_quakec_entity_count, validate_quakec_program_bounds, validate_vm_step_budget,
    BspRenderScratch, DepthBufferMut, LightRig, Mat4, PixelContainer, QuakeCOpcode, QuakeCWorld,
    RasterConfig, RawBspFace, RawBspLeaf, RawBspNode, RawBspPlane, RawBspVertex, RawQuakeCFunction,
    RawQuakeCStatement, Vec3, MAX_VM_STEPS, QC_OFS_SELF,
};
use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Phase A: pre-build BSP, QuakeC world, and <= 64x64 (< 1 MiB) buffers.
    let bsp_bytes = encode_bsp3d_to_bytes(
        &[RawBspPlane {
            normal: [1.0, 0.0, 0.0],
            dist: 0.0,
            plane_type: 0,
        }],
        &[
            RawBspVertex {
                pos: [-0.6, -0.6, -3.0],
                normal: [0.0, 0.0, 1.0],
                uv: [0.0, 1.0],
                rgba: [220, 120, 60, 255],
            },
            RawBspVertex {
                pos: [0.6, -0.6, -3.0],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 1.0],
                rgba: [60, 220, 120, 255],
            },
            RawBspVertex {
                pos: [0.0, 0.6, -3.0],
                normal: [0.0, 0.0, 1.0],
                uv: [0.5, 0.0],
                rgba: [60, 120, 220, 255],
            },
        ],
        &[0, 1, 2],
        &[RawBspFace {
            plane_idx: 0,
            side: 0,
            first_index: 0,
            index_count: 3,
            texture_id: 0,
            light_style: 0,
        }],
        &[RawBspNode {
            plane_idx: 0,
            children: [-1, -2],
            mins: [-2.0, -2.0, -5.0],
            maxs: [2.0, 2.0, 2.0],
            first_face: 0,
            num_faces: 0,
        }],
        &[
            RawBspLeaf {
                contents: 0,
                vis_offset: 0,
                mins: [0.0, -2.0, -5.0],
                maxs: [2.0, 2.0, 2.0],
                first_markface: 0,
                num_markfaces: 1,
            },
            RawBspLeaf {
                contents: 0,
                vis_offset: 1,
                mins: [-2.0, -2.0, -5.0],
                maxs: [0.0, 2.0, 2.0],
                first_markface: 0,
                num_markfaces: 1,
            },
        ],
        &[0],
        &[0b11, 0b11],
    );

    let bsp = parse_bsp3d_from_bytes(&bsp_bytes).expect("phase A bsp");
    let mut scratch = BspRenderScratch::bsp_scratch_for(&bsp).expect("phase A scratch");
    let mut fb = PixelContainer::new(32, 32);
    let mut zb = vec![1.0_f64; 32 * 32];

    let cam_pos = Vec3::new(0.25, 0.0, 0.0);
    let view = Mat4::look_at(cam_pos, Vec3::new(0.0, 0.0, -3.0), Vec3::unit_y()).unwrap();
    let proj = Mat4::perspective(std::f64::consts::FRAC_PI_3, 1.0, 0.5, 20.0).unwrap();
    let vp = proj.mul(&view).unwrap();
    let mut cfg = RasterConfig::raster_config_new(vp).unwrap();
    cfg.light = LightRig::light_rig_unlit();

    let mut globals = vec![0.0_f32; 32];
    globals[29] = 0.0; // field 0
    globals[30] = 1.5; // delta
    let qc_bytes = encode_quakec_to_bytes(
        4,
        1,
        &[
            RawQuakeCStatement {
                op: QuakeCOpcode::LoadF as u16,
                a: QC_OFS_SELF as i16,
                b: 29,
                c: 31,
            },
            RawQuakeCStatement {
                op: QuakeCOpcode::AddF as u16,
                a: 31,
                b: 30,
                c: 31,
            },
            RawQuakeCStatement {
                op: QuakeCOpcode::Address as u16,
                a: QC_OFS_SELF as i16,
                b: 29,
                c: 30,
            },
            RawQuakeCStatement {
                op: QuakeCOpcode::StorepF as u16,
                a: 31,
                b: 30,
                c: 0,
            },
            RawQuakeCStatement {
                op: QuakeCOpcode::Return as u16,
                a: 31,
                b: 0,
                c: 0,
            },
        ],
        &[RawQuakeCFunction {
            name: "step_ent",
            first_statement: 0,
            stmt_count: 5,
            parm_start: 4,
            locals: 0,
            num_parms: 0,
        }],
        &globals,
    );
    let iir_ok = lift_quakec_to_iir(&qc_bytes, "rcg_qc").is_ok();
    let mut world =
        QuakeCWorld::world_from_progs(&qc_bytes, "rcg_qc", 1).expect("phase A qc world");

    // Pre-size Phase B output vector so no reallocation occurs under seccomp.
    let mut checks = Vec::with_capacity(8);

    Box::new(move || {
        let validators_ok = validate_bsp_tree_bounds(4, 1, 2).is_ok()
            && validate_bsp_pvs_bytes(2).is_ok()
            && validate_quakec_program_bounds(5, 1, 32, 16).is_ok()
            && validate_quakec_entity_count(1).is_ok()
            && validate_vm_step_budget(MAX_VM_STEPS).is_ok();
        checks.push(check("warrant contract validators", validators_ok));

        let leaf_res = find_bsp_leaf(&bsp, cam_pos);
        let pvs_res = is_leaf_visible_in_pvs(&bsp, 0, 1);
        checks.push(check("find_bsp_leaf", leaf_res == Ok(0)));
        checks.push(check("is_leaf_visible_in_pvs", pvs_res == Ok(true)));

        let clear_ok = clear_framebuffer(&mut fb, [0, 0, 0, 255]).is_ok()
            && clear_depth_f64(&mut zb, 1.0).is_ok();
        let render_ok = if clear_ok {
            render_bsp3d_into(
                &bsp,
                &vp,
                cam_pos,
                &cfg,
                None,
                &mut scratch,
                DepthBufferMut::F64(&mut zb),
                &mut fb,
            )
            .map(|st| st.frame_digest != 0 && bsp_frame_digest_fnv1a(&fb) == st.frame_digest)
            .unwrap_or(false)
        } else {
            false
        };
        checks.push(check("zero-alloc render_bsp3d_into", render_ok));

        checks.push(check("lift_quakec_to_iir", iir_ok));

        let tick_ok = world
            .tick_entity_fn(0, "step_ent", MAX_VM_STEPS)
            .map(|o| o.return_value == 1.5)
            .unwrap_or(false)
            && world.world_get_entity_field(0, 0) == Ok(1.5);
        checks.push(check("QuakeCWorld::tick_entity_fn", tick_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/bsp3d-quake-c-bridge",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
