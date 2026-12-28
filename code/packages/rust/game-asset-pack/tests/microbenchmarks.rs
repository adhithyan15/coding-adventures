//! Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `game-asset-pack`.
//!
//! Proves `0` bytes of heap allocation across `clear`, `insert`, `get_by_path`,
//! `get_by_id`, `canonical_pack_digest`, `encode`, and `decode` hot loops via
//! `coding_adventures_test_bootstrap`'s `CountingAllocator`, and verifies that
//! sabotage detection rejects intentional heap allocation.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Duration;

use coding_adventures_test_bootstrap::bench::{
    AllocCounter, BenchmarkConfig, BenchmarkHarness, BenchmarkResult, Budget, BudgetVerdict,
};
use coding_adventures_test_bootstrap::counting_alloc;
use coding_adventures_test_bootstrap::manifest::{self, Json};
use coding_adventures_test_bootstrap::run::{self, Ctx, Outcome, Suite};
use coding_adventures_test_bootstrap::Verdict;
use game_asset_pack::{decode, encode, AssetKind, AssetPack};

const FID_BENCH_FAIL: &str = "property-counterexample";

coding_adventures_test_bootstrap::install_counting_allocator!();

fn zero_alloc_ok(result: &BenchmarkResult) -> bool {
    result.budget_verdict.is_acceptable()
        && result.alloc_bytes_per_iter == Some(0.0)
        && !result.unchecked_hard_budgets.contains(&"alloc_bytes")
}

fn fast_bench_config(samples: usize) -> BenchmarkConfig {
    BenchmarkConfig {
        warmup_iterations: 8,
        warmup_max_duration: Duration::from_millis(1),
        min_batch_duration: Duration::from_micros(10),
        max_batch_size: 20_000,
        sample_count: samples,
        seed: 0x4742_4C30_5500_0001,
    }
}

fn bench_zero_alloc(name: &str, f: impl FnMut()) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(15));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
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

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_pack_clear_insert_lookup_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut pack = AssetPack::new(16, 2048).unwrap();
    let payload_a = [0x11_u8; 64];
    let payload_b = [0x22_u8; 48];
    let payload_c = [0x33_u8; 32];

    bench_zero_alloc("pack_clear_insert_lookup_digest", || {
        pack.clear();
        let id_c = pack
            .insert(
                AssetKind::ShaderOrScript,
                black_box("shaders/crt.wgsl"),
                black_box(&payload_c),
            )
            .unwrap();
        let _id_a = pack
            .insert(
                AssetKind::Tilemap,
                black_box("maps/overworld.tmx"),
                black_box(&payload_a),
            )
            .unwrap();
        let id_b = pack
            .insert(
                AssetKind::Palette,
                black_box("palettes/day.pal"),
                black_box(&payload_b),
            )
            .unwrap();
        let by_path = pack.get_by_path(black_box("maps/overworld.tmx")).unwrap();
        let by_id = pack.get_by_id(black_box(&id_b)).unwrap();
        let digest = pack.canonical_pack_digest().unwrap();
        black_box((id_c, by_path.len(), by_id.path_bytes(), digest));
    })
}

fn check_encode_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut pack = AssetPack::new(16, 2048).unwrap();
    pack.insert(AssetKind::Tilemap, "maps/overworld.tmx", &[0xAA; 128])
        .unwrap();
    pack.insert(AssetKind::SpriteSheet, "sprites/hero.spr", &[0xBB; 96])
        .unwrap();
    pack.insert(AssetKind::AudioPatch, "audio/jump.pcm", &[0xCC; 64])
        .unwrap();
    let mut wire = [0_u8; 4096];

    bench_zero_alloc("gap1_encode", || {
        let n = encode(black_box(&pack), black_box(&mut wire)).unwrap();
        black_box(n);
    })
}

fn check_decode_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut src = AssetPack::new(16, 2048).unwrap();
    src.insert(AssetKind::Tilemap, "maps/overworld.tmx", &[0xAA; 128])
        .unwrap();
    src.insert(AssetKind::SpriteSheet, "sprites/hero.spr", &[0xBB; 96])
        .unwrap();
    src.insert(AssetKind::AudioPatch, "audio/jump.pcm", &[0xCC; 64])
        .unwrap();

    let mut wire = [0_u8; 4096];
    let n = encode(&src, &mut wire).unwrap();
    let wire_slice = &wire[..n];
    let mut dest = AssetPack::new(16, 2048).unwrap();

    bench_zero_alloc("gap1_decode", || {
        decode(black_box(wire_slice), black_box(&mut dest)).unwrap();
        black_box((dest.len(), dest.payload_len()));
    })
}

fn check_sabotage_allocation_detected(_ctx: &Ctx) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(5));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
    let counter = AllocCounter::new();
    let leaky = harness.run_with_counter("sabotage_alloc", &budget, &counter, || {
        black_box(Vec::<u8>::with_capacity(1))
    });
    if !matches!(
        leaky.budget_verdict,
        BudgetVerdict::Failed {
            observed: 1,
            limit: 0,
            ..
        }
    ) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "a closure allocating one byte did not fail the zero-allocation budget",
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
        ("module", Json::str("game_asset_pack")),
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
        "bench/pack/clear_insert_lookup_zero_alloc",
        check_pack_clear_insert_lookup_zero_alloc,
    );
    suite.add("bench/codec/encode_zero_alloc", check_encode_zero_alloc);
    suite.add("bench/codec/decode_zero_alloc", check_decode_zero_alloc);
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
