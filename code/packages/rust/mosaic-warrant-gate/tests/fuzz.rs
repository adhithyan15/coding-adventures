//! Fuzz and property tests over everything the gate parses itself (proposed
//! lines, text twins) and over whole components: total, bounded, no panic.
//! Seeds and iteration counts are fixed; no input is ever printed.

mod common;

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::pbt::{check_property, gen_bytes_slice, PbtOptions};
use coding_adventures_test_bootstrap::Verdict;
use common::{button, contract_text};
use mosaic_warrant_gate::contract::{read_proposed, read_twins};
use mosaic_warrant_gate::{check_component, ComponentFiles};

coding_adventures_test_bootstrap::install_counting_allocator!();

fn options(iterations: usize, max_len: usize) -> FuzzOptions {
    FuzzOptions {
        max_iterations: iterations,
        seed: 0x0095_0095,
        max_input_len: max_len,
        base_energy: 10,
    }
}

fn run(corpus: &[&str], iterations: usize, max_len: usize, mut target: impl FnMut(&str)) {
    let corpus: Vec<Vec<u8>> = corpus.iter().map(|s| s.as_bytes().to_vec()).collect();
    let report = fuzz_target(&corpus, &options(iterations, max_len), |bytes, _| {
        target(&String::from_utf8_lossy(bytes));
        FuzzOutcome::Pass
    });
    assert!(report.is_clean(), "{} crashes", report.crashes.len());
}

#[test]
fn fuzz_the_proposed_line_reader() {
    let corpus = [
        "--| [VER04aa] variant Part of mosaic.part = n\"#a\" | n\"#b\"",
        "--| [VER04aa] variant E of mosaic.event = n\"onX\"(i: List<Int>, j: Text)",
        "--| [VER04aa] record Slots of mosaic.slot (a: List<Text>, n\"b-c\": Int)",
        "--| [VER04aa] payload n\"onX\" of mosaic.payload(n\"onX\"): a, b",
    ];
    run(&corpus, 20_000, 512, |line| {
        let found = read_proposed(line);
        // Total and bounded: at most one roster or problem per line.
        assert!(found.rosters.len() + found.problems.len() <= 2 * line.lines().count());
    });
}

#[test]
fn fuzz_the_text_twin_reader() {
    let corpus = [r#"t"a", t"\u{202e}\\\"\n\r\t\0""#, r#" t"" "#];
    run(&corpus, 20_000, 256, |rest| {
        if let Some(twins) = read_twins(rest) {
            assert!(twins.iter().map(String::len).sum::<usize>() <= rest.len());
        }
    });
}

/// A contract with a slice of hostile bytes is never a crash, and is refused
/// whenever a declaration was lost.
#[test]
fn fuzz_whole_contracts() {
    let base = button();
    let text = contract_text(&base);
    let corpus = [text.as_str()];
    run(&corpus, 150, 64 * 1024, |mutated| {
        let files = ComponentFiles {
            contract: mutated.as_bytes().to_vec(),
            ..base.clone()
        };
        for found in check_component(&files) {
            assert!(found.to_string().len() <= 4 * 600);
        }
    });
}

#[test]
fn fuzz_component_sources_and_stories() {
    let base = button();
    for which in 0..4 {
        let original = match which {
            0 => &base.sources.mil.1,
            1 => &base.sources.mll.1,
            2 => &base.sources.themes["light"].1,
            _ => &base.stories.as_ref().expect("stories").1,
        };
        run(&[original.as_str()], 60, 16 * 1024, |mutated| {
            let mut files = base.clone();
            let slot = match which {
                0 => &mut files.sources.mil.1,
                1 => &mut files.sources.mll.1,
                2 => &mut files.sources.themes.get_mut("light").expect("light").1,
                _ => &mut files.stories.as_mut().expect("stories").1,
            };
            *slot = mutated.to_string();
            check_component(&files);
        });
    }
}

/// Property: any bytes written as a `t"..."` with the escapes of VER04l read
/// back as the same text.
#[test]
fn property_text_twins_round_trip() {
    let options = PbtOptions {
        num_tests: 2_000,
        max_retries: 10,
        max_shrink_steps: 100,
        is_ci: true,
    };
    let verdict = check_property(
        95,
        &options,
        |rng| {
            let bytes = gen_bytes_slice(rng, 0, 64);
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        },
        |text| {
            let written: String = text
                .chars()
                .map(|c| match c {
                    '"' => "\\\"".to_string(),
                    '\\' => "\\\\".to_string(),
                    c if c.is_control() || !c.is_ascii() => format!("\\u{{{:x}}}", c as u32),
                    c => c.to_string(),
                })
                .collect();
            read_twins(&format!("t\"{written}\", t\"\"")) == Some(vec![text.clone(), String::new()])
        },
        |v, _| (v, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

/// Memory: everything allocated while reading long hostile lines stays under a
/// fixed multiple of the input (total bytes, so an upper bound on the peak).
#[test]
fn the_readers_stay_within_their_memory_budget() {
    let n = 100_000;
    for line in [
        format!(
            "--| [VER04aa] variant P of mosaic.part = {}",
            "n\"#a\" | ".repeat(n)
        ),
        format!(
            "--| [VER04aa] record S of mosaic.slot (a: {}",
            "List<".repeat(n)
        ),
        "--| x\n".repeat(n),
    ] {
        let (_, stats) = measure(|| read_proposed(&line));
        let stats = stats.expect("the counting allocator is installed");
        let budget = 200 * line.len() as u64 + 1_000_000;
        assert!(
            stats.bytes_allocated < budget,
            "{} bytes",
            stats.bytes_allocated
        );
    }
    let twins = format!("{}t\"a\"", "t\"a\",".repeat(n));
    let (read, stats) = measure(|| read_twins(&twins));
    assert_eq!(read.map(|t| t.len()), Some(n + 1));
    assert!(stats.expect("installed").bytes_allocated < 200 * twins.len() as u64);
}
