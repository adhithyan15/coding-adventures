//! Amplification attacks (CWE-400 / CWE-770 / CWE-407): documents whose
//! *consequences* (diagnostics, steps, copies) are far larger than the
//! document. Each test builds the attack shape reported by security review
//! and asserts that the work or output stays bounded.
//!
//! Time bounds are deliberately generous (the old behaviour was minutes,
//! gigabytes, or an OOM kill; the new behaviour is a second or two even in a
//! debug build), so they do not make the suite flaky.

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, NetlistError, Port, ValidationReport,
    MAX_DIAGNOSTICS, MAX_DIAGNOSTICS_PER_RULE,
};
use std::time::{Duration, Instant};

const GENEROUS: Duration = Duration::from_secs(30);

fn netlist(top: &str, mods: Vec<Module>) -> Netlist {
    let mut nl = Netlist::new(top);
    for m in mods {
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

fn timed<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let t = Instant::now();
    let r = f();
    (r, t.elapsed())
}

/// The report must stay small however many violations there were.
fn assert_bounded(r: &ValidationReport) {
    assert!(r.errors.len() <= MAX_DIAGNOSTICS + 1, "{}", r.errors.len());
    assert!(
        r.warnings.len() <= MAX_DIAGNOSTICS + 1,
        "{}",
        r.warnings.len()
    );
    let bytes: usize = r.errors.iter().chain(&r.warnings).map(String::len).sum();
    assert!(bytes < 2 * 1024 * 1024, "{bytes} bytes of diagnostics");
}

fn count(r: &ValidationReport, prefix: &str) -> usize {
    // violations only: the "N further suppressed" note is counted separately
    r.errors
        .iter()
        .filter(|e| e.starts_with(prefix) && !e.contains("suppressed"))
        .count()
}

fn suppression_note(r: &ValidationReport, rule: &str) -> bool {
    r.errors
        .iter()
        .any(|e| e.starts_with(rule) && e.contains("suppressed"))
}

// ---------------------------------------------------------------------------
// HIGH: unbounded validate() diagnostics (the reviewer's d1 shape and cousins)
// ---------------------------------------------------------------------------

#[test]
fn amp_r3_ports_times_instances_is_bounded() {
    // d1 shape: a module with P input ports and I bare instances of it is
    // P x I rule-R3 violations (9 million here), from a document of ~P + I
    // entries. Per-instance scanning must stop at the cap.
    let (p, i) = (3000, 3000);
    let mut m = Module::new("m");
    for k in 0..p {
        m.ports
            .push(Port::new(format!("p{k}"), Direction::Input, 1));
    }
    let mut top = Module::new("top");
    for k in 0..i {
        top.instances.push(Instance::new(format!("u{k}"), "m"));
    }
    let nl = netlist("top", vec![m, top]);
    let (r, took) = timed(|| nl.validate());
    assert!(took < GENEROUS, "{took:?}");
    assert_bounded(&r);
    assert_eq!(count(&r, "R3: instance"), MAX_DIAGNOSTICS_PER_RULE);
    assert!(suppression_note(&r, "R3"));
    assert!(!r.ok());
}

#[test]
fn amp_one_instance_with_a_hundred_thousand_unconnected_inputs() {
    let mut m = Module::new("m");
    for k in 0..100_000 {
        m.ports
            .push(Port::new(format!("p{k}"), Direction::Input, 1));
    }
    let mut top = Module::new("top");
    top.instances.push(Instance::new("u", "m"));
    let nl = netlist("top", vec![m, top]);
    let r = nl.validate();
    assert_bounded(&r);
    assert_eq!(count(&r, "R3: instance"), MAX_DIAGNOSTICS_PER_RULE);
}

#[test]
fn amp_r2_unknown_cells_are_bounded() {
    let mut top = Module::new("top");
    for k in 0..300_000 {
        top.instances.push(Instance::new(format!("u{k}"), "NOPE"));
    }
    let nl = netlist("top", vec![top]);
    let (r, took) = timed(|| nl.validate());
    assert!(took < GENEROUS, "{took:?}");
    assert_bounded(&r);
    assert_eq!(count(&r, "R2:"), MAX_DIAGNOSTICS_PER_RULE);
    assert!(suppression_note(&r, "R2"));
}

#[test]
fn amp_r4_undeclared_pins_are_bounded() {
    let mut top = Module::new("top");
    top.nets.push(Net::new("n", 1));
    let mut g = Instance::new("g", "BUF");
    for k in 0..100_000 {
        g = g.connect(format!("x{k}"), NetSlice::single("n", 0));
    }
    top.instances.push(g);
    let r = netlist("top", vec![top]).validate();
    assert_bounded(&r);
    assert_eq!(count(&r, "R4:"), MAX_DIAGNOSTICS_PER_RULE);
    assert!(suppression_note(&r, "R4"));
}

#[test]
fn amp_r5_width_mismatches_are_bounded() {
    let mut m = Module::new("m");
    for k in 0..20_000 {
        m.ports
            .push(Port::new(format!("p{k}"), Direction::Input, 2));
    }
    let mut top = Module::new("top");
    top.nets.push(Net::new("n", 1));
    let mut u = Instance::new("u", "m");
    for k in 0..20_000 {
        u = u.connect(format!("p{k}"), NetSlice::single("n", 0));
    }
    top.instances.push(u);
    let r = netlist("top", vec![m, top]).validate();
    assert_bounded(&r);
    assert_eq!(count(&r, "R5:"), MAX_DIAGNOSTICS_PER_RULE);
    assert!(suppression_note(&r, "R5"));
}

#[test]
fn amp_r6_undeclared_nets_are_bounded() {
    let mut top = Module::new("top");
    for k in 0..200_000 {
        top.instances
            .push(Instance::new(format!("g{k}"), "BUF").connect("A", NetSlice::single("ghost", 0)));
    }
    let r = netlist("top", vec![top]).validate();
    assert_bounded(&r);
    assert_eq!(count(&r, "R6:"), MAX_DIAGNOSTICS_PER_RULE);
    assert!(suppression_note(&r, "R6"));
}

#[test]
fn amp_r7_out_of_range_bits_are_bounded() {
    // R7 is about 100 bytes of output per 2 bytes of JSON: a 65536-bit slice
    // of a 1-bit net.
    let mut m = Module::new("m");
    m.ports.push(Port::new("w", Direction::Input, 4096));
    let mut top = Module::new("top");
    top.nets.push(Net::new("n", 1));
    let bits: Vec<u32> = (0..4096).collect();
    for k in 0..40 {
        top.instances
            .push(Instance::new(format!("u{k}"), "m").connect(
                "w",
                NetSlice {
                    net: "n".into(),
                    bits: bits.clone(),
                },
            ));
    }
    let r = netlist("top", vec![m, top]).validate();
    assert_bounded(&r);
    assert_eq!(count(&r, "R7:"), MAX_DIAGNOSTICS_PER_RULE);
    assert!(suppression_note(&r, "R7"));
}

#[test]
fn amp_r8_names_few_drivers_and_counts_the_rest() {
    // 5000 cells drive the same bit: the message must not list 5000 names.
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, 1));
    top.nets.push(Net::new("y", 1));
    for k in 0..5000 {
        top.instances.push(
            Instance::new(format!("b{k}"), "BUF")
                .connect("A", NetSlice::single("a", 0))
                .connect("Y", NetSlice::single("y", 0)),
        );
    }
    let r = netlist("top", vec![top]).validate();
    let r8: Vec<&String> = r.errors.iter().filter(|e| e.starts_with("R8")).collect();
    assert_eq!(r8.len(), 1);
    assert!(r8[0].contains("5000 drivers"), "{}", r8[0]);
    assert!(r8[0].contains("+4992 more"), "{}", r8[0]);
    assert!(r8[0].len() < 400, "{} bytes", r8[0].len());
}

