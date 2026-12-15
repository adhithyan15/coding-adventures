//! # Hostile-Input CVE Proof, Atomic Rollback & 2,000-Case Fuzz Suite (`GAME35`)
//!
//! Proves that `CWE-20`, `CWE-125`, `CWE-190`, `CWE-369`, `CWE-400`, `CWE-502`,
//! `CWE-674`, `CWE-787`, and `CWE-835` cannot trigger panics, out-of-bounds
//! accesses, infinite loops, stack overflows, or partial state corruption under
//! hostile or malformed 3D BSP and QuakeC `progs.dat` inputs.

#![forbid(unsafe_code)]

use bsp3d_quake_c_bridge::{
    clear_depth_f64, clear_framebuffer, encode_bsp3d_to_bytes, encode_quakec_to_bytes,
    find_bsp_leaf, is_leaf_visible_in_pvs, lift_quakec_to_iir, parse_bsp3d_from_bytes,
    parse_quakec_program, render_bsp3d_into, BspQuakeError, BspRenderScratch, DepthBufferMut,
    LightRig, Mat4, PixelContainer, QuakeCOpcode, QuakeCWorld, RasterConfig, RawBspFace,
    RawBspLeaf, RawBspNode, RawBspPlane, RawBspVertex, RawQuakeCFunction, RawQuakeCStatement, Vec3,
    MAX_BSP_DEPTH, MAX_INDICES, MAX_QC_ENTITIES, MAX_VM_STEPS, QC_OFS_SELF,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
}

