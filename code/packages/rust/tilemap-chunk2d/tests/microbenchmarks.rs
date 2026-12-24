//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `tilemap-chunk2d`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `load_chunk` / `unload_chunk` / `set_world_cell`
//! - zero heap allocation in `autotile_mask4` and `autotile_mask8`
//! - zero heap allocation in `emit_visible_tiles`
//! - zero heap allocation in `encode_chunk` and `decode_chunk`
//! - zero heap allocation in `map_digest`
//! - sabotage detection: an intentional 1-byte allocation is caught and rejected.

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
use game_render_list::RenderList;
use tilemap_chunk2d::{
    decode_chunk, encode_chunk, Chunk, ChunkedTilemap, EmitParams, TileCell, MAX_CHUNKS,
    MAX_WIRE_BYTES,
};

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
        max_batch_size: 50_000,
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
    let harness = BenchmarkHarness::new(fast_bench_config(20));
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

fn populated_map() -> ChunkedTilemap {
    let mut map = ChunkedTilemap::new(MAX_CHUNKS).expect("map");
    for cy in -2..2 {
        for cx in -2..2 {
            map.load_chunk(cx, cy).expect("load");
            for ly in 0..16 {
                for lx in 0..16 {
                    let tid = (((lx + ly) % 3) + 1) as u16;
                    map.set_cell(cx, cy, lx, ly, TileCell::new(tid, 0, 0))
                        .expect("set");
                }
            }
        }
    }
    map
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_load_unload_set_cell_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut map = ChunkedTilemap::new(MAX_CHUNKS).expect("map");
    let cell = TileCell::new(5, 1, 2);
    let mut toggle = 0_i32;

    bench_zero_alloc("load_unload_set_cell_zero_alloc", || {
        toggle = toggle.wrapping_add(1);
        let cx = toggle & 7;
        map.load_chunk(cx, 0).expect("load");
        map.set_cell(cx, 0, 4, 4, black_box(cell)).expect("set");
        let removed = map.unload_chunk(cx, 0).expect("unload");
        black_box(removed);
    })
}

fn check_autotile_zero_alloc(_ctx: &Ctx) -> Verdict {
    let map = populated_map();
    let mut wx = -16_i32;

    bench_zero_alloc("autotile_mask4_and_mask8_zero_alloc", || {
        wx = if wx >= 15 { -16 } else { wx + 1 };
        let m4 = black_box(&map).autotile_mask4(wx, 0, 1);
        let m8 = black_box(&map).autotile_mask8(wx, 0, 1);
        black_box((m4, m8));
    })
}

fn check_emit_visible_tiles_zero_alloc(_ctx: &Ctx) -> Verdict {
    let map = populated_map();
    let mut rl = RenderList::new(4096, 8).expect("rl");
    let params = EmitParams {
        viewport_x: -128,
        viewport_y: -128,
        viewport_w: 512,
        viewport_h: 512,
        tile_size: 16,
        tileset_id: 1,
        layer: 0,
        palette_bank: 0,
        base_y_sort: 0,
    };

    bench_zero_alloc("emit_visible_tiles_zero_alloc", || {
        rl.begin_frame(1, 512, 512).expect("begin");
        let rep = black_box(&map)
            .emit_visible_tiles(&mut rl, black_box(&params))
            .expect("emit");
        let frame = rl.finalize().expect("finalize");
        black_box((rep, frame.digest()));
    })
}

fn check_encode_decode_chunk_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut chunk = Chunk::new(3, -4);
    for (i, cell) in chunk.cells.iter_mut().enumerate() {
        *cell = TileCell::new(((i % 5) + 1) as u16, 1, 0);
    }
    let mut wire = [0_u8; MAX_WIRE_BYTES];
    let mut out = Chunk::new(0, 0);

    bench_zero_alloc("encode_decode_chunk_zero_alloc", || {
        let len = encode_chunk(black_box(&chunk), &mut wire).expect("encode");
        decode_chunk(&wire[..len], &mut out).expect("decode");
        black_box(out.chunk_x);
    })
}

fn check_map_digest_zero_alloc(_ctx: &Ctx) -> Verdict {
    let map = populated_map();

    bench_zero_alloc("map_digest_zero_alloc", || {
        let d = black_box(&map).map_digest();
        black_box(d);
    })
}

fn check_sabotage_allocation_detected(_ctx: &Ctx) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(5));
    let budget = zero_budget();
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
    let clean = harness.run_with_counter("clean_alloc", &budget, &counter, || {
        black_box(1u64) ^ black_box(2u64)
    });
    if !zero_alloc_ok(&clean) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "a non-allocating closure did not pass the zero-allocation budget",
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
        ("module", Json::str("tilemap_chunk2d")),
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
        "bench/arena/load_unload_set_cell_zero_alloc",
        check_load_unload_set_cell_zero_alloc,
    );
    suite.add(
        "bench/autotile/mask4_and_mask8_zero_alloc",
        check_autotile_zero_alloc,
    );
    suite.add(
        "bench/render/emit_visible_tiles_zero_alloc",
        check_emit_visible_tiles_zero_alloc,
    );
    suite.add(
        "bench/codec/encode_decode_chunk_zero_alloc",
        check_encode_decode_chunk_zero_alloc,
    );
    suite.add(
        "bench/digest/map_digest_zero_alloc",
        check_map_digest_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