#[test]
fn amp_r8_many_bad_bits_are_capped() {
    // Two copies of a 4096-bit driver module on one 4096-bit net: 4096 bad bits.
    let mut src = Module::new("src");
    src.ports.push(Port::new("i", Direction::Input, 4096));
    src.ports.push(Port::new("o", Direction::Output, 4096));
    for k in 0..4096u32 {
        src.instances.push(
            Instance::new(format!("b{k}"), "BUF")
                .connect("A", NetSlice::single("i", k))
                .connect("Y", NetSlice::single("o", k)),
        );
    }
    let all: Vec<u32> = (0..4096).collect();
    let slice = NetSlice {
        net: "y".into(),
        bits: all.clone(),
    };
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, 4096));
    top.nets.push(Net::new("y", 4096));
    for k in 0..2 {
        top.instances.push(
            Instance::new(format!("s{k}"), "src")
                .connect(
                    "i",
                    NetSlice {
                        net: "a".into(),
                        bits: all.clone(),
                    },
                )
                .connect("o", slice.clone()),
        );
    }
    let r = netlist("top", vec![src, top]).validate();
    assert_bounded(&r);
    assert_eq!(count(&r, "R8:"), MAX_DIAGNOSTICS_PER_RULE);
    assert!(suppression_note(&r, "R8"));
}

