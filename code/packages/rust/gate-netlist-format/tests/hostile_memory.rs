//! Peak-memory bound at the default limits, measured with a counting global
//! allocator (no dependencies). This binary holds ONE test so that nothing
//! else allocates concurrently and the peak is the operation's own.
//!
//! Round-4 review: a 2.8 MB document (100 000 width-1 nets, 80 instances) made
//! `flatten` hold 1.37 GB because only name bytes were charged. Memory is now
//! charged per net, per scope entry and per bound bit, so the byte budget is a
//! real memory bound; this test pins it.

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, Port, MAX_FLAT_BYTES,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Counting;
static CUR: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = System.alloc(l);
        if !p.is_null() {
            let now = CUR.fetch_add(l.size(), Relaxed) + l.size();
            PEAK.fetch_max(now, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l);
        CUR.fetch_sub(l.size(), Relaxed);
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        let q = System.realloc(p, l, new);
        if !q.is_null() {
            if new >= l.size() {
                let now = CUR.fetch_add(new - l.size(), Relaxed) + (new - l.size());
                PEAK.fetch_max(now, Relaxed);
            } else {
                CUR.fetch_sub(l.size() - new, Relaxed);
            }
        }
        q
    }
}
#[global_allocator]
static A: Counting = Counting;

fn peak_of<T>(f: impl FnOnce() -> T) -> (usize, T) {
    let base = CUR.load(Relaxed);
    PEAK.store(base, Relaxed);
    let r = f();
    (PEAK.load(Relaxed).saturating_sub(base), r)
}

/// The stated bound: well inside the 256 MB acceptance bar.
const BOUND: usize = 256 * 1_000_000;