fn minimal_valid_bsp_bytes() -> Vec<u8> {
    encode_bsp3d_to_bytes(
        &[RawBspPlane {
            normal: [1.0, 0.0, 0.0],
            dist: 0.0,
            plane_type: 0,
        }],
        &[
            RawBspVertex {
                pos: [-0.5, -0.5, -3.0],
                normal: [0.0, 0.0, 1.0],
                uv: [0.0, 1.0],
                rgba: [200, 100, 50, 255],
            },
            RawBspVertex {
                pos: [0.5, -0.5, -3.0],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 1.0],
                rgba: [50, 200, 100, 255],
            },
            RawBspVertex {
                pos: [0.0, 0.5, -3.0],
                normal: [0.0, 0.0, 1.0],
                uv: [0.5, 0.0],
                rgba: [50, 100, 200, 255],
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
    )
}

#[test]
fn hostile_bsp_rejects_cycles_overdeep_nan_normals_and_oob_lumps() {
    // 1. Short/bad magic/bad version headers
    assert_eq!(
        parse_bsp3d_from_bytes(&[]),
        Err(BspQuakeError::InvalidHeader)
    );
    assert_eq!(
        parse_bsp3d_from_bytes(&[0u8; 71]),
        Err(BspQuakeError::InvalidHeader)
    );
    let mut bad_magic = minimal_valid_bsp_bytes();
    bad_magic[0] = b'X';
    assert_eq!(
        parse_bsp3d_from_bytes(&bad_magic),
        Err(BspQuakeError::InvalidHeader)
    );
    let mut bad_ver = minimal_valid_bsp_bytes();
    bad_ver[4..8].copy_from_slice(&30u32.to_le_bytes());
    assert_eq!(
        parse_bsp3d_from_bytes(&bad_ver),
        Err(BspQuakeError::InvalidHeader)
    );

    // 2. OOB lump offset & u32::MAX overflow length
    let mut oob_lump = minimal_valid_bsp_bytes();
    oob_lump[8..12].copy_from_slice(&(u32::MAX - 4).to_le_bytes());
    oob_lump[12..16].copy_from_slice(&20u32.to_le_bytes());
    assert!(matches!(
        parse_bsp3d_from_bytes(&oob_lump),
        Err(BspQuakeError::ArithmeticOverflow | BspQuakeError::InvalidLumpBounds)
    ));

    // Lump overlapping header (< 72)
    let mut overlap_hdr = minimal_valid_bsp_bytes();
    overlap_hdr[8..12].copy_from_slice(&16u32.to_le_bytes());
    assert_eq!(
        parse_bsp3d_from_bytes(&overlap_hdr),
        Err(BspQuakeError::InvalidLumpBounds)
    );

    // 3. Zero-length, NaN, and Inf plane normals
    for bad_norm in [
        [0.0, 0.0, 0.0],
        [1e-20, 0.0, 0.0],
        [f64::NAN, 0.0, 1.0],
        [f64::INFINITY, 0.0, 0.0],
        [f64::NEG_INFINITY, 1.0, 0.0],
    ] {
        let b = encode_bsp3d_to_bytes(
            &[RawBspPlane {
                normal: bad_norm,
                dist: 0.0,
                plane_type: 0,
            }],
            &[],
            &[],
            &[],
            &[RawBspNode {
                plane_idx: 0,
                children: [-1, -1],
                mins: [-1.0, -1.0, -1.0],
                maxs: [1.0, 1.0, 1.0],
                first_face: 0,
                num_faces: 0,
            }],
            &[RawBspLeaf {
                contents: 0,
                vis_offset: -1,
                mins: [-1.0, -1.0, -1.0],
                maxs: [1.0, 1.0, 1.0],
                first_markface: 0,
                num_markfaces: 0,
            }],
            &[],
            &[],
        );
        let res = parse_bsp3d_from_bytes(&b);
        assert!(
            matches!(
                res,
                Err(BspQuakeError::ZeroLengthNormal | BspQuakeError::NonFiniteInput)
            ),
            "unexpected result for {:?}: {:?}",
            bad_norm,
            res
        );
    }

    // 4. Cyclic BSP node graphs (self-loop, 2-node cycle, and unreachable cycle)
    let self_cycle = encode_bsp3d_to_bytes(
        &[RawBspPlane {
            normal: [1.0, 0.0, 0.0],
            dist: 0.0,
            plane_type: 0,
        }],
        &[],
        &[],
        &[],
        &[RawBspNode {
            plane_idx: 0,
            children: [0, -1],
            mins: [-1.0, -1.0, -1.0],
            maxs: [1.0, 1.0, 1.0],
            first_face: 0,
            num_faces: 0,
        }],
        &[RawBspLeaf {
            contents: 0,
            vis_offset: -1,
            mins: [-1.0, -1.0, -1.0],
            maxs: [1.0, 1.0, 1.0],
            first_markface: 0,
            num_markfaces: 0,
        }],
        &[],
        &[],
    );
    assert_eq!(
        parse_bsp3d_from_bytes(&self_cycle),
        Err(BspQuakeError::CyclicBspGraph)
    );

    let two_node_cycle = encode_bsp3d_to_bytes(
        &[RawBspPlane {
            normal: [1.0, 0.0, 0.0],
            dist: 0.0,
            plane_type: 0,
        }],
        &[],
        &[],
        &[],
        &[
            RawBspNode {
                plane_idx: 0,
                children: [1, -1],
                mins: [-1.0, -1.0, -1.0],
                maxs: [1.0, 1.0, 1.0],
                first_face: 0,
                num_faces: 0,
            },
            RawBspNode {
                plane_idx: 0,
                children: [0, -1],
                mins: [-1.0, -1.0, -1.0],
                maxs: [1.0, 1.0, 1.0],
                first_face: 0,
                num_faces: 0,
            },
        ],
        &[RawBspLeaf {
            contents: 0,
            vis_offset: -1,
            mins: [-1.0, -1.0, -1.0],
            maxs: [1.0, 1.0, 1.0],
            first_markface: 0,
            num_markfaces: 0,
        }],
        &[],
        &[],
    );
    assert_eq!(
        parse_bsp3d_from_bytes(&two_node_cycle),
        Err(BspQuakeError::CyclicBspGraph)
    );

    let unreachable_cycle = encode_bsp3d_to_bytes(
        &[RawBspPlane {
            normal: [1.0, 0.0, 0.0],
            dist: 0.0,
            plane_type: 0,
        }],
        &[],
        &[],
        &[],
        &[
            RawBspNode {
                plane_idx: 0,
                children: [-1, -1],
                mins: [-1.0, -1.0, -1.0],
                maxs: [1.0, 1.0, 1.0],
                first_face: 0,
                num_faces: 0,
            },
            RawBspNode {
                plane_idx: 0,
                children: [1, -1],
                mins: [-1.0, -1.0, -1.0],
                maxs: [1.0, 1.0, 1.0],
                first_face: 0,
                num_faces: 0,
            },
        ],
        &[RawBspLeaf {
            contents: 0,
            vis_offset: -1,
            mins: [-1.0, -1.0, -1.0],
            maxs: [1.0, 1.0, 1.0],
            first_markface: 0,
            num_markfaces: 0,
        }],
        &[],
        &[],
    );
    assert_eq!(
        parse_bsp3d_from_bytes(&unreachable_cycle),
        Err(BspQuakeError::CyclicBspGraph)
    );

    // 5. Over-deep (> MAX_BSP_DEPTH = 64) tree
    let overdeep_len = MAX_BSP_DEPTH + 1;
    let mut overdeep_nodes = Vec::with_capacity(overdeep_len);
    for i in 0..overdeep_len {
        let front = if i + 1 < overdeep_len {
            (i + 1) as i32
        } else {
            -1
        };
        overdeep_nodes.push(RawBspNode {
            plane_idx: 0,
            children: [front, -1],
            mins: [-1.0, -1.0, -1.0],
            maxs: [1.0, 1.0, 1.0],
            first_face: 0,
            num_faces: 0,
        });
    }
    let overdeep_bytes = encode_bsp3d_to_bytes(
        &[RawBspPlane {
            normal: [1.0, 0.0, 0.0],
            dist: 0.0,
            plane_type: 0,
        }],
        &[],
        &[],
        &[],
        &overdeep_nodes,
        &[RawBspLeaf {
            contents: 0,
            vis_offset: -1,
            mins: [-1.0, -1.0, -1.0],
            maxs: [1.0, 1.0, 1.0],
            first_markface: 0,
            num_markfaces: 0,
        }],
        &[],
        &[],
    );
    assert_eq!(
        parse_bsp3d_from_bytes(&overdeep_bytes),
        Err(BspQuakeError::BspLimitExceeded)
    );
}

#[test]
fn hostile_bsp_render_atomic_rollback_on_err() {
    let bsp = parse_bsp3d_from_bytes(&minimal_valid_bsp_bytes()).unwrap();
    let mut fb = PixelContainer::new(16, 16);
    for (i, b) in fb.data.iter_mut().enumerate() {
        *b = ((i * 29 + 7) & 0xFF) as u8;
    }
    let fb_snapshot = fb.data.clone();
    let mut zb: Vec<f64> = (0..256).map(|i| 0.25 + (i as f64) * 1e-4).collect();
    let zb_snapshot = zb.clone();

    let vp = Mat4::mat4_identity();
    let cfg = RasterConfig::raster_config_new(vp).unwrap();

    // Undersized scratch -> ScratchTooSmall with zero buffer mutation
    let mut empty_scratch = BspRenderScratch::bsp_scratch_empty();
    let err1 = render_bsp3d_into(
        &bsp,
        &vp,
        Vec3::new(0.5, 0.0, 0.0),
        &cfg,
        None,
        &mut empty_scratch,
        DepthBufferMut::F64(&mut zb),
        &mut fb,
    );
    assert_eq!(err1, Err(BspQuakeError::ScratchTooSmall));
    assert_eq!(fb.data, fb_snapshot);
    assert_eq!(zb, zb_snapshot);

    // Non-finite camera position -> NonFiniteInput with zero buffer mutation
    let mut good_scratch = BspRenderScratch::bsp_scratch_for(&bsp).unwrap();
    let err2 = render_bsp3d_into(
        &bsp,
        &vp,
        Vec3::new(f64::NAN, 0.0, 0.0),
        &cfg,
        None,
        &mut good_scratch,
        DepthBufferMut::F64(&mut zb),
        &mut fb,
    );
    assert_eq!(err2, Err(BspQuakeError::NonFiniteInput));
    assert_eq!(fb.data, fb_snapshot);
    assert_eq!(zb, zb_snapshot);

    // OOB leaf queries
    assert_eq!(
        find_bsp_leaf(&bsp, Vec3::new(f64::INFINITY, 0.0, 0.0)),
        Err(BspQuakeError::NonFiniteInput)
    );
    assert_eq!(
        is_leaf_visible_in_pvs(&bsp, 99, 0),
        Err(BspQuakeError::IndexOutOfBounds)
    );
}

#[test]
fn hostile_quakec_infinite_loop_div0_malformed_and_atomic_rollback() {
    // 1. Infinite loop QuakeC bytecode must trip StepBudgetExceeded & rollback entity state!
    // Function "spin":
    //   0: LOAD_F(self=28, fld=29 -> 31)
    //   1: ADD_F(31, one=30 -> 31)
    //   2: ADDRESS(self=28, fld=29 -> 32)
    //   3: STOREP_F(31 -> *32)          // mutates entity[0].field[0] BEFORE looping forever!
    //   4: GOTO(0)                      // self-loop forever
    let mut globals = vec![0.0_f32; 34];
    globals[29] = 0.0; // field 0
    globals[30] = 1.0; // delta
    let spin_bytes = encode_quakec_to_bytes(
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
                c: 32,
            },
            RawQuakeCStatement {
                op: QuakeCOpcode::StorepF as u16,
                a: 31,
                b: 32,
                c: 0,
            },
            RawQuakeCStatement {
                op: QuakeCOpcode::Goto as u16,
                a: 0,
                b: 0,
                c: 0,
            },
        ],
        &[RawQuakeCFunction {
            name: "spin",
            first_statement: 0,
            stmt_count: 5,
            parm_start: 4,
            locals: 0,
            num_parms: 0,
        }],
        &globals,
    );
    let mut world = QuakeCWorld::world_from_progs(&spin_bytes, "spin", 1).unwrap();
    world.world_set_entity_field(0, 0, 42.5).unwrap();
    let err = world.tick_entity_fn(0, "spin", 250);
    assert_eq!(err, Err(BspQuakeError::StepBudgetExceeded));
    // Atomic rollback: field[0] MUST remain 42.5!
    assert_eq!(world.world_get_entity_field(0, 0), Ok(42.5));

    // Zero or over-limit step budget rejected
    assert_eq!(
        world.tick_entity_fn(0, "spin", 0),
        Err(BspQuakeError::StepBudgetExceeded)
    );
    assert_eq!(
        world.tick_entity_fn(0, "spin", MAX_VM_STEPS + 1),
        Err(BspQuakeError::StepBudgetExceeded)
    );

    // 2. Division by zero after entity mutation -> VmExecutionError + atomic rollback
    let mut div0_globals = vec![0.0_f32; 34];
    div0_globals[29] = 0.0; // field 0
    div0_globals[30] = 5.0; // non-zero numerator
    div0_globals[31] = 0.0; // zero divisor
    let div0_bytes = encode_quakec_to_bytes(
        4,
        1,
        &[
            RawQuakeCStatement {
                op: QuakeCOpcode::Address as u16,
                a: QC_OFS_SELF as i16,
                b: 29,
                c: 32,
            },
            RawQuakeCStatement {
                op: QuakeCOpcode::StorepF as u16,
                a: 30,
                b: 32,
                c: 0,
            },
            RawQuakeCStatement {
                op: QuakeCOpcode::DivF as u16,
                a: 30,
                b: 31,
                c: 33,
            },
            RawQuakeCStatement {
                op: QuakeCOpcode::Done as u16,
                a: 0,
                b: 0,
                c: 0,
            },
        ],
        &[RawQuakeCFunction {
            name: "div_zero",
            first_statement: 0,
            stmt_count: 4,
            parm_start: 4,
            locals: 0,
            num_parms: 0,
        }],
        &div0_globals,
    );
    let mut div0_world = QuakeCWorld::world_from_progs(&div0_bytes, "div0", 1).unwrap();
    div0_world.world_set_entity_field(0, 0, 99.0).unwrap();
    assert_eq!(
        div0_world.tick_entity_fn(0, "div_zero", MAX_VM_STEPS),
        Err(BspQuakeError::VmExecutionError)
    );
    assert_eq!(div0_world.world_get_entity_field(0, 0), Ok(99.0));

    // 3. Malformed progs.dat blobs
    assert_eq!(
        lift_quakec_to_iir(&[0u8; 16], "short").err(),
        Some(BspQuakeError::InvalidHeader)
    );
    // Bad opcode 0xBEEF
    let bad_op = encode_quakec_to_bytes(
        4,
        1,
        &[RawQuakeCStatement {
            op: 0xBEEF,
            a: 0,
            b: 0,
            c: 0,
        }],
        &[RawQuakeCFunction {
            name: "bad",
            first_statement: 0,
            stmt_count: 1,
            parm_start: 0,
            locals: 0,
            num_parms: 0,
        }],
        &[0.0; 4],
    );
    assert_eq!(
        lift_quakec_to_iir(&bad_op, "bad_op").err(),
        Some(BspQuakeError::InvalidOpcode)
    );
    // Out-of-bounds jump target
    let bad_jmp = encode_quakec_to_bytes(
        4,
        1,
        &[RawQuakeCStatement {
            op: QuakeCOpcode::Goto as u16,
            a: 10,
            b: 0,
            c: 0,
        }],
        &[RawQuakeCFunction {
            name: "bad_jmp",
            first_statement: 0,
            stmt_count: 1,
            parm_start: 0,
            locals: 0,
            num_parms: 0,
        }],
        &[0.0; 4],
    );
    assert_eq!(
        lift_quakec_to_iir(&bad_jmp, "bad_jmp").err(),
        Some(BspQuakeError::InvalidJumpTarget)
    );
    // Entity limit > MAX_QC_ENTITIES (512)
    let over_ent = encode_quakec_to_bytes(
        4,
        (MAX_QC_ENTITIES + 1) as u32,
        &[RawQuakeCStatement {
            op: QuakeCOpcode::Done as u16,
            a: 0,
            b: 0,
            c: 0,
        }],
        &[RawQuakeCFunction {
            name: "ok",
            first_statement: 0,
            stmt_count: 1,
            parm_start: 0,
            locals: 0,
            num_parms: 0,
        }],
        &[0.0; 4],
    );
    assert_eq!(
        parse_quakec_program(&over_ent),
        Err(BspQuakeError::EntityLimitExceeded)
    );
    assert_eq!(
        div0_world.world_set_entity_field(0, 0, f64::NAN),
        Err(BspQuakeError::NonFiniteInput)
    );
}