#[test]
fn amp_global_budget_caps_the_whole_report() {
    // 400 modules x 150 unknown cells: per-module caps alone would still let
    // 40 000 diagnostics through.
    let mut mods = Vec::new();
    for m in 0..400 {
        let mut md = Module::new(format!("m{m:04}"));
        for k in 0..150 {
            md.instances.push(Instance::new(format!("u{k}"), "NOPE"));
        }
        mods.push(md);
    }
    let nl = netlist("m0000", mods);
    let r = nl.validate();
    assert_bounded(&r);
    assert!(
        r.errors
            .last()
            .is_some_and(|e| e.starts_with("report truncated")),
        "{:?}",
        r.errors.last()
    );
    assert!(!r.ok());
}

#[test]
fn amp_a_flood_of_warnings_cannot_hide_an_error() {
    // 3000 modules each warn (R13: undriven output); the one error comes from
    // the analysis of the module that sorts last. Errors and warnings have
    // separate budgets, so `ok()` is still false.
    let mut mods = Vec::new();
    for m in 0..3000 {
        let mut md = Module::new(format!("a{m:05}"));
        md.ports.push(Port::new("o", Direction::Output, 1));
        mods.push(md);
    }
    let mut zzz = Module::new("zzz");
    zzz.nets.push(Net::new("floating", 1));
    zzz.instances
        .push(Instance::new("g", "BUF").connect("A", NetSlice::single("floating", 0)));
    mods.push(zzz);
    let r = netlist("zzz", mods).validate();
    assert_bounded(&r);
    assert!(r.warnings.len() >= MAX_DIAGNOSTICS, "{}", r.warnings.len());
    assert!(r.warnings.last().unwrap().starts_with("report truncated"));
    assert!(
        r.errors.iter().any(|e| e.starts_with("R9")),
        "{:?}",
        r.errors
    );
    assert!(!r.ok());
}

#[test]
fn amp_limit_checks_stop_at_the_cap() {
    // 300 000 zero-width nets: one LIMIT line each would be 300 000 strings.
    let mut top = Module::new("top");
    for k in 0..300_000 {
        top.nets.push(Net {
            name: format!("n{k}"),
            width: 0,
        });
    }
    let nl = netlist("top", vec![top]);
    let r = nl.validate();
    assert_bounded(&r);
    assert_eq!(count(&r, "LIMIT:"), MAX_DIAGNOSTICS_PER_RULE);
    assert!(suppression_note(&r, "LIMIT"));
    // The entry points that only need to know *whether* stop at the first.
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
}

#[test]
fn amp_long_names_do_not_inflate_diagnostics() {
    // A 1 MB instance name appears in an R2 message; the message stays short.
    let mut top = Module::new("top");
    top.instances
        .push(Instance::new("u".repeat(1_000_000), "NOPE"));
    let r = netlist("top", vec![top]).validate();
    let r2 = r.errors.iter().find(|e| e.starts_with("R2")).unwrap();
    assert!(r2.len() < 400, "{} bytes", r2.len());
    // ... and so does a megabyte top name (R1).
    let r = Netlist::new("t".repeat(1_000_000)).validate();
    assert!(r.errors[0].len() < 400, "{} bytes", r.errors[0].len());
}

// ---------------------------------------------------------------------------
// MEDIUM: summary pairs visited per instance (the reviewer's e1/e2 shapes)
// ---------------------------------------------------------------------------

