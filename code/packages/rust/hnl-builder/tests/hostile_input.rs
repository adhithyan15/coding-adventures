//! Attack tests, class CWE-20 (improper input validation) and the injection /
//! encoding classes (CWE-22, 78, 79, 89, 94, 116, 117): caller-supplied
//! names, widths, shapes and signals are hostile.  Every test runs the attack
//! and asserts what is observed.  Tests named `observed_*` record behaviour
//! that is surprising-but-intended.

use gate_netlist_format::Netlist;
use hnl_builder::datapath::*;
use hnl_builder::{BuildError, Limits, NetlistBuilder};

/// Names that must never be accepted: path traversal, NUL, newline, ANSI
/// escape, shell / SQL / HTML / template metacharacters, format strings,
/// non-ASCII, leading digit, empty, whitespace.
const BAD_NAMES: &[&str] = &[
    "",
    " ",
    "a b",
    "../etc/passwd",
    "..\\windows",
    "a/b",
    "a\0b",
    "\0",
    "a\nb",
    "a\r\nb",
    "\x1b[31mred\x1b[0m",
    "\u{202e}rtl",
    "💥",
    "é",
    "1abc",
    "a-b",
    "a.b",
    "a;rm -rf /",
    "$(reboot)",
    "`id`",
    "' OR '1'='1",
    "<script>alert(1)</script>",
    "{{7*7}}",
    "%s%n%x",
    "__import__('os')",
    "a\u{0}",
];

fn assert_inert(msg: &str) {
    assert!(
        msg.len() < 600,
        "error message unbounded: {} bytes",
        msg.len()
    );
    assert!(
        !msg.chars().any(char::is_control),
        "raw control character in error text: {msg:?}"
    );
}

#[test]
fn hostile_names_are_rejected_everywhere_a_name_is_taken() {
    for &name in BAD_NAMES {
        // port names
        let mut b = NetlistBuilder::new("top");
        b.input(name, 1);
        let e = b.finish().unwrap_err();
        assert!(
            matches!(e, BuildError::InvalidName(_)),
            "input {name:?}: {e}"
        );
        assert_inert(&e.to_string());
        assert_inert(&format!("{e:?}"));

        let mut b = NetlistBuilder::new("top");
        b.output(name, 1);
        assert!(matches!(
            b.finish().unwrap_err(),
            BuildError::InvalidName(_)
        ));

        // wire hints
        let mut b = NetlistBuilder::new("top");
        b.wire(name);
        assert!(matches!(
            b.finish().unwrap_err(),
            BuildError::InvalidName(_)
        ));
        let mut b = NetlistBuilder::new("top");
        assert!(b.wires(name, 3).is_empty());
        assert!(matches!(
            b.finish().unwrap_err(),
            BuildError::InvalidName(_)
        ));

        // module and instance names
        let mut b = NetlistBuilder::new("top");
        b.define_module(name, |_| {});
        assert!(matches!(
            b.finish().unwrap_err(),
            BuildError::InvalidName(_)
        ));
        let mut b = NetlistBuilder::new("top");
        b.define_module("m", |_| {});
        b.instance(name, "m", &[]);
        assert!(matches!(
            b.finish().unwrap_err(),
            BuildError::InvalidName(_)
        ));

        // the top module's own name
        let e = NetlistBuilder::new(name).finish().unwrap_err();
        assert!(matches!(e, BuildError::InvalidName(_)), "top {name:?}");
    }
}

#[test]
fn observed_error_text_escapes_and_clips_hostile_names() {
    // OBSERVED: names appear in errors Debug-escaped (so control characters
    // and ANSI escapes are visible as \u{..} text, never raw) and clipped to
    // 64 characters.
    let mut b = NetlistBuilder::new("top");
    b.input("\x1b[31mred\n", 1);
    let msg = b.finish().unwrap_err().to_string();
    assert!(msg.contains("\\u{1b}") && msg.contains("\\n"), "{msg}");
    let long = "a".repeat(10_000) + "!";
    let mut b = NetlistBuilder::new("top");
    b.input(&long, 1);
    let msg = b.finish().unwrap_err().to_string();
    assert!(msg.len() < 200, "{}", msg.len());
}

