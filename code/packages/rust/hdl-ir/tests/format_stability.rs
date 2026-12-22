//! The JSON text is a public contract: these tests pin it byte for byte.
//!
//! `tests/golden/*.json` were produced by the **serde-era** code (version
//! 0.1.0, `serde_json` 1.0.154) before it was removed, with one change to that
//! code for the capture: its `HashMap` fields were serialised through a
//! `BTreeMap`. `serde` wrote map entries in `HashMap` order, which differs
//! from run to run, so sorted order is one of its possible outputs and the
//! only reproducible one. Nothing in these files was edited by hand. Do not
//! regenerate them from this crate: they exist to catch it changing.
//!
//! * `sink` touches every type, variant, optional field and string escape;
//! * `empty` is `Hir::new("")`;
//! * `hwvm_*` and `adder4_provenance` are documents the existing test suites
//!   of this crate and `hardware-vm` build.

use hdl_ir::{ContAssign, Direction, Expr, Hir, Module, Port, Ty};

macro_rules! golden {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("golden/", $name, ".compact.json")),
            include_str!(concat!("golden/", $name, ".pretty.json")),
        )
    };
}

const GOLDEN: &[(&str, &str, &str)] = &[
    golden!("sink"),
    golden!("empty"),
    golden!("hwvm_adder"),
    golden!("hwvm_andgate"),
    golden!("hwvm_mux"),
    golden!("adder4_provenance"),
];

#[test]
fn golden_documents_round_trip_byte_for_byte() {
    for (name, compact, pretty) in GOLDEN {
        for input in [compact, pretty] {
            let hir = Hir::from_json(input).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(hir.to_json().unwrap(), *compact, "{name}");
            assert_eq!(hir.to_json_pretty().unwrap(), *pretty, "{name}");
        }
    }
}

#[test]
fn compact_and_pretty_read_as_the_same_value() {
    for (name, compact, pretty) in GOLDEN {
        assert_eq!(
            Hir::from_json(compact).unwrap(),
            Hir::from_json(pretty).unwrap(),
            "{name}"
        );
    }
}

/// The writer checked without going through the reader.
#[test]
fn a_hand_built_document_has_the_expected_text() {
    let mut m = Module::new("buf");
    m.ports.push(Port {
        name: "a".into(),
        ty: Ty::vec(4),
        direction: Direction::In,
        provenance: None,
    });
    m.cont_assigns.push(ContAssign {
        target: Expr::net_ref("y"),
        rhs: Expr::int_lit(-3, 4),
        provenance: None,
    });
    let mut hir = Hir::new("buf");
    hir.modules.insert("buf".into(), m);
    assert_eq!(
        hir.to_json().unwrap(),
        concat!(
            r#"{"format":"HIR","version":"0.1.0","top":"buf","modules":{"buf":{"name":"buf","#,
            r#""ports":[{"name":"a","type":{"kind":"vec","width":4},"direction":"in"}],"#,
            r#""nets":[],"parameters":[],"instances":[],"cont_assigns":[{"target":"#,
            r#"{"kind":"net_ref","name":"y"},"rhs":{"kind":"lit","value":-3,"#,
            r#""type":{"kind":"vec","width":4}}}],"processes":[],"level":"behavioral"}},"#,
            r#""libraries":{}}"#
        )
    );
}

/// `HashMap` iteration order differs between two equal maps; the text must not.
#[test]
fn map_members_are_written_in_sorted_order() {
    let mut hir = Hir::new("m");
    for name in ["zeta", "m", "Alpha", "beta", ""] {
        hir.modules.insert(name.into(), Module::new(name));
    }
    let text = hir.to_json().unwrap();
    let at = |k: &str| text.find(&format!("\"{k}\":{{")).unwrap();
    assert!(at("") < at("Alpha") && at("Alpha") < at("beta"));
    assert!(at("beta") < at("m") && at("m") < at("zeta"));
}
