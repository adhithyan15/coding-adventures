//! Injection, output-encoding and "classes that should be impossible"
//! probes for the HNL simulator: CWE-78/89/22/79/94 (hostile names stay
//! inert data), CWE-116/117 (error text is escaped), CWE-1333/409 (nothing to
//! blow up), CWE-1321/502/843 (typed JSON in, typed values out), CWE-362/367
//! (no shared mutable state, no check/use gap) and CWE-416/415/476/787/125
//! (no `unsafe`, so no pointer misuse is expressible).
//!
//! Tests named `observed_*` pin surprising-but-harmless behaviour and are
//! listed in the README as `OBSERVED:`.

mod common;

use common::*;
use gate_netlist_format::{Direction, Net, Netlist, Port};
use hardware_vm::hnl::{HnlError, HnlSimulator, HnlSimulator64, MAX_ERROR_CHARS};

/// Names an attacker would choose.  None may change behaviour: a name is a
/// key into a hash map, never a path, a command, a query or a format string.
const HOSTILE_NAMES: &[&str] = &[
    "../../etc/passwd",
    "..\\..\\windows\\system32",
    "/etc/shadow",
    "C:\\Windows",
    "a; rm -rf /",
    "$(touch /tmp/pwned)",
    "`id`",
    "x' OR '1'='1",
    "x'; DROP TABLE nets; --",
    "<script>alert(1)</script>",
    "javascript:alert(1)",
    "{}{0}{:?}%s%n%x",
    "line1\nline2\r\nline3",
    "\x1b[31mred\x1b[0m",
    "nul\0byte",
    "tab\there",
    "bidi\u{202E}gnp.exe",
    "iso\u{2066}lated\u{2069}",
    "zero\u{200B}width\u{FEFF}",
    "emoji \u{1F4A5} and \u{00e9} and \u{4e2d}",
    "__proto__",
    "constructor",
    "toString",
    "(a+)+$",
    "",
];

fn no_raw_controls(s: &str) -> bool {
    !s.chars().any(|c| {
        c.is_control()
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
    })
}

/// A buffer with one input `name` copied to one output `y`.
fn named_passthrough(name: &str) -> Netlist {
    netlist(module(
        "m",
        vec![input(name, 1), output("y", 1)],
        vec![],
        vec![g("u", "BUF", &[("A", name, 0), ("Y", "y", 0)])],
    ))
}

// ---------------------------------------------------------------------------
// CWE-78 / 89 / 22 / 94 / 1321: names are inert data
// ---------------------------------------------------------------------------

#[test]
fn cwe78_89_22_94_1321_hostile_names_are_just_keys() {
    for &name in HOSTILE_NAMES {
        // as a port name coming from the (untrusted) netlist
        let mut sim = HnlSimulator::new(&named_passthrough(name)).unwrap_or_else(|e| {
            panic!("{name:?} should be an ordinary name: {e}");
        });
        sim.set_input(name, 1).unwrap();
        assert_eq!(sim.read("y").unwrap(), 1, "{name:?}");
        assert_eq!(sim.read(name).unwrap(), 1, "{name:?}");
        // as a net name
        let top = module(
            "m",
            vec![input("a", 1), output("y", 1)],
            vec![Net::new(name, 1)],
            vec![
                g("u1", "BUF", &[("A", "a", 0), ("Y", name, 0)]),
                g("u2", "BUF", &[("A", name, 0), ("Y", "y", 0)]),
            ],
        );
        let mut sim = HnlSimulator::new(&netlist(top)).unwrap();
        sim.set_input("a", 1).unwrap();
        assert_eq!(sim.read(name).unwrap(), 1);
        // as an instance (flop) name
        let top = module(
            "m",
            vec![input("clk", 1), input("d", 1), output("q", 1)],
            vec![],
            vec![g(
                name,
                "DFF",
                &[("D", "d", 0), ("CLK", "clk", 0), ("Q", "q", 0)],
            )],
        );
        let mut sim = HnlSimulator::new(&netlist(top)).unwrap();
        assert_eq!(sim.flop_names(), vec![name]);
        sim.load_state_named(&[(name, true)]).unwrap();
        assert_eq!(sim.read("q").unwrap(), 1);
        // as an unknown name from the caller: a clean error, nothing else
        assert!(sim.read(name).is_err() || name == "q");
        assert!(sim.set_input(name, 0).is_err());
        assert!(sim.tick(name).is_err());
        assert!(sim
            .load_state_named(&[(&format!("{name}!"), true)])
            .is_err());
    }
}