#[test]
fn observed_accepted_names_are_emitted_verbatim_and_stay_data() {
    // OBSERVED: the only characters ever emitted into a netlist are
    // [A-Za-z0-9_], so JSON output cannot be broken out of by a name.
    let mut b = NetlistBuilder::new("Top_1");
    let a = b.input("_A9", 1);
    b.output_bus("out_Z", &a);
    let nl = b.finish().unwrap();
    let json = nl.to_json().unwrap();
    assert!(json.contains("\"_A9\"") && json.contains("\"out_Z\""));
    assert_eq!(Netlist::from_json(&json).unwrap(), nl);
}

#[test]
fn name_length_boundary() {
    let max = Limits::DEFAULT.max_name_len;
    let mut b = NetlistBuilder::new("top");
    b.input(&"a".repeat(max), 1);
    assert!(b.finish().is_ok());
    let mut b = NetlistBuilder::new("top");
    b.input(&"a".repeat(max + 1), 1);
    assert!(matches!(
        b.finish().unwrap_err(),
        BuildError::InvalidName(_)
    ));
    // A ten-megabyte name is rejected by its length alone, without a scan.
    let mut b = NetlistBuilder::new("top");
    b.input(&"a".repeat(10_000_000), 1);
    assert!(matches!(
        b.finish().unwrap_err(),
        BuildError::InvalidName(_)
    ));
}

#[test]
fn zero_and_mismatched_widths_are_errors_not_panics() {
    // zero
    for f in [
        |b: &mut NetlistBuilder| drop(b.input("a", 0)),
        |b: &mut NetlistBuilder| b.output("a", 0),
        |b: &mut NetlistBuilder| drop(b.wires("w", 0)),
        |b: &mut NetlistBuilder| drop(b.konst_bus(0, 0)),
        |b: &mut NetlistBuilder| drop(ripple_adder_module(b, 0)),
        |b: &mut NetlistBuilder| drop(up_counter_module(b, 0)),
    ] {
        let mut b = NetlistBuilder::new("top");
        f(&mut b);
        assert!(matches!(b.finish().unwrap_err(), BuildError::ZeroWidth(_)));
    }
    // mismatched
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", 3);
    let c = b.input("c", 4);
    let z = b.konst(false);
    let (s, co) = ripple_adder(&mut b, &a, &c, z);
    assert!(s.is_empty());
    assert_eq!(co, b.placeholder());
    assert!(matches!(
        b.finish().unwrap_err(),
        BuildError::WidthMismatch { .. }
    ));
}

fn fails(f: impl FnOnce(&mut NetlistBuilder)) -> BuildError {
    let mut b = NetlistBuilder::new("top");
    f(&mut b);
    b.finish().unwrap_err()
}

