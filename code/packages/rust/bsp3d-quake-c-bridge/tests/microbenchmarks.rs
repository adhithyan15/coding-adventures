//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `bsp3d-quake-c-bridge`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s `CountingAllocator`:
//! - zero heap allocation in `find_bsp_leaf`
//! - zero heap allocation in `is_leaf_visible_in_pvs`
//! - zero heap allocation in steady-state `render_bsp3d_into` (front-to-back BSP
//!   traversal, PVS + frustum AABB culling, `raster3d-soft` Z-buffered perspective
//!   rasterization into caller-owned `BspRenderScratch` + `PixelContainer`)
//! - zero heap allocation in `bsp_frame_digest_fnv1a` and all 5 Warrant validators
//! - sabotage detection: an intentional allocation is caught and rejected.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Duration;

use bsp3d_quake_c_bridge::{
    bsp_frame_digest_fnv1a, clear_depth_f64, clear_framebuffer, encode_bsp3d_to_bytes,
    find_bsp_leaf, is_leaf_visible_in_pvs, parse_bsp3d_from_bytes, render_bsp3d_into,
    validate_bsp_pvs_bytes, validate_bsp_tree_bounds, validate_quakec_entity_count,
    validate_quakec_program_bounds, validate_vm_step_budget, BspRenderScratch, DepthBufferMut,
    LightRig, Mat4, PixelContainer, RasterConfig, RawBspFace, RawBspLeaf, RawBspNode, RawBspPlane,
    RawBspVertex, Vec3,
};
use coding_adventures_test_bootstrap::bench::{
    AllocCounter, BenchmarkConfig, BenchmarkHarness, BenchmarkResult, Budget,
};
use coding_adventures_test_bootstrap::counting_alloc;
use coding_adventures_test_bootstrap::manifest::{self, Json};
use coding_adventures_test_bootstrap::run::{self, Ctx, Outcome, Suite};
use coding_adventures_test_bootstrap::Verdict;

const FID_BENCH_FAIL: &str = "property-counterexample";

coding_adventures_test_bootstrap::install_counting_allocator!();

fn zero_alloc_ok(result: &BenchmarkResult) -> bool {
    result.budget_verdict.is_acceptable()
        && result.alloc_bytes_per_iter == Some(0.0)
        && !result.unchecked_hard_budgets.contains(&"alloc_bytes")
}

fn fast_bench_config(samples: usize) -> BenchmarkConfig {
    BenchmarkConfig {
        warmup_iterations: 5,
        warmup_max_duration: Duration::from_millis(1),
        min_batch_duration: Duration::from_micros(10),
        max_batch_size: 1000,
        sample_count: samples,
        seed: 0x9e37_79b9_7f4a_7c15,
    }
}

fn zero_budget() -> Budget {
    Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    }
}

fn bench_zero_alloc(name: &str, f: impl FnMut()) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(15));
    let budget = zero_budget();
    let alloc = AllocCounter::new();
    let res = harness.run_with_counter(name, &budget, &alloc, f);
    if !zero_alloc_ok(&res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            format!("{name} exceeded zero allocation budget"),
        );
    }
    Verdict::Pass
}