#[test]
fn cwe22_a_filename_is_not_a_document() {
    // The simulator never opens a path.  A netlist "name" that looks like a
    // path or URL is only ever a map key.
    for n in [
        "file:///etc/passwd",
        "http://127.0.0.1/",
        "\\\\server\\share",
        "~/.ssh/id_rsa",
    ] {
        let mut sim = HnlSimulator::new(&named_passthrough(n)).unwrap();
        sim.set_input(n, 1).unwrap();
        assert_eq!(sim.read("y").unwrap(), 1);
    }
}

#[test]
fn cwe94_1321_843_json_pipeline_treats_every_field_as_data() {
    // A document with hostile names, parameters and unknown keys goes
    // through from_json -> simulator and comes out as a plain netlist.
    let json = r#"{
      "format": "HNL", "version": "0.1.0", "level": "generic", "top": "__proto__",
      "modules": { "__proto__": {
        "ports": [{"name": "constructor", "dir": "input", "width": 1},
                  {"name": "toString", "dir": "output", "width": 1}],
        "nets": [],
        "instances": [{"name": "eval(1)", "type": "BUF",
                       "parameters": {"__proto__": "x", "code": "system('id')"},
                       "connections": {"A": {"net": "constructor", "bits": [0]},
                                       "Y": {"net": "toString", "bits": [0]}}}]
      }}}"#;
    let nl = Netlist::from_json(json).unwrap();
    let mut sim = HnlSimulator::new(&nl).unwrap();
    sim.set_input("constructor", 1).unwrap();
    assert_eq!(sim.read("toString").unwrap(), 1);
}

#[test]
fn cwe843_wrong_json_types_never_reach_the_simulator() {
    // Type confusion is stopped at the format boundary: a string where a
    // number belongs, a number where a name belongs, etc. is an Err from
    // from_json; there is no way to build a simulator from it.
    let bad = [
        r#"{"format":"HNL","top":"t","modules":{"t":{"ports":[{"name":"a","dir":"input","width":"1"}]}}}"#,
        r#"{"format":"HNL","top":"t","modules":{"t":{"ports":[{"name":1,"dir":"input","width":1}]}}}"#,
        r#"{"format":"HNL","top":"t","modules":{"t":{"ports":[{"name":"a","dir":"input","width":1.5}]}}}"#,
        r#"{"format":"HNL","top":"t","modules":{"t":{"ports":[{"name":"a","dir":"input","width":-1}]}}}"#,
        r#"{"format":"HNL","top":7,"modules":{}}"#,
        r#"{"format":"HNL","top":"t","modules":[]}"#,
        r#"[]"#,
        r#"null"#,
    ];
    for doc in bad {
        assert!(Netlist::from_json(doc).is_err(), "{doc}");
    }
}

// ---------------------------------------------------------------------------
// CWE-116 / 117: error text
// ---------------------------------------------------------------------------

/// Every `HnlError` variant carrying a string, built with a payload of
/// control, bidi and ANSI characters.
fn errors_with_payload(p: &str) -> Vec<HnlError> {
    vec![
        HnlError::Invalid(vec![p.to_string(), format!("second {p}")]),
        HnlError::Unsupported(p.to_string()),
        HnlError::DerivedClock {
            instance: p.to_string(),
        },
        HnlError::UnknownPort(p.to_string()),
        HnlError::UnknownSignal(p.to_string()),
        HnlError::NotAnInput(p.to_string()),
        HnlError::WidthTooLarge {
            name: p.to_string(),
            width: 99,
        },
        HnlError::ValueOverflow {
            port: p.to_string(),
            value: u64::MAX,
            width: 3,
        },
        HnlError::BadClock(p.to_string()),
        HnlError::BadLane(p.to_string()),
        HnlError::LimitExceeded(p.to_string()),
        HnlError::CombinationalLoop,
        HnlError::Poisoned,
    ]
}

#[test]
fn cwe117_display_of_every_variant_is_free_of_raw_control_characters() {
    for &p in HOSTILE_NAMES {
        for e in errors_with_payload(p) {
            let text = e.to_string();
            assert!(no_raw_controls(&text), "{e:?} -> {text:?}");
            assert!(!text.contains('\n') && !text.contains('\r') && !text.contains('\x1b'));
        }
    }
}

