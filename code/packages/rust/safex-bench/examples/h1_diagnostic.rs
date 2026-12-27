//! Focused H1 diagnostics: keep the library protocol intact and make the
//! host boundary explicit here. Read only the named candidate file; pass the
//! monotonic clock to the benchmark. Output contains indices/times/usage,
//! never corpus pattern text. See `SAFEX24-h1-profiling.md` and the package
//! README for the fixed corpus identity, run order and sampling limitations.

use safex_bench::{
    clock::{Clock, Sampling},
    h1,
};
use std::time::Instant;
// Timing is supplied by the application; the reusable library owns no clock.
struct Monotonic(Instant);
impl Clock for Monotonic {
    fn now_ns(&mut self) -> u64 {
        self.0.elapsed().as_nanos().try_into().unwrap_or(u64::MAX)
    }
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("one-case") {
        let (Some(path), Some(index), Some(bytes)) = (
            args.get(2),
            args.get(3).and_then(|s| s.parse::<usize>().ok()),
            args.get(4).and_then(|s| s.parse::<usize>().ok()),
        ) else {
            eprintln!("usage: h1_diagnostic one-case FILE INDEX BYTES (0..1048576)");
            std::process::exit(2);
        };
        if args.len() != 5 || bytes > 1 << 20 {
            eprintln!("usage: h1_diagnostic one-case FILE INDEX BYTES (0..1048576)");
            std::process::exit(2);
        }
        one_case(path, index, bytes);
        return;
    }
    if args.get(1).map(String::as_str) == Some("accounting") {
        accounting();
        return;
    }
    let mode = args.get(1).map(String::as_str).unwrap_or("workloads");
    if !matches!(
        mode,
        "profile"
            | "capture-profile"
            | "focused"
            | "focused-discard"
            | "workloads"
            | "corpus"
            | "full-corpus"
    ) {
        eprintln!("usage: h1_diagnostic [one-case FILE INDEX BYTES | accounting | workloads | corpus FILE | full-corpus FILE | profile FILE | capture-profile FILE | focused FILE | focused-discard FILE]");
        std::process::exit(2);
    }
    if mode == "profile" || mode == "capture-profile" || mode.starts_with("focused") {
        profile(
            args.get(2).expect("candidate path"),
            mode.starts_with("focused"),
            mode == "focused-discard",
            mode == "capture-profile",
            args.get(3).map(String::as_str) == Some("reverse"),
        );
        return;
    }
    let corpus_mode = mode == "corpus" || mode == "full-corpus";
    let corpus: Vec<String> = if corpus_mode {
        std::fs::read_to_string(args.get(2).expect("candidate path"))
            .expect("candidate file")
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("candidate JSON"))
            .filter(|v| v["set"] == "fse18-pypi")
            .map(|v| v["pattern"].as_str().expect("pattern string").to_owned())
            .collect()
    } else {
        vec![]
    };
    if corpus_mode {
        assert_eq!(corpus.len(), 63343);
    }
    let sampling = match mode {
        "full-corpus" => Sampling {
            samples: 30,
            min_sample_ns: 100_000_000,
        },
        "corpus" => Sampling {
            samples: 5,
            min_sample_ns: 2_000_000,
        },
        _ => Sampling {
            samples: 11,
            min_sample_ns: 30_000_000,
        },
    };
    let config = h1::Config {
        sampling,
        haystack_bytes: 1 << 20,
        iteration_sizes: vec![1000, 2000, 4000, 8000, 16000],
        corpus_patterns: if corpus_mode { 200 } else { 0 },
    };
    let result = h1::run(&mut Monotonic(Instant::now()), &config, &corpus);
    println!("{}", serde_json::to_string_pretty(&result).unwrap());
}

// A stable collection boundary for external profilers. Preparation and oracle
// checks are deliberately outside. Returned-result destruction is outside too;
// instruction counts here describe the call, not a caller's entire workload.
#[inline(never)]
fn profiled_search(re: &safex_regex::RegexPattern, text: &str) -> Vec<safex_regex::RegexMatch> {
    use std::hint::black_box;
    let found = re.find_all(black_box(text)).expect("profiled SafeX search");
    black_box(found)
}