#[test]
fn library_blocks_reject_bad_shapes() {
    // mux tree: no inputs, ragged inputs, wrong select width.
    assert!(matches!(
        fails(|b| drop(mux_tree(b, &[], &Vec::new()))),
        BuildError::ZeroWidth(_)
    ));
    assert!(matches!(
        fails(|b| {
            let x = b.input("x", 2);
            let y = b.input("y", 3);
            let s = b.input("s", 1);
            mux_tree(b, &[x, y], &s);
        }),
        BuildError::WidthMismatch { .. }
    ));
    assert!(matches!(
        fails(|b| {
            let x = b.input("x", 2);
            let y = b.input("y", 2);
            let s = b.input("s", 3);
            mux_tree(b, &[x, y], &s);
        }),
        BuildError::WidthMismatch { .. }
    ));
    // decoder: zero select, too many select bits, n out of range.
    assert!(matches!(
        fails(|b| drop(decoder(b, &Vec::new(), None))),
        BuildError::ZeroWidth(_)
    ));
    assert!(matches!(
        fails(|b| {
            let s = b.input("s", 3);
            decoder_n(b, &s, None, 9);
        }),
        BuildError::BadParameter(_)
    ));
    assert!(matches!(
        fails(|b| {
            let s = b.input("s", 3);
            decoder_n(b, &s, None, 0);
        }),
        BuildError::BadParameter(_)
    ));
    // constant too wide for the bus
    assert!(matches!(
        fails(|b| {
            let a = b.input("a", 4);
            equals_const(b, &a, 16);
        }),
        BuildError::BadParameter(_)
    ));
    // register file shapes
    for cfg in [
        RegFileCfg {
            regs: 0,
            width: 4,
            read_ports: 1,
            write_ports: 1,
        },
        RegFileCfg {
            regs: 4,
            width: 0,
            read_ports: 1,
            write_ports: 1,
        },
        RegFileCfg {
            regs: 4,
            width: 4,
            read_ports: 0,
            write_ports: 1,
        },
        RegFileCfg {
            regs: 4,
            width: 4,
            read_ports: 1,
            write_ports: 0,
        },
    ] {
        assert!(
            matches!(
                fails(|b| drop(regfile_module(b, cfg))),
                BuildError::ZeroWidth(_)
            ),
            "{cfg:?}"
        );
    }
    assert!(matches!(
        fails(|b| drop(regfile_module(
            b,
            RegFileCfg {
                regs: 1,
                width: 4,
                read_ports: 1,
                write_ports: 1
            }
        ))),
        BuildError::BadParameter(_)
    ));
    assert!(matches!(
        fails(|b| drop(regfile_module(
            b,
            RegFileCfg {
                regs: 4,
                width: 4,
                read_ports: MAX_PORTS + 1,
                write_ports: 1
            }
        ))),
        BuildError::BadParameter(_)
    ));
    // stack shapes
    for cfg in [
        StackCfg { depth: 0, width: 4 },
        StackCfg { depth: 3, width: 0 },
    ] {
        assert!(matches!(
            fails(|b| drop(stack_module(b, cfg))),
            BuildError::ZeroWidth(_)
        ));
    }
}

#[test]
fn regfile_and_stack_port_mismatches_are_errors() {
    let cfg = RegFileCfg {
        regs: 4,
        width: 4,
        read_ports: 1,
        write_ports: 1,
    };
    // wrong number of write/read ports passed
    assert!(matches!(
        fails(|b| {
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            regfile(b, cfg, clk, rst, &[], &[]);
        }),
        BuildError::WidthMismatch { .. }
    ));
    // wrong address / data widths
    assert!(matches!(
        fails(|b| {
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            let w = WritePort {
                we: clk,
                addr: b.input("wa", 3),
                data: b.input("wd", 4),
            };
            let r = b.input("ra", 2);
            regfile(b, cfg, clk, rst, &[w], &[r]);
        }),
        BuildError::WidthMismatch { .. }
    ));
    assert!(matches!(
        fails(|b| {
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            let w = WritePort {
                we: clk,
                addr: b.input("wa", 2),
                data: b.input("wd", 5),
            };
            let r = b.input("ra", 2);
            regfile(b, cfg, clk, rst, &[w], &[r]);
        }),
        BuildError::WidthMismatch { .. }
    ));
    assert!(matches!(
        fails(|b| {
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            let w = WritePort {
                we: clk,
                addr: b.input("wa", 2),
                data: b.input("wd", 4),
            };
            let r = b.input("ra", 3);
            regfile(b, cfg, clk, rst, &[w], &[r]);
        }),
        BuildError::WidthMismatch { .. }
    ));
    // stack data width
    assert!(matches!(
        fails(|b| {
            let c = b.input_bit("c");
            let d = b.input("d", 3);
            stack(b, StackCfg { depth: 3, width: 4 }, c, c, &d, c, c);
        }),
        BuildError::WidthMismatch { .. }
    ));
}