/// A module whose summary is large: every one of `n` input bits reaches every
/// one of `n` output bits through an XOR chain and a fan-out (n * n pairs).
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
        let b = NetSlice::single("i", (k + 1).min(n - 1));
        m.instances.push(
            Instance::new(format!("x{k}"), "XOR2")
                .connect("A", a)
                .connect("B", b)
                .connect("Y", NetSlice::single("h", k)),
        );
        m.instances.push(
            Instance::new(format!("f{k}"), "BUF")
                .connect("A", NetSlice::single("h", n - 1))
                .connect("Y", NetSlice::single("o", k)),
        );
    }
    m
}

fn all_bits(net: &str, n: u32) -> NetSlice {
    NetSlice {
        net: net.into(),
        bits: (0..n).collect(),
    }
}

#[test]
fn amp_e1_bare_instances_of_a_module_with_a_large_summary() {
    // 20 000 instances with nothing connected: before, each walked all 1M
    // summary pairs (2.5 ms apiece, ~40 minutes for 25 MB of JSON).
    let n = 400;
    let mut top = Module::new("top");
    for k in 0..20_000 {
        top.instances.push(Instance::new(format!("u{k}"), "big"));
    }
    let nl = netlist("top", vec![hub(n), top]);
    let (r, took) = timed(|| nl.validate());
    assert!(took < GENEROUS, "{took:?}");
    assert_bounded(&r);
    // nothing was charged, so the cycle check was not skipped
    assert!(
        !r.warnings.iter().any(|w| w.contains("budget exhausted")),
        "{:?}",
        r.warnings
    );
}

#[test]
fn amp_e2_instances_that_connect_only_an_output() {
    // Pins exist but no input pin is connected: no pair can matter.
    let n = 400;
    let mut top = Module::new("top");
    top.nets.push(Net::new("y", n));
    for k in 0..20_000 {
        top.instances
            .push(Instance::new(format!("u{k}"), "big").connect("o", all_bits("y", n)));
    }
    let nl = netlist("top", vec![hub(n), top]);
    let (r, took) = timed(|| nl.validate());
    assert!(took < GENEROUS, "{took:?}");
    assert_bounded(&r);
    assert!(!r.warnings.iter().any(|w| w.contains("budget exhausted")));
}

#[test]
fn amp_e3_instances_that_connect_only_an_input() {
    // The input reaches 1M (input bit, output bit) pairs, but the output port
    // is not connected, so the run of pairs is never opened.
    let n = 400;
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, n));
    for k in 0..20_000 {
        top.instances
            .push(Instance::new(format!("u{k}"), "big").connect("i", all_bits("a", n)));
    }
    let nl = netlist("top", vec![hub(n), top]);
    let (r, took) = timed(|| nl.validate());
    assert!(took < GENEROUS, "{took:?}");
    assert_bounded(&r);
    assert!(!r.warnings.iter().any(|w| w.contains("budget exhausted")));
}

#[test]
fn amp_e4_fully_connected_instances_exhaust_the_budget_cleanly() {
    // Connect both ports: each instance really does contribute 1M edges. The
    // analysis stops at its budget and says so instead of running on.
    let n = 400;
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, n));
    for k in 0..30 {
        top.nets.push(Net::new(format!("y{k}"), n));
        top.instances.push(
            Instance::new(format!("u{k}"), "big")
                .connect("i", all_bits("a", n))
                .connect("o", all_bits(&format!("y{k}"), n)),
        );
    }
    let nl = netlist("top", vec![hub(n), top]);
    let (r, took) = timed(|| nl.validate());
    assert!(took < GENEROUS, "{took:?}");
    assert_bounded(&r);
    assert!(
        r.warnings.iter().any(|w| w.contains("budget exhausted")),
        "{:?}",
        r.warnings
    );
}

