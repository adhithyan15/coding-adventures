//! What loading really allocates (LANG110 SM18), measured, not estimated.
//!
//! The test binary installs a counting allocator, so every byte the loader asks
//! the heap for is seen. Two properties are held for inputs built to be as
//! expensive as possible:
//!
//! 1. **In proportion to the file.** Loading asks for at most a fixed multiple
//!    of the file's size.
//! 2. **Within the budget.** Whatever `LoadLimits::memory` is, loading asks for
//!    no more than that (plus a small constant), then stops with a typed limit.
//!    This is the one that matters: it says every table is charged before it
//!    grows, and none is reserved from a count the file merely claims.

mod common;

use beam_strict_machine::{load_with_limits, LoadError, LoadLimit, LoadLimits};
use coding_adventures_test_bootstrap::counting_alloc;
use common::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// What a load may allocate without charging: the chunk list and error text.
const SLACK: u64 = 16 << 10;

/// Every byte the allocator was asked for during one load, freed or not. An
/// upper bound on the peak.
fn allocated(bytes: &[u8], limits: LoadLimits) -> (Result<(), LoadError>, u64) {
    let (result, stats) = counting_alloc::measure(|| load_with_limits(bytes, limits).map(drop));
    (result, stats.expect("the counting allocator is installed").bytes_allocated)
}

struct Hostile {
    name: &'static str,
    bytes: Vec<u8>,
    /// The most bytes asked for per byte of file.
    per_byte: u64,
}

/// A module with one literal.
fn with_literal(term: &[u8]) -> Vec<u8> {
    main0(|m| {
        m.literal(term);
        m.op(MOVE, &[i(1), x(0)]);
        m.op(RETURN, &[]);
    })
}

/// `LIST_EXT` of `n` items, the items to follow.
fn list_header(n: usize) -> Vec<u8> {
    let mut out = vec![108];
    out.extend_from_slice(&(n as u32).to_be_bytes());
    out
}

/// Sixteen nested lists, each claiming as many items as there are bytes left.
/// Reserving what is claimed would cost 16 × 32 bytes per byte.
fn nested_claims(padding: usize) -> Vec<u8> {
    let mut term = Vec::new();
    for level in 0..16 {
        term.extend(list_header(padding - 8 * level));
    }
    term.resize(term.len() + padding, 106);
    with_literal(&term)
}

fn flat_nils(n: usize) -> Vec<u8> {
    let mut term = list_header(n);
    term.resize(term.len() + n + 1, 106);
    with_literal(&term)
}

/// A list of `n` different atoms.
fn distinct_atoms(n: usize) -> Vec<u8> {
    let mut term = list_header(n);
    for i in 0..n {
        let text = format!("{i:x}");
        term.extend_from_slice(&[119, text.len() as u8]);
        term.extend_from_slice(text.as_bytes());
    }
    term.push(106);
    with_literal(&term)
}

/// One byte of code each, the densest thing there is.
fn many_returns(n: usize) -> Vec<u8> {
    main0(|m| {
        m.op(MOVE, &[i(1), x(0)]);
        m.code.resize(m.code.len() + n, RETURN);
    })
}

/// A jump target, and so a checker state, every few bytes.
fn many_labels(n: u32) -> Vec<u8> {
    let mut m = Beam::new();
    m.label_count = n + LABELS * 2;
    m.function("main", 0);
    m.op(MOVE, &[i(1), x(0)]);
    for label in 0..n {
        m.op(LABEL, &[u(LABELS * 2 - 1 + label)]);
    }
    m.op(RETURN, &[]);
    m.bytes()
}

fn many_functions(n: u32) -> Vec<u8> {
    let mut m = Beam::new();
    m.label_count = 2 * n + LABELS * 2;
    for f in 0..n {
        m.function(&format!("f{f}"), 0);
        m.op(MOVE, &[i(1), x(0)]);
        m.op(RETURN, &[]);
    }
    m.bytes()
}

fn hostile() -> Vec<Hostile> {
    let case = |name, per_byte, bytes| Hostile { name, per_byte, bytes };
    vec![
        case("nested list claims", 200, nested_claims(60_000)),
        case("a flat list of nils", 200, flat_nils(200_000)),
        case("distinct literal atoms", 200, distinct_atoms(20_000)),
        case("returns", 500, many_returns(200_000)),
        case("labels", 300, many_labels(20_000)),
        case("functions", 300, many_functions(1_500)),
    ]
}

#[test]
fn loading_allocates_in_proportion_to_the_file() {
    for Hostile { name, bytes, per_byte } in hostile() {
        let (_, asked) = allocated(&bytes, LoadLimits::DEFAULT);
        let allowed = per_byte * bytes.len() as u64 + SLACK;
        assert!(asked <= allowed, "{name}: {asked} bytes for a {} byte file", bytes.len());
    }
}

#[test]
fn loading_never_allocates_past_the_budget() {
    for Hostile { name, bytes, .. } in hostile() {
        for memory in [1 << 10, 64 << 10, 1 << 20] {
            let (result, asked) = allocated(&bytes, LoadLimits { memory, ..LoadLimits::DEFAULT });
            assert!(asked <= memory as u64 + SLACK, "{name}: {asked} bytes under a budget of {memory}");
            if memory == 1 << 10 {
                assert!(matches!(result, Err(LoadError::Limit { limit: LoadLimit::Memory, .. })), "{name}: {result:?}");
            }
        }
    }
}

/// Every hostile module above is one the loader can finish with: the two tests
/// measure whole loads, not early refusals. The nested claims are refused, but
/// only after their innermost list has been read.
#[test]
fn the_hostile_modules_load_or_fail_at_the_end() {
    for Hostile { name, bytes, .. } in hostile() {
        let (result, _) = allocated(&bytes, LoadLimits::DEFAULT);
        if name == "nested list claims" {
            assert!(matches!(result, Err(LoadError::Rejected { .. })), "{name}: {result:?}");
        } else {
            assert!(result.is_ok(), "{name}: {result:?}");
        }
    }
}

/// The negative control: the measure does see a reservation made from claims.
#[test]
fn reserving_what_a_file_claims_would_be_caught() {
    let bytes = nested_claims(60_000);
    let claimed = bytes.len() / 2;
    let (_, stats) = counting_alloc::measure(|| {
        (0..16).map(|_| Vec::<[u8; 32]>::with_capacity(claimed)).collect::<Vec<_>>()
    });
    let asked = stats.expect("installed").bytes_allocated;
    assert!(asked > 200 * bytes.len() as u64 + SLACK, "{asked}");
    assert!(asked > (1 << 20) + SLACK);
}