fn one_case(path: &str, index: usize, bytes: usize) {
    use safex_bench::{
        engines::{bench_options, Pike},
        inputs::hit_text,
    };
    let corpus: Vec<String> = std::fs::read_to_string(path)
        .expect("candidate file")
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("candidate JSON"))
        .filter(|v| v["set"] == "fse18-pypi")
        .map(|v| v["pattern"].as_str().expect("pattern string").to_owned())
        .collect();
    assert_eq!(
        corpus.len(),
        63343,
        "verify the historical PyPI candidate file"
    );
    let pattern = corpus.get(index).expect("corpus index");
    let text = hit_text(bytes);
    let re = safex_regex::compile(pattern, &bench_options()).expect("SafeX compilation");
    let expected = re.find_all(&text).expect("SafeX output check");
    let mut pike = Pike::new(pattern).expect("PikeVM compilation");
    assert_eq!(
        pike.find_all_captures(&text, false),
        expected,
        "full capture agreement before profiling index {index}"
    );
    let found = profiled_search(&re, &text);
    assert_eq!(
        found, expected,
        "profiled output agreement at index {index}"
    );
    println!(
        "{}",
        serde_json::json!({"index":index,"bytes":bytes,
        "groups":re.translation().slots.len(),"matches":found.len(),
        "output":"full-captures","weighted_size":re.checked().weighted_size()})
    );
}

// Ordinary small inputs exercise success and typed exhaustion independently
// from timing. This output is compared between two immutable binaries.
fn accounting() {
    use safex_bench::engines::bench_options;
    use safex_regex::{compile, CaptureMode};
    let patterns = [
        "a",
        "a|b",
        "(?:ab|ac)+d",
        "(a)(b)?",
        "[a-z]+ing",
        "[^x]*x",
        "^abc",
        "a*",
        "é+z",
        "(?:a?)*b",
        r"\ba+\b",
        r"a\b",
        r"\ba",
        r"\B",
        r"\bé+\b",
        r"a\Bb",
    ];
    let texts = [
        "", "a", "ab", "aabbd", "abcabc", "bbabbb", "ééz", "singing", "xabc", "aaab", "word", "aé",
        "éa", " a ",
    ];
    for mode in [CaptureMode::Keep, CaptureMode::Discard] {
        for pattern in patterns {
            for step_limit in [0, 1, 2, 3, 8, 32, 256, u64::MAX] {
                for decode_limit in [0, 1, 4, 64] {
                    let mut options = bench_options();
                    options.captures = mode;
                    options.limits.max_match_steps = step_limit;
                    options.limits.max_iteration_steps = step_limit;
                    options.limits.max_decode_steps = decode_limit;
                    let re = compile(pattern, &options).unwrap();
                    for text in texts {
                        let p = re.checked();
                        println!(
                            "{mode:?}|{pattern}|{text}|{step_limit}|{decode_limit}|{:?}|{:?}|{:?}",
                            p.is_match_with_usage(text),
                            p.find_with_usage(text),
                            p.find_all_with_usage(text)
                        );
                    }
                }
            }
        }
    }
    // Equality uses the separately outlined progress map as well as the
    // ordinary instruction marks. Ordinary small inputs cover both paths.
    for step_limit in [0, 1, 2, 4, 8, 16, 64] {
        let mut ir = safex_vm::Ir::new();
        let a = ir.literal("a");
        let b = ir.literal("b");
        let choice = ir.choice(&[a, b]);
        let capture = ir.capture("x", choice);
        let same = ir.same_text("x");
        let root = ir.seq(&[capture, same]);
        let limits = safex_vm::Limits {
            max_match_steps: step_limit,
            ..Default::default()
        };
        let p =
            safex_vm::CheckedPattern::compile(&ir.finish(root, safex_vm::Extent::AtStart), limits)
                .unwrap();
        for text in ["", "a", "aa", "bb", "ab", "baa"] {
            println!(
                "equality|{text}|{step_limit}|{:?}|{:?}",
                p.is_match_with_usage(text),
                p.find_with_usage(text)
            );
        }
    }
}