#[test]
fn amp_summary_index_still_finds_cycles_through_hierarchy() {
    // The index must not lose real edges: a combinational loop through a
    // child's input -> output path is still an R10 error.
    let mut inv = Module::new("inv");
    inv.ports.push(Port::new("i", Direction::Input, 1));
    inv.ports.push(Port::new("o", Direction::Output, 1));
    inv.instances.push(
        Instance::new("n", "NOT")
            .connect("A", NetSlice::single("i", 0))
            .connect("Y", NetSlice::single("o", 0)),
    );
    let mut top = Module::new("top");
    top.nets.push(Net::new("w", 1));
    top.instances.push(
        Instance::new("u", "inv")
            .connect("i", NetSlice::single("w", 0))
            .connect("o", NetSlice::single("w", 0)),
    );
    let r = netlist("top", vec![inv, top]).validate();
    assert!(
        r.errors.iter().any(|e| e.starts_with("R10")),
        "{:?}",
        r.errors
    );
}

// ---------------------------------------------------------------------------
// MEDIUM: quadratic port lookups and per-instance pin-list copies
// ---------------------------------------------------------------------------

/// `wide`: `n` 1-bit input ports (unused); `top`: ONE instance connecting all.
fn one_instance_many_ports(n: u32) -> Netlist {
    let mut wide = Module::new("wide");
    let mut top = Module::new("top");
    let mut u = Instance::new("u", "wide");
    for k in 0..n {
        wide.ports
            .push(Port::new(format!("p{k}"), Direction::Input, 1));
        top.ports
            .push(Port::new(format!("a{k}"), Direction::Input, 1));
        u = u.connect(format!("p{k}"), NetSlice::single(format!("a{k}"), 0));
    }
    top.instances.push(u);
    netlist("top", vec![wide, top])
}

#[test]
fn amp_one_instance_connecting_fifty_thousand_ports_is_linear() {
    // The old lookups were `ports.iter().position(..)` and `pins.iter().find(..)`
    // per connection: 50 000 x 50 000 string compares, three times over.
    let nl = one_instance_many_ports(50_000);
    let (r, took) = timed(|| nl.validate());
    assert!(took < GENEROUS, "validate {took:?}");
    assert!(r.ok(), "{:?}", &r.errors[..r.errors.len().min(3)]);
    let (flat, took) = timed(|| nl.flatten().unwrap());
    assert!(took < GENEROUS, "flatten {took:?}");
    assert!(flat.modules["top"].instances.is_empty());
}

#[test]
fn amp_many_instances_of_a_many_port_module_do_not_copy_its_pins() {
    // 2000 instances of a 2000-port module, each connecting ONE port: the old
    // code cloned every port name per instance (4M strings, three times).
    let n = 2000u32;
    let mut wide = Module::new("wide");
    for k in 0..n {
        wide.ports
            .push(Port::new(format!("p{k}"), Direction::Input, 1));
    }
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, 1));
    for k in 0..n {
        top.instances
            .push(Instance::new(format!("u{k}"), "wide").connect("p0", NetSlice::single("a", 0)));
    }
    let nl = netlist("top", vec![wide, top]);
    let (r, took) = timed(|| nl.validate());
    assert!(took < GENEROUS, "{took:?}");
    assert_bounded(&r); // (R3 errors: the other 1999 ports are unconnected)
}

// ---------------------------------------------------------------------------
// flatten: hierarchical prefixes are charged
// ---------------------------------------------------------------------------