#[test]
fn cwe117_exact_escaping_of_a_forged_log_line() {
    let e = HnlError::Unsupported("x\n[ERROR] forged\u{202E}".to_string());
    assert_eq!(e.to_string(), "unsupported: x\\u{a}[ERROR] forged\\u{202e}");
    // a name with an embedded newline through the real API
    let sim = HnlSimulator::new(&counter()).unwrap();
    let text = sim.read("q\n[FATAL] disk on fire").unwrap_err().to_string();
    assert_eq!(text.lines().count(), 1, "{text:?}");
}

#[test]
fn cwe117_errors_raised_by_hostile_netlists_are_escaped_too() {
    // names flow from the document into messages through Invalid(..),
    // Unsupported(..), DerivedClock and the flatten errors.
    let evil = "bad\n[ERROR] forged \u{1b}[31m\u{202E}";
    let cases: Vec<Netlist> = vec![
        // unsupported cell type
        netlist(module(
            "m",
            vec![input("a", 1), output("y", 1)],
            vec![],
            vec![g(evil, "NOPE", &[("A", "a", 0), ("Y", "y", 0)])],
        )),
        // derived clock, hostile instance name
        netlist(module(
            "m",
            vec![input("clk", 1), input("d", 1), output("q", 1)],
            vec![Net::new("gclk", 1)],
            vec![
                g("inv", "NOT", &[("A", "clk", 0), ("Y", "gclk", 0)]),
                g(
                    evil,
                    "DFF",
                    &[("D", "d", 0), ("CLK", "gclk", 0), ("Q", "q", 0)],
                ),
            ],
        )),
        // missing pin on a hostile instance
        netlist(module(
            "m",
            vec![input("a", 1), output("y", 1)],
            vec![],
            vec![g(evil, "AND2", &[("A", "a", 0), ("Y", "y", 0)])],
        )),
        // undriven hostile net
        netlist(module(
            "m",
            vec![output("y", 1)],
            vec![Net::new(evil, 1)],
            vec![g("u", "BUF", &[("A", evil, 0), ("Y", "y", 0)])],
        )),
        // unsupported INOUT port with a hostile name
        netlist(module(
            "m",
            vec![Port::new(evil, Direction::Inout, 1), output("y", 1)],
            vec![],
            vec![g("u", "BUF", &[("A", evil, 0), ("Y", "y", 0)])],
        )),
    ];
    for nl in &cases {
        let e = HnlSimulator::new(nl).unwrap_err();
        let text = e.to_string();
        assert!(no_raw_controls(&text), "{e:?} -> {text:?}");
        assert_eq!(text.lines().count(), 1, "{text:?}");
    }
}

#[test]
fn cwe117_overlong_messages_are_truncated_with_an_ellipsis() {
    let long = "z".repeat(MAX_ERROR_CHARS * 4);
    for e in errors_with_payload(&long) {
        let text = e.to_string();
        assert!(
            text.chars().count() <= MAX_ERROR_CHARS,
            "{}",
            text.chars().count()
        );
    }
}

#[test]
fn cwe117_every_non_printable_ascii_character_is_escaped() {
    // The reviewer's list (U+2028/2029, U+061C, U+2060, U+00AD, U+FFF9, tag
    // characters U+E0000..U+E007F) plus controls, DEL and C1.
    let evil = "a\u{2028}FAKE\u{2029}b\u{061C}c\u{2060}d\u{E0041}\u{E0042}\u{E007F}e\u{00AD}f\u{FFF9}g\u{85}h\u{7f}i\u{1b}j";
    let text = HnlError::DerivedClock {
        instance: evil.to_string(),
    }
    .to_string();
    assert!(
        text.chars().all(|c| (' '..='~').contains(&c)),
        "non-printable-ASCII survived: {text:?}"
    );
    for esc in [
        "\\u{2028}",
        "\\u{2029}",
        "\\u{61c}",
        "\\u{2060}",
        "\\u{e0041}",
        "\\u{e007f}",
        "\\u{ad}",
        "\\u{fff9}",
        "\\u{85}",
        "\\u{7f}",
        "\\u{1b}",
    ] {
        assert!(text.contains(esc), "{esc} missing from {text}");
    }
}