#[test]
fn unknown_nets_ports_modules_and_foreign_signals() {
    assert!(matches!(
        fails(|b| {
            let a = b.input("a", 1);
            b.drive_output("ghost", &a);
        }),
        BuildError::UnknownPort(_)
    ));
    assert!(matches!(
        fails(|b| drop(b.instance("u", "ghost", &[]))),
        BuildError::UnknownModule(_)
    ));
    // a signal minted by another builder (out of range here)
    let mut other = NetlistBuilder::new("other");
    let far = other.wires("w", 200);
    assert_eq!(
        fails(|b| {
            b.input("a", 1);
            b.not(far[150]);
        }),
        BuildError::ForeignSignal
    );
    assert_eq!(
        fails(|b| {
            b.input("a", 1);
            b.output_bus("y", &vec![far[150]]);
        }),
        BuildError::ForeignSignal
    );
}

#[test]
fn observed_duplicate_names_policy() {
    // OBSERVED: duplicate PORT names are rejected; duplicate INSTANCE names
    // and wire hints are not errors, they are uniquified deterministically
    // (u, u_1, u_2 ...), because cell and wire names are generated, not
    // caller-owned identities.
    assert_eq!(
        fails(|b| {
            b.input("a", 1);
            b.output("a", 1);
        }),
        BuildError::DuplicateName("a".into())
    );
    let mut b = NetlistBuilder::new("top");
    b.define_module("m", |m| {
        let x = m.input_bit("x");
        m.output_sig("y", x);
    });
    let a = b.input("a", 1);
    for _ in 0..3 {
        b.instance("u", "m", &[("x", &a)]);
    }
    let nl = b.finish().unwrap();
    let mut names: Vec<_> = nl.modules["top"]
        .instances
        .iter()
        .map(|i| i.name.clone())
        .collect();
    names.sort();
    assert_eq!(names, ["u", "u_1", "u_2"]);
}

#[test]
fn observed_hostile_json_documents_never_panic_the_reader() {
    // The reader belongs to gate-netlist-format; this probes that dependency
    // as the builder's consumers use it.  OBSERVED: malformed documents are
    // `Err`, and nothing panics.  A structurally valid document with a
    // zero-width port was once *accepted* by the reader (the width assert
    // lives in `Port::new`, which serde does not call).  Since the format's
    // hardened reader checks every width against `1..=MAX_WIDTH` at read
    // time, it is now refused too (fail closed).
    for doc in [
        "",
        "{",
        "null",
        "[]",
        r#"{"format":"HNL","version":"0.1.0","top":"t","modules":{"t":{"ports":[{"name":"a","dir":"input","width":-1}]}}}"#,
        r#"{"format":"HNL","version":"0.1.0","top":"t","modules":{"t":{"ports":[{"name":"a","dir":"input","width":99999999999999999999}]}}}"#,
        r#"{"format":"HNL","version":"0.1.0","top":"t","modules":{"t":{"ports":[{"name":"a","dir":"sideways","width":1}]}}}"#,
        r#"{"format":"NOPE","version":"0.1.0","top":"t","modules":{}}"#,
        r#"{"format":"HNL","version":"9.0.0","top":"t","modules":{}}"#,
    ] {
        assert!(Netlist::from_json(doc).is_err(), "{doc}");
    }
    let zero = r#"{"format":"HNL","version":"0.1.0","top":"t","modules":{"t":{"ports":[{"name":"a","dir":"input","width":0}]}}}"#;
    let e = Netlist::from_json(zero).expect_err("a zero width is refused by the reader");
    assert!(e.to_string().contains("width 0"), "{e}");
}
