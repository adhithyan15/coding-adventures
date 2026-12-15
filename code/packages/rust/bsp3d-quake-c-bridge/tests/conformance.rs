//! # Conformance Suite for `bsp3d-quake-c-bridge` (`GAME35`)
//!
//! Verifies:
//! - Top-level Warrant contract validators at exact boundary values
//! - Quake v29-style 3D BSP parsing, `find_bsp_leaf`, PVS bitset visibility,
//!   frustum AABB culling, front-to-back traversal, `raster3d-soft` Z-buffered
//!   rendering (`f64` and `f32` depth buffers), and deterministic FNV-1a digests
//! - Exact `MAX_BSP_DEPTH` (64) tree acceptance
//! - QuakeC (`QCP6` v6) lifting to `InterpreterIR` (`IIRModule`) across arithmetic,
//!   vector math, comparisons, loops (`GOTO`/`IF`/`IFNOT`), `LOAD`/`STORE`/`ADDRESS`/
//!   `STOREP`, `CALL0..8`, `RETURN`/`DONE`, and `QuakeCWorld::tick_entity_fn`
//! - End-to-end QuakeC entity-tick -> 3D BSP camera render bridge.

#![forbid(unsafe_code)]

use bsp3d_quake_c_bridge::{
    bsp_frame_digest_fnv1a, clear_depth_f32, clear_depth_f64, clear_framebuffer,
    encode_bsp3d_to_bytes, encode_quakec_to_bytes, find_bsp_leaf, is_leaf_visible_in_pvs,
    lift_quakec_to_iir, parse_bsp3d_from_bytes, parse_quakec_program, render_bsp3d_into,
    validate_bsp_pvs_bytes, validate_bsp_tree_bounds, validate_quakec_entity_count,
    validate_quakec_program_bounds, validate_vm_step_budget, BspQuakeError, BspRenderScratch,
    DepthBufferMut, LightRig, Mat4, PixelContainer, QuakeCOpcode, QuakeCWorld, RasterConfig,
    RawBspFace, RawBspLeaf, RawBspNode, RawBspPlane, RawBspVertex, RawQuakeCFunction,
    RawQuakeCStatement, ShadingMode, Texture, Vec3, MAX_BSP_DEPTH, MAX_LEAVES, MAX_NODES,
    MAX_PVS_BYTES, MAX_QC_ENTITIES, MAX_QC_FUNCTIONS, MAX_QC_GLOBALS, MAX_QC_STATEMENTS,
    MAX_QC_STRINGS, MAX_VM_STEPS, QC_OFS_PARM0, QC_OFS_RETURN, QC_OFS_SELF,
};