#[test]
fn cwe117_the_cap_applies_to_the_escaped_output() {
    // 2,000 control characters escape to 5 characters each (10,000): the
    // *displayed* message must still be within the cap.
    for payload in [
        "\u{1}".repeat(2000),
        "\u{E0041}".repeat(2000),
        "\n".repeat(600),
    ] {
        for e in [
            HnlError::Unsupported(payload.clone()),
            HnlError::UnknownPort(payload.clone()),
            HnlError::BadLane(payload.clone()),
        ] {
            let text = e.to_string();
            assert!(
                text.chars().count() <= MAX_ERROR_CHARS,
                "{} chars",
                text.chars().count()
            );
            assert!(text.ends_with("..."));
            assert!(text.chars().all(|c| (' '..='~').contains(&c)));
        }
    }
}

#[test]
fn cwe116_display_escaping_leaves_printable_ascii_unchanged() {
    // no double-escaping of printable ASCII; non-ASCII is escaped (the
    // message is an ASCII-only log line by construction)
    let e = HnlError::UnknownPort("caf\u{e9}".to_string());
    assert_eq!(e.to_string(), "unknown port \"caf\\u{e9}\"");
    let e = HnlError::UnknownPort("plain_name[3]".to_string());
    assert_eq!(e.to_string(), "unknown port \"plain_name[3]\"");
    // quotes and backslashes are escaped by `{:?}` so a name cannot close the quoting
    let e = HnlError::UnknownPort("a\"b\\c".to_string());
    assert_eq!(e.to_string(), "unknown port \"a\\\"b\\\\c\"");
}

#[test]
fn observed_debug_formatting_of_errors_escapes_controls_but_names_are_raw_data() {
    // OBSERVED: `{:?}` (derived Debug) of an error escapes control characters
    // through std's string escaping, but flop_names() and other accessors
    // return the netlist's names verbatim: they are data, and a caller that
    // prints them to a log or terminal must escape them itself.
    for &p in HOSTILE_NAMES {
        let dbg = format!("{:?}", HnlError::UnknownPort(p.to_string()));
        assert!(
            !dbg.contains('\n') && !dbg.contains('\x1b') && !dbg.contains('\0'),
            "{dbg:?}"
        );
    }
    let top = module(
        "m",
        vec![input("clk", 1), input("d", 1), output("q", 1)],
        vec![],
        vec![g(
            "f\nlow",
            "DFF",
            &[("D", "d", 0), ("CLK", "clk", 0), ("Q", "q", 0)],
        )],
    );
    let sim = HnlSimulator::new(&netlist(top)).unwrap();
    assert_eq!(sim.flop_names(), vec!["f\nlow"], "accessors do not escape");
}

#[test]
fn cwe79_error_text_is_not_html_but_is_also_not_html_escaped() {
    // OBSERVED: the simulator produces plain text, never HTML.  A `<script>`
    // name appears literally in the message (only control/bidi characters are
    // escaped); anything that embeds messages in a web page must HTML-escape
    // them itself.
    let e = HnlError::UnknownPort("<script>alert(1)</script>".to_string());
    assert!(e.to_string().contains("<script>"));
}

// ---------------------------------------------------------------------------
// CWE-1333 / 409: nothing to blow up
// ---------------------------------------------------------------------------

#[test]
fn cwe1333_regex_shaped_names_cost_nothing_special() {
    // No regex engine is linked; names are hashed and compared as bytes.
    let evil = format!("{}!", "a".repeat(250));
    let sim = HnlSimulator::new(&named_passthrough(&evil)).unwrap();
    for pat in ["(a+)+$", "(a|aa)+$", "(.*a){25}", &evil] {
        let _ = sim.read(pat);
    }
    assert!(sim.read("y").is_ok());
}

#[test]
fn cwe409_no_decompression_and_a_bomb_shaped_document_is_bounded() {
    // Nothing is decompressed.  A "bomb" in the HNL sense is a tiny document
    // that declares a huge design; the format refuses it before the
    // simulator allocates (see hostile_cwe400_770_407_resources).
    let doc =
        r#"{"format":"HNL","top":"t","modules":{"t":{"nets":[{"name":"n","width":4294967295}]}}}"#;
    assert!(Netlist::from_json(doc).is_err());
}

// ---------------------------------------------------------------------------
// CWE-362 / 367: no shared state, no stale checks
// ---------------------------------------------------------------------------

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn cwe362_simulators_are_plain_send_sync_data() {
    assert_send_sync::<HnlSimulator>();
    assert_send_sync::<HnlSimulator64>();
    assert_send_sync::<HnlError>();
}