#[test]
fn amp_flatten_charges_the_prefix_copy_of_every_user_instance() {
    // A 60-deep chain of 250-byte instance names (prefixes of ~15 KB), then a
    // leaf level with thousands of instances of an empty module. Each such
    // instance builds a 15 KB prefix; those copies count against the byte
    // budget, so the attack ends in a clean error instead of gigabytes of
    // copying.
    let depth = 60;
    let long = |k: usize| format!("{k:0>250}");
    let mut mods = Vec::new();
    for k in 0..depth {
        let mut m = Module::new(format!("c{k}"));
        m.ports.push(Port::new("a", Direction::Input, 1));
        if k + 1 < depth {
            m.instances.push(
                Instance::new(long(k), format!("c{}", k + 1))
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
    let (e, took) = timed(|| nl.flatten().unwrap_err());
    assert!(took < GENEROUS, "{took:?}");
    assert!(matches!(e, NetlistError::LimitExceeded(_)), "{e}");
    // the byte budget ended it, not the depth or cell limit
    assert!(e.to_string().contains("bytes"), "{e}");
}

// ---------------------------------------------------------------------------
// LOW: invisible and direction-changing characters in diagnostics
// ---------------------------------------------------------------------------

#[test]
fn amp_invisible_format_characters_are_escaped_in_diagnostics() {
    let probes = [
        '\u{2028}',
        '\u{2029}',
        '\u{061C}',
        '\u{2060}',
        '\u{2061}',
        '\u{2062}',
        '\u{2063}',
        '\u{2064}',
        '\u{206A}',
        '\u{206B}',
        '\u{206C}',
        '\u{206D}',
        '\u{206E}',
        '\u{206F}',
        '\u{180E}',
        '\u{FFF9}',
        '\u{FFFA}',
        '\u{FFFB}',
        '\u{E0000}',
        '\u{E0041}',
        '\u{E007F}',
        '\u{202E}',
        '\u{2066}',
        '\u{200B}',
        '\u{FEFF}',
        '\u{0085}',
        '\u{001B}',
    ];
    for c in probes {
        let name = format!("a{c}b");
        let shown = NetlistError::UnknownTop(name.clone()).to_string();
        assert!(
            !shown.contains(c),
            "U+{:04X} leaked into {shown:?}",
            c as u32
        );
        assert!(shown.contains("\\u{"), "{shown:?}");
        // and through validate()
        let r = Netlist::new(name).validate();
        assert!(!r.errors[0].contains(c), "U+{:04X} leaked", c as u32);
    }
    // ordinary text and non-ASCII letters are untouched
    let shown = NetlistError::UnknownTop("naïve_Ω_名前".into()).to_string();
    assert!(shown.contains("naïve_Ω_名前"), "{shown}");
}

// ---------------------------------------------------------------------------
// INFO: the JSON layer's own guarantees (it replaced a third-party dependency
// whose cargo features could silently change these)
// ---------------------------------------------------------------------------

#[test]
fn amp_json_layer_keeps_parameter_objects_sorted_and_numbers_exact() {
    // A parameter object built by hand is written with its keys sorted, so the
    // text stays canonical whatever order the caller used.
    let mut m = Module::new("t");
    let mut g = gate_netlist_format::Instance::new("g", "CONST_0");
    g.parameters.insert(
        "p".into(),
        gate_netlist_format::JsonValue::Object(vec![
            ("b".into(), 1.into()),
            ("a".into(), 2.into()),
        ]),
    );
    m.instances.push(g);
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), m);
    let text = nl.to_json().unwrap();
    assert!(
        text.contains(r#""parameters":{"p":{"a":2,"b":1}}"#),
        "{text}"
    );
    // A number beyond every integer type is a typed error, never a rounded
    // float and never accepted unchecked.
    let doc = r#"{"format":"HNL","top":"t","modules":{"t":{"instances":[{"name":"g","type":"CONST_0","parameters":{"k":123456789012345678901234567890}}]}}}"#;
    assert!(matches!(
        Netlist::from_json(doc),
        Err(gate_netlist_format::NetlistError::Json(_))
    ));
}

#[test]
fn amp_flatten_charges_nets_that_shadow_a_port() {
    // A module with one port and 300 000 nets that all carry the port's name:
    // flatten skips them (the name is already bound) but still walks the list
    // once per instance. Found by the audit: that walk was uncharged, so
    // 500 000 instances x 300 000 nets was free. It now costs work.
    let mut m = Module::new("m");
    m.ports.push(Port::new("p", Direction::Input, 1));
    for _ in 0..300_000 {
        m.nets.push(Net::new("p", 1));
    }
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, 1));
    for k in 0..1000 {
        top.instances
            .push(Instance::new(format!("u{k}"), "m").connect("p", NetSlice::single("a", 0)));
    }
    let nl = netlist("top", vec![m, top]);
    let (e, took) = timed(|| nl.flatten().unwrap_err());
    assert!(took < GENEROUS, "{took:?}");
    assert!(matches!(e, NetlistError::LimitExceeded(_)), "{e}");
}

// ---------------------------------------------------------------------------
// Round 4
// ---------------------------------------------------------------------------

fn bufi(name: &str, a: &str, y: &str) -> Instance {
    Instance::new(name, "BUF")
        .connect("A", NetSlice::single(a, 0))
        .connect("Y", NetSlice::single(y, 0))
}

