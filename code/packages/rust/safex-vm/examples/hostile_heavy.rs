//! # The heavy half of the hostile suite, run by hand
//!
//! Sizes too large for every test run: 10^8 bytes of input, and trees ten
//! times deeper than the test suite's. Run it with
//!
//! ```sh
//! cargo run -p safex-vm --release --example hostile_heavy
//! ```
//!
//! Each row is `HEAVY | case | outcome | time`. A panic, an abort or a stack
//! overflow is the failure; every case runs on a 64 KiB stack. Memory is not
//! measured here (the test binary `tests/hostile.rs` does that); wrap the run
//! in `/usr/bin/time -l` for the process's peak.

use safex_vm::ir::LineFamily;
use safex_vm::{CheckedPattern, Extent, Ir, Limits, NodeId, Pattern};
use std::time::Instant;

fn case(name: &str, f: impl FnOnce() -> String + Send) {
    let started = Instant::now();
    let outcome = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn_scoped(scope, f)
            .expect("a thread")
            .join()
            .expect("no panic")
    });
    println!(
        "HEAVY | {name} | {outcome} | {} ms",
        started.elapsed().as_millis()
    );
}

fn pattern(extent: Extent, f: impl FnOnce(&mut Ir) -> NodeId) -> Pattern {
    let mut ir = Ir::new();
    let root = f(&mut ir);
    ir.finish(root, extent)
}

fn outcome<T>(r: Result<T, impl std::fmt::Display>) -> String {
    match r {
        Ok(_) => "ok".into(),
        Err(e) => e.to_string(),
    }
}

fn main() {
    const BYTES: usize = 100_000_000;
    let limits = Limits {
        max_input_bytes: BYTES,
        max_decode_steps: 4 * BYTES as u64,
        max_match_steps: u64::MAX,
        max_iteration_steps: u64::MAX,
        ..Limits::default()
    };
    let text = "a".repeat(BYTES);
    let star = pattern(Extent::WholeText, |ir| {
        let a = ir.literal("a");
        ir.repeat(a, 0, None)
    });
    let star = CheckedPattern::compile(&star, limits).expect("a*");
    case("10^8 bytes, a* over the whole text", || {
        outcome(
            star.find(&text)
                .map(|m| assert_eq!(m.unwrap().span, 0..BYTES)),
        )
    });
    let lines = "\n".repeat(BYTES);
    let line = pattern(Extent::EachLine(LineFamily::Safex), |ir| ir.literal("a"));
    let line = CheckedPattern::compile(&line, limits).expect("a");
    case("10^8 empty lines, is_match", || {
        outcome(line.is_match(&lines).map(|m| assert!(!m)))
    });
    let a = pattern(Extent::Search, |ir| ir.literal("a"));
    let a = CheckedPattern::compile(&a, limits).expect("a");
    case("10^8 matches, find_all", || outcome(a.find_all(&text)));
    case("10^8 matches, split", || outcome(a.split(&text)));

    const DEEP: usize = 10_000_000;
    let wide = Limits {
        max_ast_nodes: 2 * DEEP,
        max_nesting_depth: 2 * DEEP,
        max_compile_steps: 8 * DEEP as u64,
        ..Limits::default()
    };
    let chain = pattern(Extent::Search, |ir| {
        let mut node = ir.literal("a");
        for _ in 0..DEEP {
            node = ir.seq(&[node]);
        }
        node
    });
    case("seq chain 10^7 deep", || {
        outcome(CheckedPattern::compile(&chain, wide))
    });
    let branches = pattern(Extent::Search, |ir| {
        let c: Vec<NodeId> = (0..1_000_000).map(|_| ir.literal("a")).collect();
        ir.choice(&c)
    });
    let open = Limits {
        max_instructions: 8_000_000,
        max_program_bytes: 1 << 30,
        ..wide
    };
    case("10^6 branches, everything but the checker raised", || {
        outcome(CheckedPattern::compile(&branches, open))
    });
    // The checker's worst case with its step budget a hundred times larger:
    // the byte budget still ends it.
    let optional = pattern(Extent::Search, |ir| {
        let c: Vec<NodeId> = (0..2000)
            .map(|_| {
                let a = ir.literal("a");
                ir.repeat(a, 0, Some(1))
            })
            .collect();
        ir.seq(&c)
    });
    let long = Limits {
        max_ambiguity_check_steps: 200_000_000,
        ..Limits::default()
    };
    case("a? x 2000, checker budget x 100", || {
        outcome(CheckedPattern::compile(&optional, long))
    });
}