fn build_bench_bsp_bytes() -> Vec<u8> {
    let planes = [RawBspPlane {
        normal: [1.0, 0.0, 0.0],
        dist: 0.0,
        plane_type: 0,
    }];
    let vertices = [
        RawBspVertex {
            pos: [-0.8, -0.8, -3.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 1.0],
            rgba: [220, 120, 80, 255],
        },
        RawBspVertex {
            pos: [0.8, -0.8, -3.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 1.0],
            rgba: [80, 220, 120, 255],
        },
        RawBspVertex {
            pos: [0.0, 0.8, -3.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.5, 0.0],
            rgba: [80, 120, 220, 255],
        },
    ];
    let indices = [0, 1, 2];
    let faces = [RawBspFace {
        plane_idx: 0,
        side: 0,
        first_index: 0,
        index_count: 3,
        texture_id: 0,
        light_style: 0,
    }];
    let nodes = [RawBspNode {
        plane_idx: 0,
        children: [-1, -2],
        mins: [-2.0, -2.0, -5.0],
        maxs: [2.0, 2.0, 2.0],
        first_face: 0,
        num_faces: 0,
    }];
    let leaves = [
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
    ];
    let markfaces = [0u32];
    let pvs = [0b11u8, 0b11u8];
    encode_bsp3d_to_bytes(
        &planes, &vertices, &indices, &faces, &nodes, &leaves, &markfaces, &pvs,
    )
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_warrant_validators_zero_alloc(_ctx: &Ctx) -> Verdict {
    bench_zero_alloc("warrant_validators_zero_alloc", || {
        let _ = black_box(validate_bsp_tree_bounds(black_box(16), 32, 33));
        let _ = black_box(validate_bsp_pvs_bytes(black_box(4096)));
        let _ = black_box(validate_quakec_program_bounds(black_box(100), 10, 64, 1024));
        let _ = black_box(validate_quakec_entity_count(black_box(64)));
        let _ = black_box(validate_vm_step_budget(black_box(50_000)));
    })
}

fn check_find_leaf_and_pvs_zero_alloc(_ctx: &Ctx) -> Verdict {
    let bsp = parse_bsp3d_from_bytes(&build_bench_bsp_bytes()).expect("valid BSP");
    let pos = Vec3::new(0.5, 0.0, 0.0);
    bench_zero_alloc("find_leaf_and_pvs_zero_alloc", || {
        let leaf = find_bsp_leaf(black_box(&bsp), black_box(pos)).expect("find_bsp_leaf");
        let vis = is_leaf_visible_in_pvs(black_box(&bsp), leaf, 1).expect("pvs");
        black_box((leaf, vis));
    })
}

fn check_bsp_traversal_and_raster_zero_alloc(_ctx: &Ctx) -> Verdict {
    let bsp = parse_bsp3d_from_bytes(&build_bench_bsp_bytes()).expect("valid BSP");
    let mut scratch = BspRenderScratch::bsp_scratch_for(&bsp).expect("scratch");
    let mut fb = PixelContainer::new(48, 48);
    let mut zb = vec![1.0_f64; 48 * 48];

    let cam_pos = Vec3::new(0.25, 0.0, 0.0);
    let view = Mat4::look_at(cam_pos, Vec3::new(0.0, 0.0, -3.0), Vec3::unit_y()).unwrap();
    let proj = Mat4::perspective(std::f64::consts::FRAC_PI_3, 1.0, 0.5, 20.0).unwrap();
    let vp = proj.mul(&view).unwrap();
    let mut cfg = RasterConfig::raster_config_new(vp).unwrap();
    cfg.light = LightRig::light_rig_unlit();

    bench_zero_alloc("bsp_traversal_and_raster_zero_alloc", || {
        clear_framebuffer(black_box(&mut fb), [0, 0, 0, 255]).expect("clear_fb");
        clear_depth_f64(black_box(&mut zb), 1.0).expect("clear_zb");
        let stats = render_bsp3d_into(
            black_box(&bsp),
            black_box(&vp),
            black_box(cam_pos),
            black_box(&cfg),
            None,
            black_box(&mut scratch),
            DepthBufferMut::F64(&mut zb),
            black_box(&mut fb),
        )
        .expect("render_bsp3d_into");
        let digest = bsp_frame_digest_fnv1a(black_box(&fb));
        black_box((stats, digest));
    })
}

fn build_shared_index_bench_bsp_bytes() -> Vec<u8> {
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
    let mut indices = Vec::with_capacity(30);
    for _ in 0..10 {
        indices.extend_from_slice(&[0, 1, 2]);
    }
    let faces = vec![
        RawBspFace {
            plane_idx: 0,
            side: 0,
            first_index: 0,
            index_count: 30,
            texture_id: 0,
            light_style: 0,
        };
        50
    ];
    let nodes = [RawBspNode {
        plane_idx: 0,
        children: [-1, -2],
        mins: [-2.0, -2.0, -5.0],
        maxs: [2.0, 2.0, 2.0],
        first_face: 0,
        num_faces: 0,
    }];
    let markfaces: Vec<u32> = (0..50).collect();
    let leaves = [
        RawBspLeaf {
            contents: 0,
            vis_offset: 0,
            mins: [0.0, -2.0, -5.0],
            maxs: [2.0, 2.0, 2.0],
            first_markface: 0,
            num_markfaces: 50,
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

fn check_shared_index_bsp_zero_alloc(_ctx: &Ctx) -> Verdict {
    let bsp = parse_bsp3d_from_bytes(&build_shared_index_bench_bsp_bytes()).expect("valid BSP");
    assert_eq!(bsp.bsp_total_face_indices(), 1_500);
    let mut scratch = BspRenderScratch::bsp_scratch_for(&bsp).expect("scratch");
    let mut fb = PixelContainer::new(48, 48);
    let mut zb = vec![1.0_f64; 48 * 48];

    let cam_pos = Vec3::new(0.25, 0.0, 0.0);
    let view = Mat4::look_at(cam_pos, Vec3::new(0.0, 0.0, -3.0), Vec3::unit_y()).unwrap();
    let proj = Mat4::perspective(std::f64::consts::FRAC_PI_3, 1.0, 0.5, 20.0).unwrap();
    let vp = proj.mul(&view).unwrap();
    let mut cfg = RasterConfig::raster_config_new(vp).unwrap();
    cfg.light = LightRig::light_rig_unlit();

    bench_zero_alloc("shared_index_bsp_zero_alloc", || {
        clear_framebuffer(black_box(&mut fb), [0, 0, 0, 255]).expect("clear_fb");
        clear_depth_f64(black_box(&mut zb), 1.0).expect("clear_zb");
        let stats = render_bsp3d_into(
            black_box(&bsp),
            black_box(&vp),
            black_box(cam_pos),
            black_box(&cfg),
            None,
            black_box(&mut scratch),
            DepthBufferMut::F64(&mut zb),
            black_box(&mut fb),
        )
        .expect("render_bsp3d_into");
        assert_eq!(stats.faces_emitted, 50);
        let digest = bsp_frame_digest_fnv1a(black_box(&fb));
        black_box((stats, digest));
    })
}

fn check_sabotage_allocation_detected(_ctx: &Ctx) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(5));
    let budget = zero_budget();
    let alloc = AllocCounter::new();
    let res = harness.run_with_counter("sabotage_allocation", &budget, &alloc, || {
        let v: Vec<u8> = vec![1, 2, 3, 4];
        black_box(v);
    });

    if zero_alloc_ok(&res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "sabotage allocation was not detected by harness",
        );
    }
    Verdict::Pass
}

fn write_bench_manifest(outcomes: &[Outcome]) {
    let Some(path) = manifest::output_path("WARRANT_BENCH_OUT") else {
        return;
    };
    let mut tests: Vec<Json> = outcomes
        .iter()
        .map(|o| {
            Json::obj([
                ("id", Json::str(o.id.clone())),
                ("kind", Json::str("bench")),
                (
                    "verdict",
                    Json::str(if o.passed() { "pass" } else { "fail" }),
                ),
            ])
        })
        .collect();
    tests.sort_by_key(|t| t.render());
    let doc = Json::obj([
        ("schema", Json::str("warrant-bench-evidence-v1")),
        ("module", Json::str("bsp3d_quake_c_bridge")),
        ("hw_instruction_counters", Json::str("not-live")),
        (
            "source_sha256",
            Json::str(coding_adventures_sha256::sha256_hex(
                &manifest::source_tree_framing(
                    &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
                )
                .expect("bind bench manifest to src"),
            )),
        ),
        ("tests", Json::Arr(tests)),
    ]);
    manifest::write(&path, &doc).expect("write bench manifest");
}

fn main() {
    let mut suite = Suite::new();

    suite.add(
        "bench/alloc/counting_allocator_is_live",
        check_counting_allocator_is_live,
    );
    suite.add(
        "bench/alloc/warrant_validators_zero_alloc",
        check_warrant_validators_zero_alloc,
    );
    suite.add(
        "bench/alloc/find_leaf_and_pvs_zero_alloc",
        check_find_leaf_and_pvs_zero_alloc,
    );
    suite.add(
        "bench/alloc/bsp_traversal_and_raster_zero_alloc",
        check_bsp_traversal_and_raster_zero_alloc,
    );
    suite.add(
        "bench/alloc/shared_index_bsp_zero_alloc",
        check_shared_index_bsp_zero_alloc,
    );
    suite.add(
        "bench/alloc/sabotage_allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
