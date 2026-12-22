//! Worst case at the limits: builds hostile shapes scaled up to the default
//! limits and prints, for each public operation, the time and the peak heap
//! memory (a counting global allocator; no dependencies).
//!
//! ```sh
//! cargo run --release -p gate-netlist-format --example worst_case
//! ```
//!
//! The README's "Worst case at the limits" table is this output. The bar is
//! 2 s and 256 MB per operation in a release build.

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, Port, MAX_FLAT_CELLS, MAX_JSON_BYTES,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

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

/// Peak resident set (VmHWM, kB) of the last `measure`; 0 where unavailable.
static LAST_RSS_KB: AtomicUsize = AtomicUsize::new(0);

/// Reset the kernel's RSS high-water mark (Linux only; ignored elsewhere).
fn reset_hwm() {
    let _ = std::fs::write("/proc/self/clear_refs", "5");
}

/// Current VmHWM in kB, or 0 when /proc is unavailable.
fn read_hwm_kb() -> usize {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0)
}

/// Run `f`, return (seconds, peak counted heap bytes above the level when it
/// started). Peak RSS is recorded too: the counting allocator cannot see
/// malloc chunk rounding or fragmentation, RSS can.
fn measure<T>(f: impl FnOnce() -> T) -> (f64, usize, T) {
    let base = CUR.load(Relaxed);
    PEAK.store(base, Relaxed);
    reset_hwm();
    let t = Instant::now();
    let r = f();
    let secs = t.elapsed().as_secs_f64();
    LAST_RSS_KB.store(read_hwm_kb(), Relaxed);
    (secs, PEAK.load(Relaxed).saturating_sub(base), r)
}

fn row(op: &str, shape: &str, secs: f64, peak: usize, note: &str) {
    let mb = peak as f64 / 1e6;
    let kb = LAST_RSS_KB.load(Relaxed);
    let rss_mb = kb as f64 * 1024.0 / 1e6;
    let rss = if kb == 0 {
        "n/a".to_string()
    } else {
        format!("{rss_mb:.0} MB")
    };
    let bar = if secs <= 2.0 && mb <= 256.0 && rss_mb <= 256.0 {
        ""
    } else {
        " **OVER**"
    };
    println!("| {op} | {shape} | {secs:.2} s | {mb:.0} MB | {rss} |{note}{bar} |");
}