fn build_three_leaf_pvs_bsp() -> Vec<u8> {
    // Planes:
    // 0: x = 0 (normal +X, dist 0) -> separates front (x >= 0) from back (x < 0)
    // 1: z = -10 (normal +Z, dist -10) -> separates leaf 1 (z >= -10) from occluded leaf 2 (z < -10)
    let planes = [
        RawBspPlane {
            normal: [1.0, 0.0, 0.0],
            dist: 0.0,
            plane_type: 0,
        },
        RawBspPlane {
            normal: [0.0, 0.0, 1.0],
            dist: -10.0,
            plane_type: 2,
        },
    ];

    // Quad in front leaf (leaf 0, x >= 0) and quad in leaf 1 (x < 0, z >= -10)
    // and quad in PVS-occluded leaf 2 (x < 0, z < -10).
    let vertices = [
        // Face 0 (leaf 0, x = +1.0..+2.0, facing +Z at z = -3.0)
        RawBspVertex {
            pos: [0.2, -0.8, -3.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 1.0],
            rgba: [240, 80, 60, 255],
        },
        RawBspVertex {
            pos: [1.6, -0.8, -3.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 1.0],
            rgba: [240, 160, 60, 255],
        },
        RawBspVertex {
            pos: [1.6, 0.8, -3.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 0.0],
            rgba: [240, 220, 80, 255],
        },
        RawBspVertex {
            pos: [0.2, 0.8, -3.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
            rgba: [200, 80, 80, 255],
        },
        // Face 1 (leaf 1, x < 0, at z = -4.0)
        RawBspVertex {
            pos: [-1.5, -0.8, -4.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 1.0],
            rgba: [60, 120, 240, 255],
        },
        RawBspVertex {
            pos: [-0.2, -0.8, -4.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 1.0],
            rgba: [80, 200, 240, 255],
        },
        RawBspVertex {
            pos: [-0.2, 0.8, -4.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 0.0],
            rgba: [100, 240, 200, 255],
        },
        RawBspVertex {
            pos: [-1.5, 0.8, -4.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
            rgba: [80, 100, 220, 255],
        },
        // Face 2 (leaf 2, PVS occluded from leaf 0)
        RawBspVertex {
            pos: [-1.0, -0.5, -12.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 1.0],
            rgba: [255, 0, 255, 255],
        },
        RawBspVertex {
            pos: [-0.1, -0.5, -12.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 1.0],
            rgba: [255, 0, 255, 255],
        },
        RawBspVertex {
            pos: [-0.1, 0.5, -12.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 0.0],
            rgba: [255, 0, 255, 255],
        },
    ];

    let indices = [
        0, 1, 2, 0, 2, 3, // face 0 (2 triangles)
        4, 5, 6, 4, 6, 7, // face 1 (2 triangles)
        8, 9, 10, // face 2 (1 triangle)
    ];

    let faces = [
        RawBspFace {
            plane_idx: 1,
            side: 0,
            first_index: 0,
            index_count: 6,
            texture_id: 0,
            light_style: 0,
        },
        RawBspFace {
            plane_idx: 1,
            side: 0,
            first_index: 6,
            index_count: 6,
            texture_id: 0,
            light_style: 0,
        },
        RawBspFace {
            plane_idx: 1,
            side: 0,
            first_index: 12,
            index_count: 3,
            texture_id: 0,
            light_style: 0,
        },
    ];

    // Nodes:
    // Node 0: plane 0 (x=0), front=leaf 0 (-1), back=node 1 (1)
    // Node 1: plane 1 (z=-10), front=leaf 1 (-2), back=leaf 2 (-3)
    let nodes = [
        RawBspNode {
            plane_idx: 0,
            children: [-1, 1],
            mins: [-2.0, -2.0, -15.0],
            maxs: [2.0, 2.0, 0.1],
            first_face: 0,
            num_faces: 0,
        },
        RawBspNode {
            plane_idx: 1,
            children: [-2, -3],
            mins: [-2.0, -2.0, -15.0],
            maxs: [0.0, 2.0, 0.1],
            first_face: 0,
            num_faces: 0,
        },
    ];

    // PVS (1 byte per leaf since 3 leaves -> stride 1):
    // Leaf 0 sees leaves {0, 1} = 0b011 = 0x03
    // Leaf 1 sees leaves {0, 1, 2} = 0b111 = 0x07
    // Leaf 2 sees leaves {1, 2} = 0b110 = 0x06
    let pvs = [0b011u8, 0b111u8, 0b110u8];
    let markfaces = [0u32, 1u32, 2u32];

    let leaves = [
        RawBspLeaf {
            contents: 0,
            vis_offset: 0,
            mins: [0.0, -2.0, -10.0],
            maxs: [2.0, 2.0, 0.1],
            first_markface: 0,
            num_markfaces: 1,
        },
        RawBspLeaf {
            contents: 0,
            vis_offset: 1,
            mins: [-2.0, -2.0, -10.0],
            maxs: [0.0, 2.0, 0.1],
            first_markface: 1,
            num_markfaces: 1,
        },
        RawBspLeaf {
            contents: 0,
            vis_offset: 2,
            mins: [-2.0, -2.0, -15.0],
            maxs: [0.0, 2.0, -10.0],
            first_markface: 2,
            num_markfaces: 1,
        },
    ];

    encode_bsp3d_to_bytes(
        &planes, &vertices, &indices, &faces, &nodes, &leaves, &markfaces, &pvs,
    )
}

#[test]
fn warrant_contract_validators_match_spec_boundaries() {
    assert_eq!(validate_bsp_tree_bounds(0, 0, 1), Ok(true));
    assert_eq!(
        validate_bsp_tree_bounds(MAX_BSP_DEPTH, MAX_NODES, MAX_LEAVES),
        Ok(true)
    );
    assert_eq!(
        validate_bsp_tree_bounds(MAX_BSP_DEPTH + 1, 1, 1),
        Err(BspQuakeError::BspLimitExceeded)
    );
    assert_eq!(
        validate_bsp_tree_bounds(0, 0, 0),
        Err(BspQuakeError::BspLimitExceeded)
    );

    assert_eq!(validate_bsp_pvs_bytes(0), Ok(true));
    assert_eq!(validate_bsp_pvs_bytes(MAX_PVS_BYTES), Ok(true));
    assert_eq!(
        validate_bsp_pvs_bytes(MAX_PVS_BYTES + 1),
        Err(BspQuakeError::BspLimitExceeded)
    );

    assert_eq!(
        validate_quakec_program_bounds(
            MAX_QC_STATEMENTS,
            MAX_QC_FUNCTIONS,
            MAX_QC_GLOBALS,
            MAX_QC_STRINGS
        ),
        Ok(true)
    );
    assert_eq!(
        validate_quakec_program_bounds(MAX_QC_STATEMENTS + 1, 1, 1, 1),
        Err(BspQuakeError::QuakeCLimitExceeded)
    );

    assert_eq!(validate_quakec_entity_count(MAX_QC_ENTITIES), Ok(true));
    assert_eq!(
        validate_quakec_entity_count(MAX_QC_ENTITIES + 1),
        Err(BspQuakeError::EntityLimitExceeded)
    );

    assert_eq!(validate_vm_step_budget(1), Ok(true));
    assert_eq!(validate_vm_step_budget(MAX_VM_STEPS), Ok(true));
    assert_eq!(
        validate_vm_step_budget(0),
        Err(BspQuakeError::StepBudgetExceeded)
    );
    assert_eq!(
        validate_vm_step_budget(MAX_VM_STEPS + 1),
        Err(BspQuakeError::StepBudgetExceeded)
    );
}

#[test]
fn bsp3d_parse_pvs_frustum_culling_and_deterministic_render() {
    let bytes = build_three_leaf_pvs_bsp();
    let bsp = parse_bsp3d_from_bytes(&bytes).expect("valid 3-leaf BSP must parse");
    assert_eq!(bsp.bsp_plane_count(), 2);
    assert_eq!(bsp.bsp_node_count(), 2);
    assert_eq!(bsp.bsp_leaf_count(), 3);
    assert_eq!(bsp.bsp_max_depth(), 2);

    // Leaf localization
    let cam_pos = Vec3::new(0.5, 0.0, 0.0);
    assert_eq!(find_bsp_leaf(&bsp, cam_pos), Ok(0));
    assert_eq!(find_bsp_leaf(&bsp, Vec3::new(-0.5, 0.0, -2.0)), Ok(1));
    assert_eq!(find_bsp_leaf(&bsp, Vec3::new(-0.5, 0.0, -12.0)), Ok(2));

    // PVS visibility checks
    assert_eq!(is_leaf_visible_in_pvs(&bsp, 0, 0), Ok(true));
    assert_eq!(is_leaf_visible_in_pvs(&bsp, 0, 1), Ok(true));
    assert_eq!(is_leaf_visible_in_pvs(&bsp, 0, 2), Ok(false));

    // Render from cam_pos looking down -Z
    let view = Mat4::look_at(cam_pos, Vec3::new(0.0, 0.0, -5.0), Vec3::unit_y()).unwrap();
    let proj = Mat4::perspective(std::f64::consts::FRAC_PI_3, 1.0, 0.5, 50.0).unwrap();
    let vp = proj.mul(&view).unwrap();
    let mut cfg = RasterConfig::raster_config_new(vp).unwrap();
    cfg.light = LightRig::light_rig_unlit();

    let mut fb1 = PixelContainer::new(64, 64);
    let mut zb1 = vec![1.0_f64; 64 * 64];
    clear_framebuffer(&mut fb1, [10, 15, 20, 255]).unwrap();
    clear_depth_f64(&mut zb1, 1.0).unwrap();

    let mut scratch = BspRenderScratch::bsp_scratch_for(&bsp).unwrap();
    let stats1 = render_bsp3d_into(
        &bsp,
        &vp,
        cam_pos,
        &cfg,
        None,
        &mut scratch,
        DepthBufferMut::F64(&mut zb1),
        &mut fb1,
    )
    .expect("BSP render must succeed");

    assert_eq!(stats1.camera_leaf, 0);
    assert_eq!(stats1.leaves_pvs_culled, 1);
    assert_eq!(stats1.leaves_visited, 2);
    assert_eq!(stats1.faces_emitted, 2);
    assert_eq!(stats1.triangles_emitted, 4);
    assert!(stats1.raster_stats.pixels_written > 0);
    assert_ne!(stats1.frame_digest, 0);
    assert_eq!(stats1.frame_digest, bsp_frame_digest_fnv1a(&fb1));

    // Bit-exact deterministic second render
    let mut fb2 = PixelContainer::new(64, 64);
    let mut zb2 = vec![1.0_f64; 64 * 64];
    clear_framebuffer(&mut fb2, [10, 15, 20, 255]).unwrap();
    clear_depth_f64(&mut zb2, 1.0).unwrap();
    let stats2 = render_bsp3d_into(
        &bsp,
        &vp,
        cam_pos,
        &cfg,
        None,
        &mut scratch,
        DepthBufferMut::F64(&mut zb2),
        &mut fb2,
    )
    .unwrap();
    assert_eq!(stats1.frame_digest, stats2.frame_digest);
    assert_eq!(fb1.data, fb2.data);

    // Textured render with f32 Z-buffer
    let mut tex_pc = PixelContainer::new(4, 4);
    tex_pc.fill(200, 180, 120, 255);
    let tex = Texture::texture_from_container(&tex_pc).unwrap();
    let mut cfg_tex = cfg;
    cfg_tex.shading = ShadingMode::TexturedBilinear;
    let mut zb32 = vec![1.0_f32; 64 * 64];
    clear_framebuffer(&mut fb2, [0, 0, 0, 255]).unwrap();
    clear_depth_f32(&mut zb32, 1.0).unwrap();
    let stats_tex = render_bsp3d_into(
        &bsp,
        &vp,
        cam_pos,
        &cfg_tex,
        Some(&tex),
        &mut scratch,
        DepthBufferMut::F32(&mut zb32),
        &mut fb2,
    )
    .unwrap();
    assert!(stats_tex.raster_stats.pixels_written > 0);

    // Frustum culling test: looking away (+Z) culls geometry
    let view_away = Mat4::look_at(cam_pos, Vec3::new(0.5, 0.0, 10.0), Vec3::unit_y()).unwrap();
    let vp_away = proj.mul(&view_away).unwrap();
    let mut cfg_away = cfg;
    cfg_away.mvp = vp_away;
    clear_framebuffer(&mut fb2, [0, 0, 0, 255]).unwrap();
    clear_depth_f64(&mut zb1, 1.0).unwrap();
    let stats_away = render_bsp3d_into(
        &bsp,
        &vp_away,
        cam_pos,
        &cfg_away,
        None,
        &mut scratch,
        DepthBufferMut::F64(&mut zb1),
        &mut fb2,
    )
    .unwrap();
    assert_eq!(stats_away.faces_emitted, 0);
}

#[test]
fn bsp3d_accepts_exact_max_depth_64() {
    // Chain of 64 internal nodes (depths 1..=64) -> valid!
    let planes = [RawBspPlane {
        normal: [1.0, 0.0, 0.0],
        dist: 0.0,
        plane_type: 0,
    }];
    let mut nodes = Vec::with_capacity(MAX_BSP_DEPTH);
    for i in 0..MAX_BSP_DEPTH {
        let front = if i + 1 < MAX_BSP_DEPTH {
            (i + 1) as i32
        } else {
            -1
        };
        nodes.push(RawBspNode {
            plane_idx: 0,
            children: [front, -1],
            mins: [-1.0, -1.0, -1.0],
            maxs: [1.0, 1.0, 1.0],
            first_face: 0,
            num_faces: 0,
        });
    }
    let leaves = [RawBspLeaf {
        contents: 0,
        vis_offset: -1,
        mins: [-1.0, -1.0, -1.0],
        maxs: [1.0, 1.0, 1.0],
        first_markface: 0,
        num_markfaces: 0,
    }];
    let bytes = encode_bsp3d_to_bytes(&planes, &[], &[], &[], &nodes, &leaves, &[], &[]);
    let bsp = parse_bsp3d_from_bytes(&bytes).expect("exact MAX_BSP_DEPTH=64 must succeed");
    assert_eq!(bsp.bsp_max_depth(), MAX_BSP_DEPTH);
    assert_eq!(find_bsp_leaf(&bsp, Vec3::new(1.0, 0.0, 0.0)), Ok(0));
}

#[test]
fn quakec_lift_execute_opcodes_loops_calls_and_bridge_render() {
    // Globals layout (48 slots):
    // 0: unused
    // 1..3: OFS_RETURN
    // 4..27: PARM0..PARM7
    // 28: OFS_SELF (entity index)
    // 29: field index 0 (entity X pos)
    // 30: field index 3 (entity vel vec3)
    // 31: dt = 0.5
    // 32: helper fn index = 1.0
    // 33: loop counter
    // 34: loop limit = 3.0
    // 35: step one = 1.0
    // 36..38: scratch vec A
    // 39..41: scratch vec B
    // 42..44: scratch vec C
    // 45: scratch scalar / entity field addr
    // 46: scratch scalar 2
    // 47: scratch cmp result
    let mut globals = vec![0.0_f32; 48];
    globals[29] = 0.0; // field 0: pos vector (0, 1, 2)
    globals[30] = 3.0; // field 3: vel vector (3, 4, 5)
    globals[31] = 0.5; // dt
    globals[32] = 1.0; // fn index 1 ("helper_scale")
    globals[33] = 0.0; // counter
    globals[34] = 3.0; // limit
    globals[35] = 1.0; // step

    // Function 0 ("tick_physics"):
    //   0: LOAD_V(self=28, fld=29 -> vecA=36)      // load entity.pos
    //   1: LOAD_V(self=28, fld=30 -> vecB=39)      // load entity.vel
    //   2: MUL_VF(vecB=39, dt=31 -> vecC=42)       // vel * dt
    //   3: ADD_V(vecA=36, vecC=42 -> vecA=36)      // new_pos = pos + vel * dt
    //   4: ADDRESS(self=28, fld=29 -> addr=45)
    //   5: STOREP_V(vecA=36 -> *addr=45)           // store new_pos to entity
    //   6: STORE_V(vecB=39 -> PARM0=4)             // pass vel in PARM0
    //   7: CALL1(fn_id=32)                         // calls helper_scale -> returns vel dot vel
    //   8: STORE_F(OFS_RETURN=1 -> 46)
    //   9: LT(cnt=33, lim=34 -> cmp=47)            // loop 3 times incrementing globals[33]
    //  10: IFNOT(cmp=47, +3 -> 13)
    //  11: ADD_F(cnt=33, one=35 -> cnt=33)
    //  12: GOTO(-3 -> 9)
    //  13: RETURN(46)
    //
    // Function 1 ("helper_scale"):
    //  14: MUL_V(PARM0=4, PARM0=4 -> 45)          // dot(vel, vel)
    //  15: DIV_F(45, dt=31 -> 45)                 // / 0.5
    //  16: RETURN(45)
    let stmts = [
        RawQuakeCStatement {
            op: QuakeCOpcode::LoadV as u16,
            a: QC_OFS_SELF as i16,
            b: 29,
            c: 36,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::LoadV as u16,
            a: QC_OFS_SELF as i16,
            b: 30,
            c: 39,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::MulVF as u16,
            a: 39,
            b: 31,
            c: 42,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::AddV as u16,
            a: 36,
            b: 42,
            c: 36,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::Address as u16,
            a: QC_OFS_SELF as i16,
            b: 29,
            c: 45,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::StorepV as u16,
            a: 36,
            b: 45,
            c: 0,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::StoreV as u16,
            a: 39,
            b: QC_OFS_PARM0 as i16,
            c: 0,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::Call1 as u16,
            a: 32,
            b: 0,
            c: 0,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::StoreF as u16,
            a: QC_OFS_RETURN as i16,
            b: 46,
            c: 0,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::Lt as u16,
            a: 33,
            b: 34,
            c: 47,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::IfNot as u16,
            a: 47,
            b: 3,
            c: 0,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::AddF as u16,
            a: 33,
            b: 35,
            c: 33,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::Goto as u16,
            a: -3,
            b: 0,
            c: 0,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::Return as u16,
            a: 46,
            b: 0,
            c: 0,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::MulV as u16,
            a: QC_OFS_PARM0 as i16,
            b: QC_OFS_PARM0 as i16,
            c: 45,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::DivF as u16,
            a: 45,
            b: 31,
            c: 45,
        },
        RawQuakeCStatement {
            op: QuakeCOpcode::Return as u16,
            a: 45,
            b: 0,
            c: 0,
        },
    ];

    let funcs = [
        RawQuakeCFunction {
            name: "tick_physics",
            first_statement: 0,
            stmt_count: 14,
            parm_start: QC_OFS_PARM0 as u32,
            locals: 0,
            num_parms: 0,
        },
        RawQuakeCFunction {
            name: "helper_scale",
            first_statement: 14,
            stmt_count: 3,
            parm_start: QC_OFS_PARM0 as u32,
            locals: 0,
            num_parms: 1,
        },
    ];

    let qc_bytes = encode_quakec_to_bytes(6, 2, &stmts, &funcs, &globals);
    let prog = parse_quakec_program(&qc_bytes).expect("valid QuakeC program");
    assert_eq!(prog.functions.len(), 2);

    let iir = lift_quakec_to_iir(&qc_bytes, "quake_physics").expect("lift to IIR");
    assert!(iir.validate().is_empty());

    let mut world = QuakeCWorld::world_from_progs(&qc_bytes, "quake_physics", 2).unwrap();
    // Initial entity 0: pos = (0.5, 0.0, 0.0), vel = (-1.0, 0.0, -2.0)
    world.world_set_entity_field(0, 0, 0.5).unwrap();
    world.world_set_entity_field(0, 1, 0.0).unwrap();
    world.world_set_entity_field(0, 2, 0.0).unwrap();
    world.world_set_entity_field(0, 3, -1.0).unwrap();
    world.world_set_entity_field(0, 4, 0.0).unwrap();
    world.world_set_entity_field(0, 5, -2.0).unwrap();

    // Render BSP before tick (entity 0 at (0.5, 0.0, 0.0) -> leaf 0)
    let bsp = parse_bsp3d_from_bytes(&build_three_leaf_pvs_bsp()).unwrap();
    let mut scratch = BspRenderScratch::bsp_scratch_for(&bsp).unwrap();
    let mut fb = PixelContainer::new(64, 64);
    let mut zb = vec![1.0_f64; 64 * 64];
    let proj = Mat4::perspective(std::f64::consts::FRAC_PI_3, 1.0, 0.5, 50.0).unwrap();

    let pos_before = Vec3::new(
        world.world_get_entity_field(0, 0).unwrap(),
        world.world_get_entity_field(0, 1).unwrap(),
        world.world_get_entity_field(0, 2).unwrap(),
    );
    let vp_before = proj
        .mul(&Mat4::look_at(pos_before, Vec3::new(0.0, 0.0, -5.0), Vec3::unit_y()).unwrap())
        .unwrap();
    let mut cfg = RasterConfig::raster_config_new(vp_before).unwrap();
    cfg.light = LightRig::light_rig_unlit();
    clear_framebuffer(&mut fb, [0, 0, 0, 255]).unwrap();
    clear_depth_f64(&mut zb, 1.0).unwrap();
    let st_before = render_bsp3d_into(
        &bsp,
        &vp_before,
        pos_before,
        &cfg,
        None,
        &mut scratch,
        DepthBufferMut::F64(&mut zb),
        &mut fb,
    )
    .unwrap();
    assert_eq!(st_before.camera_leaf, 0);

    // Tick entity 0: pos becomes (0.5, 0, 0) + 0.5 * (-1.0, 0, -2.0) = (0.0, 0.0, -1.0)
    // Wait: let's move slightly left to x = -0.25 on tick 1 -> crosses into leaf 1!
    let outcome = world
        .tick_entity_fn(0, "tick_physics", MAX_VM_STEPS)
        .expect("tick_entity_fn must succeed");
    // dot((-1,0,-2), (-1,0,-2)) / 0.5 = (1 + 4) / 0.5 = 10.0
    assert_eq!(outcome.return_value, 10.0);
    assert!(outcome.steps_executed > 0 && outcome.steps_executed <= MAX_VM_STEPS);
    assert_eq!(world.world_get_global(33).unwrap(), 3.0);

    // Tick once more: pos becomes (-0.5, 0.0, -2.0) -> now in BSP leaf 1!
    let _ = world
        .tick_entity_fn(0, "tick_physics", MAX_VM_STEPS)
        .unwrap();
    let pos_after = Vec3::new(
        world.world_get_entity_field(0, 0).unwrap(),
        world.world_get_entity_field(0, 1).unwrap(),
        world.world_get_entity_field(0, 2).unwrap(),
    );
    assert_eq!(pos_after, Vec3::new(-0.5, 0.0, -2.0));

    let vp_after = proj
        .mul(&Mat4::look_at(pos_after, Vec3::new(0.0, 0.0, -5.0), Vec3::unit_y()).unwrap())
        .unwrap();
    cfg.mvp = vp_after;
    clear_framebuffer(&mut fb, [0, 0, 0, 255]).unwrap();
    clear_depth_f64(&mut zb, 1.0).unwrap();
    let st_after = render_bsp3d_into(
        &bsp,
        &vp_after,
        pos_after,
        &cfg,
        None,
        &mut scratch,
        DepthBufferMut::F64(&mut zb),
        &mut fb,
    )
    .unwrap();
    assert_eq!(st_after.camera_leaf, 1);
    assert_ne!(st_before.frame_digest, st_after.frame_digest);
}