#[test]
fn hostile_seeded_2000_case_fuzz_campaign() {
    let mut rng = SplitMix64(0xCAFE_BABE_2026_0035);
    let valid_bsp = minimal_valid_bsp_bytes();
    let valid_qc = encode_quakec_to_bytes(
        4,
        1,
        &[
            RawQuakeCStatement {
                op: QuakeCOpcode::AddF as u16,
                a: 0,
                b: 1,
                c: 2,
            },
            RawQuakeCStatement {
                op: QuakeCOpcode::Return as u16,
                a: 2,
                b: 0,
                c: 0,
            },
        ],
        &[RawQuakeCFunction {
            name: "f",
            first_statement: 0,
            stmt_count: 2,
            parm_start: 0,
            locals: 0,
            num_parms: 0,
        }],
        &[1.0, 2.0, 0.0, 0.0],
    );

    // 1,000 mutated / arbitrary BSP payloads
    let mut bsp_rejected = 0usize;
    for case_idx in 0..1_000 {
        let mut buf = if case_idx % 4 == 0 {
            let len = rng.next_usize(256);
            (0..len).map(|_| rng.next_u64() as u8).collect::<Vec<u8>>()
        } else {
            let mut mutated = valid_bsp.clone();
            let num_flips = 1 + rng.next_usize(6);
            for _ in 0..num_flips {
                let pos = rng.next_usize(mutated.len());
                mutated[pos] ^= (rng.next_u64() & 0xFF) as u8;
            }
            if case_idx % 5 == 0 {
                let trunc = rng.next_usize(mutated.len());
                mutated.truncate(trunc);
            }
            mutated
        };
        if let Ok(bsp) = parse_bsp3d_from_bytes(&buf) {
            let _ = find_bsp_leaf(&bsp, Vec3::new(0.0, 0.0, 0.0));
        } else {
            bsp_rejected += 1;
        }
        buf.clear();
    }
    assert!(bsp_rejected > 0);

    // 1,000 mutated / arbitrary QuakeC progs.dat payloads
    let mut qc_rejected = 0usize;
    for case_idx in 0..1_000 {
        let buf = if case_idx % 4 == 0 {
            let len = rng.next_usize(256);
            (0..len).map(|_| rng.next_u64() as u8).collect::<Vec<u8>>()
        } else {
            let mut mutated = valid_qc.clone();
            let num_flips = 1 + rng.next_usize(6);
            for _ in 0..num_flips {
                let pos = rng.next_usize(mutated.len());
                mutated[pos] ^= (rng.next_u64() & 0xFF) as u8;
            }
            if case_idx % 5 == 0 {
                let trunc = rng.next_usize(mutated.len());
                mutated.truncate(trunc);
            }
            mutated
        };
        if let Ok(mut w) = QuakeCWorld::world_from_progs(&buf, "fuzz", 1) {
            let _ = w.tick_entity_fn(0, "f", 1_000);
        } else {
            qc_rejected += 1;
        }
    }
    assert!(qc_rejected > 0);
}