// Keep the existing deterministic H1 order and VM-work classifier. The six
// focused indices are disclosed slow cases, not a representative sample.
fn profile(
    path: &str,
    focused: bool,
    discard_captures: bool,
    compare_captures: bool,
    reverse_captures: bool,
) {
    use safex_bench::{
        clock::measure,
        engines::{agree, bench_options, engines, Engine, Pike},
        inputs::{hit_text, Rng},
    };
    use std::hint::black_box;
    use std::io::Write;
    let corpus: Vec<String> = std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
        .filter(|v| v["set"] == "fse18-pypi")
        .map(|v| v["pattern"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        corpus.len(),
        63343,
        "verify the historical PyPI candidate file"
    );
    let mut order: Vec<usize> = (0..corpus.len()).collect();
    let mut rng = Rng::new(0x5AFE_C0DE);
    for i in (1..order.len()).rev() {
        order.swap(i, rng.below(i + 1));
    }
    let hit = hit_text(1 << 20);
    let sampling = if focused {
        Sampling {
            samples: 17,
            min_sample_ns: 20_000_000,
        }
    } else {
        Sampling {
            samples: 5,
            min_sample_ns: 2_000_000,
        }
    };
    let mut clock = Monotonic(Instant::now());
    let (mut taken, mut tried, mut judged) = (0, 0, 0);
    let wanted = [11108, 42753, 11898, 5580, 50273, 21464];
    for index in order {
        if focused && !wanted.contains(&index) {
            continue;
        }
        if taken == if focused { wanted.len() } else { 200 } {
            break;
        }
        tried += 1;
        let pattern = &corpus[index];
        if pattern.len() > 200 {
            continue;
        }
        let Ok(mut all) = engines(pattern) else {
            continue;
        };
        taken += 1;
        let classifier = Pike::new(pattern).unwrap();
        if h1::pikevm_work(classifier.classify(), classifier.vm_bytes(&hit), hit.len()) != "vm" {
            continue;
        }
        judged += 1;
        let matches = agree(&mut all, &hit).unwrap();
        let mut options = bench_options();
        if discard_captures {
            options.captures = safex_regex::CaptureMode::Discard;
        }
        let re = safex_regex::compile(pattern, &options).unwrap();
        let spans: Vec<_> = re
            .find_all(&hit)
            .unwrap()
            .iter()
            .map(|found| (found.span.start, found.span.end))
            .collect();
        let expected_spans = all
            .iter_mut()
            .find(|engine| engine.name() == "regex-pikevm")
            .unwrap()
            .find_all(&hit)
            .unwrap();
        assert_eq!(
            spans, expected_spans,
            "capture-mode span agreement before timing"
        );
        assert_eq!(spans.len(), matches);
        if compare_captures {
            let mut pike = Pike::new(pattern).unwrap();
            let output = re.find_all(&hit).unwrap();
            assert_eq!(
                pike.find_all_captures(&hit, false),
                output,
                "full capture agreement at corpus index {index}"
            );
            assert_eq!(
                pike.find_all_captures(&hit, true),
                output,
                "fresh-cache full capture agreement at corpus index {index}"
            );
            let mut times = [0.0; 4];
            let order = if reverse_captures {
                [3, 2, 1, 0]
            } else {
                [0, 1, 2, 3]
            };
            for engine in order {
                times[engine] = measure(&mut clock, sampling, &mut || {
                    if engine == 0 {
                        black_box(re.find_all(black_box(&hit)).map_err(|e| e.to_string())?);
                    } else if engine == 3 {
                        black_box(pike.find_all(black_box(&hit))?);
                    } else {
                        black_box(pike.find_all_captures(black_box(&hit), engine == 2));
                    }
                    Ok(())
                })
                .unwrap()
                .median;
            }
            println!(
                "{}",
                serde_json::json!({"index":index,"matches":matches,
                "groups":re.translation().slots.len(),"output":"full-captures",
                "order":order,"safex_ns":times[0],"pike_reused_ns":times[1],
                "pike_fresh_ns":times[2],
                "pike_spans_ns":times[3],
                "safe_over_pike_reused":times[0]/times[1],
                "pike_fresh_over_reused":times[2]/times[1],
                "pike_captures_over_spans":times[1]/times[3]})
            );
            std::io::stdout().flush().unwrap();
            continue;
        }
        let core = measure(&mut clock, sampling, &mut || {
            black_box(
                re.checked()
                    .find_all(black_box(&hit))
                    .map_err(|e| e.to_string())?,
            );
            Ok(())
        })
        .unwrap();
        let wrapper = measure(&mut clock, sampling, &mut || {
            black_box(re.find_all(black_box(&hit)).map_err(|e| e.to_string())?);
            Ok(())
        })
        .unwrap();
        let pike = all.iter_mut().find(|e| e.name() == "regex-pikevm").unwrap();
        let baseline = measure(&mut clock, sampling, &mut || {
            black_box(pike.find_all(black_box(&hit))?);
            Ok(())
        })
        .unwrap();
        let (_, usage) = re.checked().find_all_with_usage(&hit).unwrap();
        println!(
            "{}",
            serde_json::json!({"index":index,"capture_mode":if discard_captures { "discard" } else { "keep" },"matches":matches,"groups":re.translation().slots.len(),"weighted_size":re.checked().weighted_size(),"core_ns":core.median,"wrapper_ns":wrapper.median,"pike_ns":baseline.median,"wrapper_over_core":wrapper.median/core.median,"core_over_pike":core.median/baseline.median,"wrapper_over_pike":wrapper.median/baseline.median,"usage":format!("{usage:?}")})
        );
        std::io::stdout().flush().unwrap();
    }
    assert_eq!(judged, if focused { wanted.len() } else { 49 });
    eprintln!("profile selection: {tried} tried, {taken} taken, {judged} judged; not a full H1 acceptance run");
}