#[test]
fn amp_r3_output_heavy_module_times_many_instances() {
    // Round-4 HIGH: R3 walked ALL pins of the cell per instance, so a module
    // with 200 000 OUTPUT ports (nothing to check) instantiated 100 000 times
    // cost 20 billion steps. Only input pins are walked now, so an instance
    // costs at most its connections + 1. (Scaled to 100 000 x 50 000 here.)
    let mut m = Module::new("m");
    for i in 0..100_000 {
        m.ports
            .push(Port::new(format!("o{i}"), Direction::Output, 1));
    }
    m.ports.push(Port::new("i", Direction::Input, 1));
    let mut t = Module::new("t");
    t.ports.push(Port::new("a", Direction::Input, 1));
    for i in 0..50_000 {
        // the input is connected: nothing to report, so no early exit helps
        t.instances
            .push(Instance::new(format!("u{i}"), "m").connect("i", NetSlice::single("a", 0)));
    }
    let nl = netlist("t", vec![m, t]);
    let (r, took) = timed(|| nl.validate());
    assert!(took < GENEROUS, "{took:?}");
    assert_bounded(&r);
    assert_eq!(count(&r, "R3"), 0);
}

#[test]
fn amp_summary_scan_does_not_hash_port_names_per_input_bit() {
    // Round-4 LOW: 3500 inputs x 3500 outputs with 246-byte names. The scan
    // used to hash each output port name once per searched input bit.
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
        m.instances.push(bufi(
            &format!("b{i}"),
            &format!("i{i}{pad}"),
            &format!("o{i}{pad}"),
        ));
    }
    let mut t = Module::new("t");
    t.instances.push(Instance::new("u", "m"));
    let nl = netlist("t", vec![m, t]);
    let (r, took) = timed(|| nl.validate());
    assert!(took < GENEROUS, "{took:?}");
    assert_bounded(&r);
}

#[test]
fn amp_summary_pair_cap_is_checked_while_pairs_are_pushed() {
    // One input bit that reaches 60 x 4000 = 240 000 output bits (> the
    // 200 000 summary cap): the summary is refused, and the parent says so.
    let mut m = Module::new("m");
    m.ports.push(Port::new("i", Direction::Input, 1));
    for k in 0..60 {
        m.ports
            .push(Port::new(format!("o{k}"), Direction::Output, 4000));
    }
    for k in 0..60 {
        for b in 0..4000u32 {
            m.instances.push(
                Instance::new(format!("b{k}_{b}"), "BUF")
                    .connect("A", NetSlice::single("i", 0))
                    .connect("Y", NetSlice::single(format!("o{k}"), b)),
            );
        }
    }
    let mut t = Module::new("t");
    t.ports.push(Port::new("a", Direction::Input, 1));
    t.instances
        .push(Instance::new("u", "m").connect("i", NetSlice::single("a", 0)));
    let nl = netlist("t", vec![m, t]);
    let (r, took) = timed(|| nl.validate());
    assert!(took < GENEROUS, "{took:?}");
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("no combinational summary")),
        "{:?}",
        r.warnings
    );
}

#[test]
fn amp_more_invisible_characters_are_escaped() {
    let mut probes = vec![
        '\u{00AD}', '\u{034F}', '\u{115F}', '\u{1160}', '\u{3164}', '\u{FFA0}', '\u{2800}',
        '\u{00A0}', '\u{202F}', '\u{3000}',
    ];
    probes.extend('\u{FE00}'..='\u{FE0F}');
    probes.extend('\u{1D173}'..='\u{1D17A}');
    probes.extend('\u{2000}'..='\u{200A}');
    probes.extend(['\u{17B4}', '\u{17B5}', '\u{1680}', '\u{205F}']);
    probes.extend('\u{180B}'..='\u{180D}');
    probes.extend('\u{E0100}'..='\u{E01EF}');
    probes.extend('\u{1BCA0}'..='\u{1BCA3}');
    for c in probes {
        let shown = NetlistError::UnknownTop(format!("a{c}b")).to_string();
        assert!(!shown.contains(c), "U+{:04X} leaked", c as u32);
    }
    // a plain space is ordinary text
    assert!(NetlistError::UnknownTop("a b".into())
        .to_string()
        .contains("a b"));
}
