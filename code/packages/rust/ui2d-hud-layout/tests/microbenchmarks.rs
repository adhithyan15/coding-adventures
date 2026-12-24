//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `ui2d-hud-layout`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `HudLayout::emit_to_render_list`
//! - zero heap allocation in `MenuList::{move_up, move_down, activate}`
//! - zero heap allocation in `HudLayout::layout_digest`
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
use ui2d_hud_layout::{
    Anchor, BitmapText, HudLayout, HudWidget, LayoutBox, MenuList, MenuStyle, MeterBar, Panel,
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

fn build_sample_layout() -> HudLayout {
    let mut layout = HudLayout::new(640, 360, 16).expect("layout");
    layout
        .push_widget(HudWidget::Panel(
            LayoutBox::new(Anchor::TopLeft, 8, 8, 180, 48, 4, 0),
            Panel::new(0x1018_20FF, Some(0xFFFF_FFFF), true),
        ))
        .expect("panel");
    layout
        .push_widget(HudWidget::MeterBar(
            LayoutBox::new(Anchor::TopLeft, 16, 16, 164, 12, 0, 1),
            MeterBar::new(75, 100, 0x2222_22FF, 0x00CC_44FF, Some(0x0000_00FF), 5).expect("meter"),
        ))
        .expect("meter");
    layout
        .push_widget(HudWidget::BitmapText(
            LayoutBox::new(Anchor::TopLeft, 16, 34, 164, 12, 0, 2),
            BitmapText::new(b"HP 75/100", 1, 8, 8, 0, 0, 0xFFFF_FFFF).expect("text"),
        ))
        .expect("text");

    let mut menu = MenuList::new(
        3,
        true,
        MenuStyle {
            row_height: 14,
            bg_color_rgba: 0x1010_20FF,
            highlight_color_rgba: 0x3366_99FF,
            text_color_rgba: 0xCCCC_CCFF,
            selected_text_color_rgba: 0xFFFF_FFFF,
            font_sheet_id: 1,
            glyph_w: 8,
            glyph_h: 8,
            base_glyph_index: 0,
            palette_bank: 0,
        },
    )
    .expect("menu");
    menu.add_item(b"Resume").expect("item");
    menu.add_item(b"Options").expect("item");
    menu.add_item(b"Quit").expect("item");
    layout
        .push_widget(HudWidget::MenuList(
            LayoutBox::new(Anchor::Center, 0, 0, 140, 56, 4, 10),
            menu,
        ))
        .expect("menu widget");
    layout
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_emit_to_render_list_zero_alloc(_ctx: &Ctx) -> Verdict {
    let layout = build_sample_layout();
    let mut list = RenderList::new(256, 8).expect("list");
    let mut frame_id = 0u64;

    bench_zero_alloc("emit_to_render_list_zero_alloc", || {
        frame_id = frame_id.wrapping_add(1);
        list.begin_frame(black_box(frame_id), 640, 360)
            .expect("begin_frame");
        let count = layout
            .emit_to_render_list(black_box(&mut list))
            .expect("emit");
        let frame = list.finalize().expect("finalize");
        black_box((count, frame.digest()));
    })
}

fn check_menu_navigation_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut menu = MenuList::new(
        2,
        true,
        MenuStyle {
            row_height: 14,
            bg_color_rgba: 0x1010_20FF,
            highlight_color_rgba: 0x3366_99FF,
            text_color_rgba: 0xCCCC_CCFF,
            selected_text_color_rgba: 0xFFFF_FFFF,
            font_sheet_id: 1,
            glyph_w: 8,
            glyph_h: 8,
            base_glyph_index: 0,
            palette_bank: 0,
        },
    )
    .expect("menu");
    menu.add_item(b"A").expect("a");
    menu.add_item(b"B").expect("b");
    menu.add_item(b"C").expect("c");

    bench_zero_alloc("menu_navigation_zero_alloc", || {
        menu.move_down();
        menu.move_up();
        black_box(menu.activate());
    })
}

fn check_layout_digest_zero_alloc(_ctx: &Ctx) -> Verdict {
    let layout = build_sample_layout();

    bench_zero_alloc("layout_digest_zero_alloc", || {
        black_box(layout.layout_digest());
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
        ("module", Json::str("ui2d_hud_layout")),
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
        "bench/hud_layout/emit_to_render_list_zero_alloc",
        check_emit_to_render_list_zero_alloc,
    );
    suite.add(
        "bench/menu_list/navigation_zero_alloc",
        check_menu_navigation_zero_alloc,
    );
    suite.add(
        "bench/hud_layout/layout_digest_zero_alloc",
        check_layout_digest_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