fn netlist(top: &str, mods: Vec<Module>) -> Netlist {
    let mut nl = Netlist::new(top);
    for m in mods {
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

#[test]
fn peak_heap_stays_within_the_stated_bound_at_the_limits() {
    // The charged budget itself is a bound on what flatten may hold.
    assert!((MAX_FLAT_BYTES as usize) < BOUND);

    // 1. the reviewer's shape: N width-1 nets per instance, many instances
    for (nets, inst) in [(100_000usize, 80usize), (20_000, 20), (1, 90_000)] {
        let mut m = Module::new("m");
        for i in 0..nets {
            m.nets.push(Net::new(format!("n{i}"), 1));
        }
        let mut t = Module::new("t");
        for i in 0..inst {
            t.instances.push(Instance::new(format!("u{i}"), "m"));
        }
        let nl = netlist("t", vec![m, t]);
        let (peak, _) = peak_of(|| nl.flatten());
        assert!(peak < BOUND, "{nets} nets x {inst}: peak {peak} bytes");
    }

    // 2. wide nets and wide ports
    {
        let mut m = Module::new("m");
        m.nets.push(Net::new("bus", 4096));
        let mut t = Module::new("t");
        for i in 0..300 {
            t.instances.push(Instance::new(format!("u{i}"), "m"));
        }
        let nl = netlist("t", vec![m, t]);
        let (peak, _) = peak_of(|| nl.flatten());
        assert!(peak < BOUND, "wide nets: peak {peak}");
    }

    // 3. cells near MAX_FLAT_CELLS through hierarchy: success, within bound
    {
        let mut leaf = Module::new("leaf");
        leaf.ports.push(Port::new("a", Direction::Input, 1));
        leaf.nets.push(Net::new("w", 1000));
        for k in 0..1000u32 {
            leaf.instances.push(
                Instance::new(format!("g{k}"), "BUF")
                    .connect("A", NetSlice::single("a", 0))
                    .connect("Y", NetSlice::single("w", k)),
            );
        }
        let mut t = Module::new("t");
        t.ports.push(Port::new("a", Direction::Input, 1));
        for k in 0..99 {
            t.instances.push(
                Instance::new(format!("u{k}"), "leaf").connect("a", NetSlice::single("a", 0)),
            );
        }
        let nl = netlist("t", vec![leaf, t]);
        let (peak, flat) = peak_of(|| nl.flatten());
        assert!(flat.is_ok(), "99 000 cells must flatten");
        assert!(peak < BOUND, "99k cells: peak {peak}");
        let flat = flat.unwrap();
        let (peak, _) = peak_of(|| flat.to_json().unwrap());
        assert!(peak < BOUND, "to_json: peak {peak}");
        let (peak, r) = peak_of(|| flat.validate());
        assert!(peak < BOUND, "validate: peak {peak}");
        assert!(r.errors.len() <= 1001);
    }

    // 4. validate: R3 flood and a module at the bit limit
    {
        let mut m = Module::new("m");
        for i in 0..200_000 {
            m.ports
                .push(Port::new(format!("o{i}"), Direction::Output, 1));
        }
        m.ports.push(Port::new("i", Direction::Input, 1));
        let mut t = Module::new("t");
        for i in 0..100_000 {
            t.instances.push(Instance::new(format!("u{i}"), "m"));
        }
        let nl = netlist("t", vec![m, t]);
        let (peak, r) = peak_of(|| nl.validate());
        assert!(peak < BOUND, "R3 flood: peak {peak}");
        assert!(r.errors.len() <= 1001);
    }

    // 5. round 5: the worst ACCEPTED parameter shape (64 parameters with
    //    256-byte keys and values) times as many copies as the budget allows
    //    (success), and times too many (limit error); then to_json of the
    //    result and a from_json of the text.
    for copies in [1_000usize, 3_000] {
        let mut leaf = Module::new("leaf");
        let mut g = Instance::new("g", "CONST_0");
        for k in 0..64 {
            g.parameters.insert(
                format!("{k:0>256}"),
                coding_adventures_bounded_json::json!("v".repeat(256)),
            );
        }
        leaf.instances.push(g);
        let mut t = Module::new("t");
        for c in 0..copies {
            t.instances.push(Instance::new(format!("u{c}"), "leaf"));
        }
        let nl = netlist("t", vec![leaf, t]);
        let (peak, flat) = peak_of(|| nl.flatten());
        assert!(peak < BOUND, "{copies} param copies: flatten peak {peak}");
        assert_eq!(flat.is_ok(), copies == 1_000);
        if let Ok(flat) = flat {
            let (peak, text) = peak_of(|| flat.to_json().unwrap());
            assert!(peak < BOUND, "param to_json peak {peak}");
            let (peak, _) = peak_of(|| Netlist::from_json(&text));
            assert!(peak < BOUND, "param from_json peak {peak}");
        }
    }

    // 6. round 7: the flat NAME is stored several times (copy, used-names set,
    //    counter map on a clash) and a connection stores the RESOLVED net name,
    //    which can be an ancestor's long net. Both used to be under-charged by
    //    2-3x (306-370 MB RSS). Measured as counted heap AND, on Linux, as
    //    peak RSS, which sees malloc chunk rounding.
    let long = "a".repeat(256);
    // 6a. deep prefix: 63 levels of 256-byte instance names, K short-named
    //     CONST_0 cells at the leaf, distinct and paired (clashing) names
    for (cells, dup) in [(8_100usize, false), (8_100, true), (8_200, false)] {
        let mut mods = Vec::new();
        for lvl in 0..63 {
            let mut m = Module::new(format!("m{lvl}"));
            m.instances
                .push(Instance::new(long.clone(), format!("m{}", lvl + 1)));
            mods.push(m);
        }
        let mut leaf = Module::new("m63");
        for k in 0..cells {
            let n = if dup { k / 2 } else { k };
            leaf.instances
                .push(Instance::new(format!("c{n}"), "CONST_0"));
        }
        mods.push(leaf);
        let nl = netlist("m0", mods);
        let (peak, rss, r) = peak_with_rss(|| nl.flatten());
        assert!(peak < BOUND, "deep prefix {cells} dup={dup}: heap {peak}");
        assert!(rss < BOUND, "deep prefix {cells} dup={dup}: RSS {rss}");
        assert!(r.is_err(), "these shapes sit over the byte budget");
    }
    // 6b. long parent net bound through a 1-byte port into many DFF_RS cells
    for (copies, cells) in [(850usize, 99usize), (99, 850)] {
        let mut m = Module::new("m");
        m.ports.push(Port::new("a", Direction::Input, 1));
        for k in 0..cells {
            let mut g = Instance::new(format!("{k:0>256}"), "DFF_RS");
            for pin in ["D", "CLK", "R", "S", "Q"] {
                g = g.connect(pin, NetSlice::single("a", 0));
            }
            m.instances.push(g);
        }
        let mut t = Module::new("t");
        t.nets.push(Net::new(long.clone(), 1));
        for k in 0..copies {
            t.instances.push(
                Instance::new(format!("u{k}"), "m").connect("a", NetSlice::single(long.clone(), 0)),
            );
        }
        let nl = netlist("t", vec![m, t]);
        let (peak, rss, _r) = peak_with_rss(|| nl.flatten());
        assert!(peak < BOUND, "long net {copies}x{cells}: heap {peak}");
        assert!(rss < BOUND, "long net {copies}x{cells}: RSS {rss}");
    }

    // 7. round 8: module-count padding. 360 000 empty modules (4 MB of JSON)
    //    used to parse into ~108 MB and make validate/flatten build a pin
    //    table per module; now refused while reading. The largest ACCEPTED
    //    padding (MAX_MODULES) and a 60 000-instance junk module are bounded.
    {
        let pad = |n: usize, junk: usize| {
            let mut mods = vec![r#""t":{"instances":[{"name":"c","type":"CONST_0"}]}"#.to_string()];
            for i in 0..n {
                mods.push(format!(r#""{i:x}":{{}}"#));
            }
            if junk > 0 {
                let j: Vec<String> = (0..junk)
                    .map(|_| r#"{"name":"a","type":"b"}"#.to_string())
                    .collect();
                mods.push(format!(r#""junk":{{"instances":[{}]}}"#, j.join(",")));
            }
            format!(
                r#"{{"format":"HNL","top":"t","modules":{{{}}}}}"#,
                mods.join(",")
            )
        };
        for (n, junk, should_parse) in [
            (360_000usize, 0usize, false),
            (229_400, 60_000, false),
            (4_000, 0, true),
            (4_000, 60_000, true),
        ] {
            let text = pad(n, junk);
            assert!(text.len() <= gate_netlist_format::MAX_JSON_BYTES);
            let (peak, rss, r) = peak_with_rss(|| Netlist::from_json(&text));
            assert_eq!(r.is_ok(), should_parse, "pad {n} junk {junk}");
            assert!(peak < BOUND && rss < BOUND, "pad parse: {peak} / {rss}");
            if let Ok(nl) = r {
                let (peak, rss, rep) = peak_with_rss(|| nl.validate());
                assert!(peak < BOUND && rss < BOUND, "pad validate: {peak} / {rss}");
                assert!(rep.errors.len() <= 1001);
                let (peak, rss, _) = peak_with_rss(|| nl.flatten());
                assert!(peak < BOUND && rss < BOUND, "pad flatten: {peak} / {rss}");
            }
        }
    }
}

/// Like `peak_of`, plus the peak resident set in bytes (Linux VmHWM after a
/// reset; 0 where /proc is unavailable, which then skips the RSS assertion).
fn peak_with_rss<T>(f: impl FnOnce() -> T) -> (usize, usize, T) {
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let (peak, r) = peak_of(f);
    let kb: usize = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0);
    (peak, kb * 1024, r)
}