fn build_shared_index_bsp_bytes(tri_reps: usize, face_count: usize, markface_all: bool) -> Vec<u8> {
    let planes = [RawBspPlane {
        normal: [1.0, 0.0, 0.0],
        dist: 0.0,
        plane_type: 0,
    }];
    let vertices = [
        RawBspVertex {
            pos: [-0.5, -0.5, -3.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 1.0],
            rgba: [200, 100, 50, 255],
        },
        RawBspVertex {
            pos: [0.5, -0.5, -3.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 1.0],
            rgba: [50, 200, 100, 255],
        },
        RawBspVertex {
            pos: [0.0, 0.5, -3.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.5, 0.0],
            rgba: [50, 100, 200, 255],
        },
    ];
    let mut indices = Vec::with_capacity(tri_reps * 3);
    for _ in 0..tri_reps {
        indices.extend_from_slice(&[0, 1, 2]);
    }
    let idx_count_u32 = u32::try_from(indices.len()).expect("indices len fits u32");
    let faces = vec![
        RawBspFace {
            plane_idx: 0,
            side: 0,
            first_index: 0,
            index_count: idx_count_u32,
            texture_id: 0,
            light_style: 0,
        };
        face_count
    ];
    let nodes = [RawBspNode {
        plane_idx: 0,
        children: [-1, -2],
        mins: [-2.0, -2.0, -5.0],
        maxs: [2.0, 2.0, 2.0],
        first_face: 0,
        num_faces: 0,
    }];
    let markfaces: Vec<u32> = if markface_all {
        (0..u32::try_from(face_count).expect("face_count fits u32")).collect()
    } else {
        vec![0]
    };
    let leaf0_markfaces = u32::try_from(markfaces.len()).expect("markfaces len fits u32");
    let leaves = [
        RawBspLeaf {
            contents: 0,
            vis_offset: 0,
            mins: [0.0, -2.0, -5.0],
            maxs: [2.0, 2.0, 2.0],
            first_markface: 0,
            num_markfaces: leaf0_markfaces,
        },
        RawBspLeaf {
            contents: 0,
            vis_offset: 1,
            mins: [-2.0, -2.0, -5.0],
            maxs: [0.0, 2.0, 2.0],
            first_markface: 0,
            num_markfaces: 1,
        },
    ];
    encode_bsp3d_to_bytes(
        &planes,
        &vertices,
        &indices,
        &faces,
        &nodes,
        &leaves,
        &markfaces,
        &[0b11, 0b11],
    )
}