#[test]
fn cwe362_independent_simulators_on_many_threads_agree() {
    let nl = counter();
    let handles: Vec<_> = (0..8)
        .map(|t| {
            let nl = nl.clone();
            std::thread::spawn(move || {
                let mut sim = HnlSimulator::new(&nl).unwrap();
                for _ in 0..(5 + t) {
                    sim.tick("clk").unwrap();
                }
                sim.read("q").unwrap()
            })
        })
        .collect();
    for (t, h) in handles.into_iter().enumerate() {
        assert_eq!(h.join().unwrap(), 5 + t as u64);
    }
}

#[test]
fn cwe362_a_shared_reference_can_be_read_from_many_threads() {
    let mut sim = HnlSimulator::new(&counter()).unwrap();
    for _ in 0..3 {
        sim.tick("clk").unwrap();
    }
    let sim = std::sync::Arc::new(sim);
    let hs: Vec<_> = (0..8)
        .map(|_| {
            let s = sim.clone();
            std::thread::spawn(move || (s.read("q").unwrap(), s.state(), s.flop_names().len()))
        })
        .collect();
    for h in hs {
        assert_eq!(h.join().unwrap(), (3, sim.state(), 4));
    }
}

#[test]
fn cwe367_the_simulator_owns_a_copy_and_caches_no_check_across_calls() {
    // `new` flattens and validates once, into its own tables.  Mutating the
    // source netlist afterwards cannot change (or invalidate) a running
    // simulator, and every public call re-reads only simulator state.
    let mut nl = counter();
    let mut sim = HnlSimulator::new(&nl).unwrap();
    nl.modules.get_mut("counter").unwrap().instances.clear();
    nl.top = "gone".into();
    for n in 1..=5u64 {
        sim.tick("clk").unwrap();
        assert_eq!(sim.read("q").unwrap(), n);
    }
    // and a second simulator from the mutated netlist is a different, valid-or-Err thing
    assert!(HnlSimulator::new(&nl).is_err());
}

// ---------------------------------------------------------------------------
// CWE-416 / 415 / 476 / 787 / 125: no unsafe, so no pointer misuse
// ---------------------------------------------------------------------------

#[test]
fn cwe476_415_416_787_125_the_crate_contains_no_unsafe_code() {
    // `#![forbid(unsafe_code)]` makes the compiler refuse any `unsafe`;
    // this test additionally pins that the attribute is present and that no
    // source file mentions an `unsafe` block, impl or fn.  (Sources are
    // embedded at compile time: the test opens no file.)
    let lib = include_str!("../src/lib.rs");
    assert!(lib.contains("#![forbid(unsafe_code)]"));
    for (name, src) in [
        ("lib.rs", lib),
        ("hnl.rs", include_str!("../src/hnl.rs")),
        ("eval.rs", include_str!("../src/eval.rs")),
    ] {
        for (n, line) in src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            assert!(
                !code.contains("unsafe ") && !code.contains("unsafe{"),
                "{name}:{} mentions unsafe: {line}",
                n + 1
            );
        }
    }
}

#[test]
fn cwe125_787_every_public_index_taking_entry_point_rejects_out_of_range_input() {
    let mut s1 = HnlSimulator::new(&counter()).unwrap();
    let mut s64 = HnlSimulator64::new(&counter()).unwrap();
    // lane 0 exists in both; lane 1..63 only in the 64-lane simulator
    assert_eq!(s1.read_lane("q", 0).unwrap(), 0);
    assert_eq!(s64.read_lane("q", 0).unwrap(), 0);
    assert_eq!(s64.read_lane("q", 63).unwrap(), 0);
    assert!(matches!(s1.read_lane("q", 1), Err(HnlError::BadLane(_))));
    assert!(matches!(s1.read_lane("q", 63), Err(HnlError::BadLane(_))));
    for idx in [64usize, usize::MAX] {
        assert!(matches!(s1.read_lane("q", idx), Err(HnlError::BadLane(_))));
        assert!(matches!(s64.read_lane("q", idx), Err(HnlError::BadLane(_))));
    }
    assert!(s1.set_input_lanes("q", &[]).is_err());
    assert!(s64.load_state(&[]).is_err());
    assert!(s64.load_state(&vec![0; 1 << 20]).is_err());
    // the pins of a missing connection are an Err at build time, never a bad index
    let missing = netlist(module(
        "m",
        vec![input("a", 1), output("y", 1)],
        vec![],
        vec![g("u", "BUF", &[("A", "a", 0)])],
    ));
    assert!(HnlSimulator::new(&missing).is_err());
}
