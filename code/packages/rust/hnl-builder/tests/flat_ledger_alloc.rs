//! # The flat ledger is an upper bound of what `flatten()` really allocates
//!
//! [`Limits::max_flat_bytes`] is a promise: a netlist the builder accepts
//! can be flattened in no more heap than that.  The builder keeps the
//! promise by *pricing* flattening before it happens (the "flat ledger",
//! `max(E, R)` in `builder.rs`).  A price that misses an allocation is a
//! hole an attacker can drive through, so this file measures the real
//! thing.
//!
//! ## How it measures
//!
//! A counting global allocator wraps the system one and keeps two numbers:
//! the bytes live right now and the most that were ever live.  Around one
//! call to `Netlist::flatten()`:
//!
//! ```text
//!   before = live            (the finished netlist, already built)
//!   peak   = before          (reset the high-water mark)
//!   flatten()
//!   real   = peak - before   (the most flatten() ever held at once)
//! ```
//!
//! Each block is counted as the allocator really spends it: its size plus
//! an 8-byte header, rounded up to 16 and never under 32 (the same rule
//! as `cost::chunk`).  Resident-set figures (`VmHWM`) cannot do this job:
//! `flatten()` reuses memory the builder freed but the process still holds,
//! so the resident set barely moves even when flattening allocates tens of
//! megabytes.
//!
//! ## What it asserts
//!
//! The flat charge is never shown directly (it is computed inside
//! `finish()`), so the test uses the limit as a probe: build the same
//! design again with `max_flat_bytes = real - 1`.  If the charge were below
//! the real cost, that build would be accepted; it must be refused with
//! [`BuildError::TooManyFlatBytes`].
//!
//! Everything runs in ONE test function: the counter is process-wide, and
//! tests on other threads would pollute it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use gate_netlist_format::Netlist;
use hnl_builder::{BuildError, Bus, Limits, NetlistBuilder};

/// The system allocator, with a running total and a high-water mark.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// What a block of `size` bytes really costs (see the module docs).
fn chunk(size: usize) -> usize {
    ((size + 8).div_ceil(16) * 16).max(32)
}

// SAFETY: every method forwards to `System` with the caller's own pointer
// and layout, unchanged; the counters are plain atomics and never affect
// what is allocated.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let now =
                LIVE.fetch_add(chunk(layout.size()), Ordering::Relaxed) + chunk(layout.size());
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(chunk(layout.size()), Ordering::Relaxed);
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// Bytes `flatten()` held at its peak, over what was live before it ran.
fn flatten_peak(nl: &Netlist) -> usize {
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let flat = nl.flatten().expect("an accepted netlist flattens");
    let real = PEAK.load(Ordering::Relaxed) - before;
    drop(flat);
    real
}

/// Review round 4, LOW-1: one instance of a module with `k` one-bit
/// inputs, all connected to the same top-level net.  While `flatten()`
/// expands it, it holds a sorted pin-name list, a `resolved` table and one
/// bit list per connection next to the child's scope; the flat ledger
/// once priced only the scope (real/charged was 1.5).
fn many_ports(k: usize, limits: Limits) -> Result<Netlist, BuildError> {
    let mut b = NetlistBuilder::with_limits("top", limits);
    b.define_module("wide", |m| {
        for p in 0..k {
            m.input(&format!("i{p}"), 1);
        }
    });
    let x = b.input("x", 1);
    let names: Vec<String> = (0..k).map(|p| format!("i{p}")).collect();
    let conns: Vec<(&str, &Bus)> = names.iter().map(|n| (n.as_str(), &x)).collect();
    let _ = b.instance("u", "wide", &conns);
    b.finish()
}

/// A design with hierarchy and long names: `depth` nested modules, each
/// with `width`-bit ports, so prefixes grow at every level.
fn deep_chain(depth: usize, width: usize, limits: Limits) -> Result<Netlist, BuildError> {
    let mut b = NetlistBuilder::with_limits("top", limits);
    let name = |i: usize| format!("level_{i:03}_{}", "n".repeat(40));
    b.define_module(&name(0), |m| {
        let a = m.input("a", width);
        let y = m.not_bus(&a);
        m.output_bus("y", &y);
    });
    for i in 1..depth {
        let child = name(i - 1);
        b.define_module(&name(i), |m| {
            let a = m.input("a", width);
            let y = m.instance("inner", &child, &[("a", &a)]);
            m.output_bus("y", y.get("y").expect("y"));
        });
    }
    let a = b.input("a", width);
    let y = b.instance("u", &name(depth - 1), &[("a", &a)]);
    b.output_bus("y", y.get("y").expect("y"));
    b.finish()
}

/// A flat top module: `n` chained NOT cells.  No prefixes, so the
/// format's own charge E is exact and R decides; this is where the two
/// are closest to the real cost.
fn not_chain(n: usize, limits: Limits) -> Result<Netlist, BuildError> {
    let mut b = NetlistBuilder::with_limits("top", limits);
    let mut s = b.input_bit("a");
    for _ in 0..n {
        s = b.not(s);
    }
    b.output_sig("y", s);
    b.finish()
}

fn refused_just_below(
    what: &str,
    real: usize,
    build: impl Fn(Limits) -> Result<Netlist, BuildError>,
) {
    let mut limits = Limits::DEFAULT;
    limits.max_flat_bytes = real - 1;
    match build(limits) {
        Err(BuildError::TooManyFlatBytes { .. }) => {}
        other => panic!(
            "{what}: flatten() really held {real} bytes, but a flat limit of \
             {} was not refused: {:?}",
            real - 1,
            other.map(|_| "accepted")
        ),
    }
}

#[test]
fn the_flat_charge_covers_what_flatten_really_allocates() {
    for k in [1usize, 64, 4_096, 20_000] {
        let nl = many_ports(k, Limits::DEFAULT).expect("accepted at defaults");
        let real = flatten_peak(&nl);
        drop(nl);
        refused_just_below(&format!("many_ports({k})"), real, |l| many_ports(k, l));
    }
    for n in [1usize, 1_000, 20_000] {
        let nl = not_chain(n, Limits::DEFAULT).expect("accepted at defaults");
        let real = flatten_peak(&nl);
        drop(nl);
        refused_just_below(&format!("not_chain({n})"), real, |l| not_chain(n, l));
    }
    for (depth, width) in [(2, 1), (16, 8), (48, 64)] {
        let nl = deep_chain(depth, width, Limits::DEFAULT).expect("accepted at defaults");
        let real = flatten_peak(&nl);
        drop(nl);
        refused_just_below(&format!("deep_chain({depth}, {width})"), real, |l| {
            deep_chain(depth, width, l)
        });
    }
}