#[test]
fn hostile_bsp_rejects_shared_index_amplification_bomb_and_sizes_valid_shared_scratch() {
    // (a) Amplification bomb: 300 raw indices shared by 1,000 faces => 300,000 > MAX_INDICES.
    let bomb_bytes = build_shared_index_bsp_bytes(100, 1_000, false);
    const { assert!(300_000 > MAX_INDICES) };
    let err = parse_bsp3d_from_bytes(&bomb_bytes).unwrap_err();
    assert_eq!(err, BspQuakeError::BspLimitExceeded);

    // (b) Valid shared-index BSP: 30 raw indices shared by 50 faces => 1,500 total_face_indices.
    let valid_bytes = build_shared_index_bsp_bytes(10, 50, true);
    let bsp = parse_bsp3d_from_bytes(&valid_bytes).expect("shared-index BSP within MAX_INDICES");
    assert_eq!(bsp.bsp_total_face_indices(), 1_500);

    let mut scratch = BspRenderScratch::bsp_scratch_for(&bsp).expect("scratch");
    assert!(scratch.bsp_scratch_can_fit(&bsp));

    let mut fb = PixelContainer::new(48, 48);
    let mut zb = vec![1.0_f64; 48 * 48];
    clear_framebuffer(&mut fb, [0, 0, 0, 255]).expect("clear_fb");
    clear_depth_f64(&mut zb, 1.0).expect("clear_zb");

    let cam_pos = Vec3::new(0.25, 0.0, 0.0);
    let view = Mat4::look_at(cam_pos, Vec3::new(0.0, 0.0, -3.0), Vec3::unit_y()).unwrap();
    let proj = Mat4::perspective(std::f64::consts::FRAC_PI_3, 1.0, 0.5, 20.0).unwrap();
    let vp = proj.mul(&view).unwrap();
    let mut cfg = RasterConfig::raster_config_new(vp).unwrap();
    cfg.light = LightRig::light_rig_unlit();

    let stats = render_bsp3d_into(
        &bsp,
        &vp,
        cam_pos,
        &cfg,
        None,
        &mut scratch,
        DepthBufferMut::F64(&mut zb),
        &mut fb,
    )
    .expect("shared-index render succeeds without reallocation");
    assert_eq!(stats.faces_emitted, 50);
}