fn netlist(top: &str, mods: Vec<Module>) -> Netlist {
    let mut nl = Netlist::new(top);
    for m in mods {
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

fn all(net: &str, n: u32) -> NetSlice {
    NetSlice {
        net: net.into(),
        bits: (0..n).collect(),
    }
}

fn buf(name: String, a: NetSlice, y: NetSlice) -> Instance {
    Instance::new(name, "BUF").connect("A", a).connect("Y", y)
}

/// `hub(n)`: every one of n input bits reaches every one of n output bits.
fn hub(n: u32) -> Module {
    let mut m = Module::new("big");
    m.ports.push(Port::new("i", Direction::Input, n));
    m.ports.push(Port::new("o", Direction::Output, n));
    m.nets.push(Net::new("h", n));
    for k in 0..n {
        let a = if k == 0 {
            NetSlice::single("i", 0)
        } else {
            NetSlice::single("h", k - 1)
        };
        m.instances.push(
            Instance::new(format!("x{k}"), "XOR2")
                .connect("A", a)
                .connect("B", NetSlice::single("i", (k + 1).min(n - 1)))
                .connect("Y", NetSlice::single("h", k)),
        );
        m.instances.push(buf(
            format!("f{k}"),
            NetSlice::single("h", n - 1),
            NetSlice::single("o", k),
        ));
    }
    m
}

fn main() {
    println!("| Operation | Shape | Time | Peak heap (counted) | Peak RSS | Result |");
    println!("|---|---|---|---|---|---|");

    // ---- from_json -------------------------------------------------------
    {
        // dense document filling MAX_JSON_BYTES with built-in instances
        let mut s = String::from(
            r#"{"top":"t","modules":{"t":{"ports":[{"name":"a","dir":"input","width":1}],"nets":[{"name":"y","width":1}],"instances":["#,
        );
        let mut k = 0;
        while s.len() < MAX_JSON_BYTES - 200 {
            if k > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                r#"{{"name":"g{k}","type":"BUF","connections":{{"A":{{"net":"a","bits":[0]}},"Y":{{"net":"y","bits":[0]}}}}}}"#
            ));
            k += 1;
        }
        s.push_str("]}}}");
        let (t, p, r) = measure(|| Netlist::from_json(&s));
        row(
            "from_json",
            &format!("{} B document of {k} instances", s.len()),
            t,
            p,
            &format!(" {}", if r.is_ok() { "ok" } else { "limit error" }),
        );
        let big = format!("{s}{}", " ".repeat(MAX_JSON_BYTES));
        let (t, p, r) = measure(|| Netlist::from_json(&big));
        row(
            "from_json",
            "document over `MAX_JSON_BYTES`",
            t,
            p,
            &format!(" {}", if r.is_err() { "refused" } else { "?" }),
        );
        // a document of 4 MiB of nested-looking junk
        let deep = "[".repeat(MAX_JSON_BYTES - 10);
        let (t, p, r) = measure(|| Netlist::from_json(&deep));
        row(
            "from_json",
            "4 MiB of `[` (nesting)",
            t,
            p,
            &format!(" {}", if r.is_err() { "refused" } else { "?" }),
        );
        // maximum-width ports
        let mut s = String::from(r#"{"top":"t","modules":{"t":{"ports":["#);
        let mut k = 0;
        while s.len() < MAX_JSON_BYTES - 200 {
            if k > 0 {
                s.push(',');
            }
            s.push_str(&format!(r#"{{"name":"p{k}","dir":"input","width":4096}}"#));
            k += 1;
        }
        s.push_str("]}}}");
        let (t, p, r) = measure(|| Netlist::from_json(&s));
        row(
            "from_json",
            &format!("{k} ports of width 4096 (bit limit)"),
            t,
            p,
            &format!(" {}", if r.is_err() { "refused" } else { "?" }),
        );
    }

    // ---- validate --------------------------------------------------------
    {
        // R3 attack: P output ports, N bare instances (4 MiB of JSON ~ 60k/30k)
        for (p_out, n) in [(60_000usize, 30_000usize), (200_000, 100_000)] {
            let mut m = Module::new("m");
            for i in 0..p_out {
                m.ports
                    .push(Port::new(format!("o{i}"), Direction::Output, 1));
            }
            m.ports.push(Port::new("i", Direction::Input, 1));
            let mut t = Module::new("t");
            for i in 0..n {
                t.instances.push(Instance::new(format!("u{i}"), "m"));
            }
            let nl = netlist("t", vec![m, t]);
            let (s, p, r) = measure(|| nl.validate());
            row(
                "validate",
                &format!("R3: {p_out} output ports x {n} bare instances"),
                s,
                p,
                &format!(" {} errors", r.errors.len()),
            );
        }
        // b.json shape: N BUFs with 246-character port names, one bare instance
        {
            let n = 3_500usize;
            let pad = "x".repeat(240);
            let mut m = Module::new("m");
            for i in 0..n {
                m.ports
                    .push(Port::new(format!("i{i}{pad}"), Direction::Input, 1));
            }
            for i in 0..n {
                m.ports
                    .push(Port::new(format!("o{i}{pad}"), Direction::Output, 1));
            }
            for i in 0..n {
                m.instances.push(buf(
                    format!("b{i}"),
                    NetSlice::single(format!("i{i}{pad}"), 0),
                    NetSlice::single(format!("o{i}{pad}"), 0),
                ));
            }
            let mut t = Module::new("t");
            t.instances.push(Instance::new("u", "m"));
            let nl = netlist("t", vec![m, t]);
            let (s, p, _) = measure(|| nl.validate());
            row(
                "validate",
                &format!("summary scan: {n} long-named in/out ports (4 MiB of JSON)"),
                s,
                p,
                "",
            );
            let (s, p, _) = measure(|| nl.to_json().unwrap());
            row("to_json", "the same netlist", s, p, "");
        }
        // big summaries, bare / output-only / input-only / fully connected
        let n = 400u32;
        for (what, count) in [
            ("bare", 20_000usize),
            ("output only", 20_000),
            ("input only", 20_000),
            ("fully connected", 60),
        ] {
            let mut t = Module::new("t");
            t.ports.push(Port::new("a", Direction::Input, n));
            for k in 0..count {
                let mut u = Instance::new(format!("u{k}"), "big");
                if what == "output only" || what == "fully connected" {
                    t.nets.push(Net::new(format!("y{k}"), n));
                    u = u.connect("o", all(&format!("y{k}"), n));
                }
                if what == "input only" || what == "fully connected" {
                    u = u.connect("i", all("a", n));
                }
                t.instances.push(u);
            }
            let nl = netlist("t", vec![hub(n), t]);
            let (s, p, r) = measure(|| nl.validate());
            row(
                "validate",
                &format!("160k-pair summary, {count} {what} instances"),
                s,
                p,
                &format!(" {} errors, {} warnings", r.errors.len(), r.warnings.len()),
            );
        }
        // cells at the limit, flat and hierarchical
        {
            let mut t = Module::new("t");
            t.ports.push(Port::new("a", Direction::Input, 1));
            t.nets.push(Net::new("w", MAX_FLAT_CELLS as u32 / 25 + 1));
            for k in 0..MAX_FLAT_CELLS as u32 {
                t.instances.push(buf(
                    format!("g{k}"),
                    NetSlice::single("a", 0),
                    NetSlice::single("w", k % (MAX_FLAT_CELLS as u32 / 25)),
                ));
            }
            let nl = netlist("t", vec![t]);
            let (s, p, r) = measure(|| nl.validate());
            row(
                "validate",
                &format!("{MAX_FLAT_CELLS} cells in one module, 25 drivers per net"),
                s,
                p,
                &format!(" {} errors", r.errors.len()),
            );
        }
        // declared bits at the limit: 1M bits in one module + long chain
        {
            let mut t = Module::new("t");
            t.ports.push(Port::new("a", Direction::Input, 1));
            for k in 0..244 {
                t.nets.push(Net::new(format!("n{k}"), 4096));
            }
            let nl = netlist("t", vec![t]);
            let (s, p, _) = measure(|| nl.validate());
            row(
                "validate",
                "999 424 declared bits (limit 1 000 000), no cells",
                s,
                p,
                "",
            );
        }
        // 100k-cell combinational chain: longest graph walk
        {
            let n = 100_000u32;
            let mut t = Module::new("t");
            t.ports.push(Port::new("a", Direction::Input, 1));
            t.nets.push(Net::new("c", 4096));
            // chain through 4096-wide net repeated: g_k: c[k%4096] -> c[(k+1)%4096]
            for k in 0..n {
                t.instances.push(buf(
                    format!("g{k}"),
                    NetSlice::single("c", k % 4096),
                    NetSlice::single("c", (k + 1) % 4096),
                ));
            }
            let nl = netlist("t", vec![t]);
            let (s, p, r) = measure(|| nl.validate());
            row(
                "validate",
                "100 000 cells forming 4096-node cycles and multi-driver bits",
                s,
                p,
                &format!(" {} errors", r.errors.len()),
            );
        }
    }

    // ---- flatten and to_json ---------------------------------------------
    {
        // 100k leaf cells through hierarchy: 100 instances x 1000 cells
        let mut leaf = Module::new("leaf");
        leaf.ports.push(Port::new("a", Direction::Input, 1));
        leaf.nets.push(Net::new("w", 1000));
        for k in 0..1000u32 {
            leaf.instances.push(buf(
                format!("g{k}"),
                NetSlice::single("a", 0),
                NetSlice::single("w", k),
            ));
        }
        let mut t = Module::new("t");
        t.ports.push(Port::new("a", Direction::Input, 1));
        for k in 0..99 {
            t.instances.push(
                Instance::new(format!("u{k}"), "leaf").connect("a", NetSlice::single("a", 0)),
            );
        }
        let nl = netlist("t", vec![leaf, t]);
        let (s, p, r) = measure(|| nl.flatten());
        let flat = r.unwrap();
        row(
            "flatten",
            "99 000 cells, 99 x 1000-cell leaf (cells ~ limit)",
            s,
            p,
            "",
        );
        let (s, p, j) = measure(|| flat.to_json().unwrap());
        row(
            "to_json",
            &format!("the flattened 99 000-cell netlist ({} B)", j.len()),
            s,
            p,
            "",
        );
        let (s, p, _) = measure(|| flat.validate());
        row("validate", "the flattened 99 000-cell netlist", s, p, "");
    }
    {
        // reviewer's net-memory shape scaled: N width-1 nets per instance
        for (nets, inst) in [(100_000usize, 80usize), (20_000, 20)] {
            let mut m = Module::new("m");
            for i in 0..nets {
                m.nets.push(Net::new(format!("n{i}"), 1));
            }
            let mut t = Module::new("t");
            for i in 0..inst {
                t.instances.push(Instance::new(format!("u{i}"), "m"));
            }
            let nl = netlist("t", vec![m, t]);
            let (s, p, r) = measure(|| nl.flatten());
            row(
                "flatten",
                &format!("{nets} width-1 nets x {inst} instances"),
                s,
                p,
                &format!(" {}", if r.is_ok() { "ok" } else { "limit error" }),
            );
        }
        // wide nets: 4096-bit nets x many instances (bit budget)
        {
            let mut m = Module::new("m");
            m.nets.push(Net::new("bus", 4096));
            let mut t = Module::new("t");
            for i in 0..300 {
                t.instances.push(Instance::new(format!("u{i}"), "m"));
            }
            let nl = netlist("t", vec![m, t]);
            let (s, p, r) = measure(|| nl.flatten());
            row(
                "flatten",
                "4096-bit net x 300 instances (bit budget)",
                s,
                p,
                &format!(" {}", if r.is_ok() { "ok" } else { "limit error" }),
            );
        }
        // wide rebinding: 4096-bit ports passed down 64 levels
        {
            let depth = 64;
            let mut mods = Vec::new();
            for k in 0..depth {
                let mut m = Module::new(format!("c{k}"));
                m.ports.push(Port::new("p", Direction::Input, 4096));
                if k + 1 < depth {
                    for j in 0..2 {
                        m.instances.push(
                            Instance::new(format!("u{j}"), format!("c{}", k + 1))
                                .connect("p", all("p", 4096)),
                        );
                    }
                }
                mods.push(m);
            }
            let nl = netlist("c0", mods);
            let (s, p, r) = measure(|| nl.flatten());
            row(
                "flatten",
                "64 levels x 2 children x 4096-bit port (work budget)",
                s,
                p,
                &format!(" {}", if r.is_ok() { "ok" } else { "limit error" }),
            );
        }
        // names: 64-deep chain, 250-byte names, 20k leaf instances
        {
            let depth = 60;
            let mut mods = Vec::new();
            for k in 0..depth {
                let mut m = Module::new(format!("c{k}"));
                m.ports.push(Port::new("a", Direction::Input, 1));
                if k + 1 < depth {
                    m.instances.push(
                        Instance::new(format!("{k:0>250}"), format!("c{}", k + 1))
                            .connect("a", NetSlice::single("a", 0)),
                    );
                } else {
                    for j in 0..20_000 {
                        m.instances.push(Instance::new(format!("e{j}"), "empty"));
                    }
                }
                mods.push(m);
            }
            mods.push(Module::new("empty"));
            let nl = netlist("c0", mods);
            let (s, p, r) = measure(|| nl.flatten());
            row(
                "flatten",
                "60 levels of 250-byte names, 20k user instances at the bottom",
                s,
                p,
                &format!(" {}", if r.is_ok() { "ok" } else { "limit error" }),
            );
        }
        // parameters: the worst accepted shape (64 x 256-byte key and value)
        // cloned per leaf, at the copy count the budget allows and past it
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
            for k in 0..copies {
                t.instances.push(Instance::new(format!("u{k}"), "leaf"));
            }
            let nl = netlist("t", vec![leaf, t]);
            let (s, p, r) = measure(|| nl.flatten());
            row(
                "flatten",
                &format!("64 params x 256 B key+value per leaf x {copies} instances"),
                s,
                p,
                &format!(" {}", if r.is_ok() { "ok" } else { "limit error" }),
            );
            if let Ok(flat) = r {
                let (s, p, text) = measure(|| flat.to_json().unwrap());
                row(
                    "to_json",
                    "the flattened parameter netlist",
                    s,
                    p,
                    &format!(" {} B", text.len()),
                );
            }
        }
        // parameters: a document of 100 000 small parameters (the total cap)
        {
            let mut t = Module::new("t");
            for k in 0..1_562 {
                let mut g = Instance::new(format!("g{k}"), "CONST_0");
                for q in 0..64 {
                    g.parameters
                        .insert(format!("p{q}"), coding_adventures_bounded_json::json!(q));
                }
                t.instances.push(g);
            }
            let nl = netlist("t", vec![t]);
            let text = nl.to_json().unwrap();
            let (s, p, r) = measure(|| Netlist::from_json(&text));
            row(
                "from_json",
                &format!("{} B of small parameters, 100k total", text.len()),
                s,
                p,
                &format!(" {}", if r.is_ok() { "ok" } else { "refused" }),
            );
        }
        // round 6 (poc6): many DFF_RS cells with small parameters, copied by
        // hierarchy; the per-clone charges must cover real allocator cost
        for (nparams, cells, copies) in [(15usize, 6_600usize, 30usize), (29, 1, 45_000)] {
            let mut leaf = Module::new("m");
            leaf.ports.push(Port::new("a", Direction::Input, 1));
            for c in 0..cells {
                let mut g = Instance::new(format!("c{c}"), "DFF_RS");
                for pin in ["D", "CLK", "R", "S", "Q"] {
                    g = g.connect(pin, NetSlice::single("a", 0));
                }
                for k in 0..nparams {
                    g.parameters.insert(
                        format!("{}", (b'A' + k as u8) as char),
                        coding_adventures_bounded_json::json!("v"),
                    );
                }
                leaf.instances.push(g);
            }
            let mut t = Module::new("t");
            t.ports.push(Port::new("x", Direction::Input, 1));
            for k in 0..copies {
                t.instances.push(
                    Instance::new(format!("u{k}"), "m").connect("a", NetSlice::single("x", 0)),
                );
            }
            let nl = netlist("t", vec![leaf, t]);
            let (s, p, r) = measure(|| nl.flatten());
            row(
                "flatten",
                &format!("{nparams} one-byte params x {cells} DFF_RS cells x {copies} copies"),
                s,
                p,
                &format!(" {}", if r.is_ok() { "ok" } else { "limit error" }),
            );
        }
        // round 7: names stored several times, and a long ancestor net
        let long = "a".repeat(256);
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
            let (s, p, r) = measure(|| nl.flatten());
            row(
                "flatten",
                &format!(
                    "63 levels x 256-byte instance names, {cells} CONST_0 cells, {} names",
                    if dup { "paired" } else { "distinct" }
                ),
                s,
                p,
                &format!(" {}", if r.is_ok() { "ok" } else { "limit error" }),
            );
        }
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
                    Instance::new(format!("u{k}"), "m")
                        .connect("a", NetSlice::single(long.clone(), 0)),
                );
            }
            let nl = netlist("t", vec![m, t]);
            let (s, p, r) = measure(|| nl.flatten());
            row(
                "flatten",
                &format!("256-byte parent net into {cells} DFF_RS cells (256-byte names) x {copies} copies"),
                s,
                p,
                &format!(" {}", if r.is_ok() { "ok" } else { "limit error" }),
            );
        }
        // round 8: module-count padding, parse then validate then flatten
        for (n, junk) in [
            (360_000usize, 0usize),
            (229_400, 60_000),
            (4_000, 0),
            (4_000, 60_000),
        ] {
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
            let text = format!(
                r#"{{"format":"HNL","top":"t","modules":{{{}}}}}"#,
                mods.join(",")
            );
            let (s, p, r) = measure(|| Netlist::from_json(&text));
            let shape = format!(
                "{} B: {n} empty modules + {junk}-instance junk module",
                text.len()
            );
            row(
                "from_json",
                &shape,
                s,
                p,
                if r.is_ok() { " ok" } else { " refused" },
            );
            if let Ok(nl) = r {
                let (s, p, rep) = measure(|| nl.validate());
                row(
                    "validate",
                    &shape,
                    s,
                    p,
                    &format!(" {} errors", rep.errors.len()),
                );
                let (s, p, r) = measure(|| nl.flatten());
                row(
                    "flatten",
                    &shape,
                    s,
                    p,
                    if r.is_ok() { " ok" } else { " limit error" },
                );
            }
        }
    }
}
