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
//! * `hwvm_*` and `adder4_instance` are documents the existing test suites
//!   of this crate and `hardware-vm` build.

use std::collections::HashMap;

use hdl_ir::expr::LitValue;
use hdl_ir::module::{SensitivityItem, SensitivityKind, Variable};
use hdl_ir::stmt::{CaseItem, Edge};
use hdl_ir::types::RecordField;
use hdl_ir::{
    ContAssign, Direction, Expr, Hir, Instance, Level, Library, Module, Net, NetKind, Parameter,
    Port, Process, Provenance, SourceLang, Stmt, Ty,
};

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
    golden!("adder4_instance"),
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

// ---------------------------------------------------------------------------
// Each side on its own
// ---------------------------------------------------------------------------
//
// A round trip cannot see a mistake the reader and writer share, such as two
// members swapped in both. So every golden document is also built here by
// hand, and the writer and the reader are each held to it separately.

#[test]
fn the_writer_turns_each_value_into_its_golden_text() {
    for (name, compact, pretty) in GOLDEN {
        let value = value_of(name);
        assert_eq!(value.to_json().unwrap(), *compact, "{name}");
        assert_eq!(value.to_json_pretty().unwrap(), *pretty, "{name}");
    }
}

#[test]
fn the_reader_turns_each_golden_text_into_its_value() {
    for (name, compact, pretty) in GOLDEN {
        for text in [compact, pretty] {
            assert_eq!(Hir::from_json(text).unwrap(), value_of(name), "{name}");
        }
    }
}

fn value_of(name: &str) -> Hir {
    match name {
        "sink" => sink(),
        "empty" => Hir::new(""),
        "hwvm_adder" => adder("adder"),
        "hwvm_andgate" => gate(),
        "hwvm_mux" => mux(),
        "adder4_instance" => adder4_instance(),
        other => panic!("no hand-built value for golden {other}"),
    }
}

fn port(name: &str, ty: Ty, direction: Direction) -> Port {
    Port {
        name: name.into(),
        ty,
        direction,
        provenance: None,
    }
}

/// A document with one module that drives one output.
fn one_assign(name: &str, ports: Vec<Port>, target: &str, rhs: Expr) -> Hir {
    let mut m = Module::new(name);
    m.ports = ports;
    m.cont_assigns.push(ContAssign {
        target: Expr::port_ref(target),
        rhs,
        provenance: None,
    });
    let mut hir = Hir::new(name);
    hir.modules.insert(name.into(), m);
    hir
}

fn adder(name: &str) -> Hir {
    one_assign(
        name,
        vec![
            port("a", Ty::vec(4), Direction::In),
            port("b", Ty::vec(4), Direction::In),
            port("sum", Ty::vec(5), Direction::Out),
        ],
        "sum",
        Expr::binary("+", Expr::port_ref("a"), Expr::port_ref("b")),
    )
}

fn gate() -> Hir {
    one_assign(
        "andgate",
        vec![
            port("a", Ty::Bit, Direction::In),
            port("b", Ty::Bit, Direction::In),
            port("y", Ty::Bit, Direction::Out),
        ],
        "y",
        Expr::binary("AND", Expr::port_ref("a"), Expr::port_ref("b")),
    )
}

fn mux() -> Hir {
    one_assign(
        "mux",
        vec![
            port("sel", Ty::Bit, Direction::In),
            port("a", Ty::vec(4), Direction::In),
            port("b", Ty::vec(4), Direction::In),
            port("y", Ty::vec(4), Direction::Out),
        ],
        "y",
        Expr::Ternary {
            cond: Box::new(Expr::port_ref("sel")),
            then_expr: Box::new(Expr::port_ref("a")),
            else_expr: Box::new(Expr::port_ref("b")),
            provenance: None,
        },
    )
}

fn adder4_instance() -> Hir {
    let mut hir = adder("adder4");
    let connections = HashMap::from([("not_a_port".to_string(), Expr::port_ref("a"))]);
    hir.modules
        .get_mut("adder4")
        .unwrap()
        .instances
        .push(Instance {
            name: "i0".into(),
            module: "inner".into(),
            connections,
            parameters: HashMap::new(),
            provenance: None,
        });
    let mut inner = Module::new("inner");
    inner.ports.push(port("x", Ty::Bit, Direction::In));
    hir.modules.insert("inner".into(), inner);
    hir
}

/// Every type, variant, optional field and string escape.
fn sink() -> Hir {
    let p = || Some(Provenance::verilog("a\"b\\c.v", 1, u32::MAX));
    let x = || Expr::net_ref("x");
    let bx = || Box::new(x());
    let lit = |value| Expr::Lit {
        value,
        ty: Ty::Bit,
        provenance: None,
    };
    let tys = [
        Ty::Bit,
        Ty::Vec { width: 0 },
        Ty::Int,
        Ty::Bool,
        Ty::Real,
        Ty::Unknown,
        Ty::Array {
            size: u32::MAX,
            element: Box::new(Ty::Vec { width: 8 }),
        },
        Ty::Record {
            fields: vec![
                RecordField {
                    name: "f".into(),
                    ty: Box::new(Ty::Bit),
                },
                RecordField {
                    name: "g".into(),
                    ty: Box::new(Ty::Record { fields: vec![] }),
                },
            ],
        },
    ];
    let lits: Vec<Expr> = [
        LitValue::Int(i64::MIN),
        LitValue::Int(i64::MAX),
        LitValue::Int(0),
        LitValue::Bool(true),
        LitValue::Bool(false),
        LitValue::Float(1.0),
        LitValue::Float(-0.0),
        LitValue::Float(0.1),
        LitValue::Float(1e16),
        LitValue::Float(1.5e-7),
        LitValue::Float(2f64.powi(-25)),
        LitValue::Float(f64::MAX),
        LitValue::Float(5e-324),
        LitValue::Float(1234.5),
        LitValue::Float(0.00001),
        LitValue::Str("q\" b\\ s/ \u{8}\u{c}\n\r\t\u{0}\u{1b}\u{1f}\u{7f} é \u{2028} 😀".into()),
        LitValue::Str(String::new()),
        LitValue::Bits(vec![]),
        LitValue::Bits(vec![0, 1, 255]),
    ]
    .into_iter()
    .map(lit)
    .collect();
    let mut exprs = lits;
    exprs.extend([
        Expr::Lit {
            value: LitValue::Int(1),
            ty: Ty::vec(1),
            provenance: p(),
        },
        x(),
        Expr::VarRef {
            name: "v".into(),
            provenance: p(),
        },
        Expr::port_ref("p"),
        Expr::Slice {
            base: bx(),
            msb: 7,
            lsb: 0,
            provenance: None,
        },
        Expr::Concat {
            parts: vec![],
            provenance: None,
        },
        Expr::Replication {
            count: bx(),
            body: bx(),
            provenance: p(),
        },
        Expr::unary("NOT", x()),
        Expr::binary("+", x(), x()),
        Expr::Ternary {
            cond: bx(),
            then_expr: bx(),
            else_expr: bx(),
            provenance: None,
        },
        Expr::FunCall {
            name: "f".into(),
            args: vec![x()],
            provenance: None,
        },
        Expr::SystemCall {
            name: "$time".into(),
            args: vec![],
            provenance: None,
        },
        Expr::Attr {
            base: bx(),
            name: "event".into(),
            args: vec![x(), x()],
            provenance: p(),
        },
    ]);
    let n = || Stmt::Null { provenance: None };
    let stmts = vec![
        Stmt::Blocking {
            target: x(),
            rhs: x(),
            delay: None,
            provenance: None,
        },
        Stmt::Blocking {
            target: x(),
            rhs: x(),
            delay: Some(bx()),
            provenance: p(),
        },
        Stmt::Nonblocking {
            target: x(),
            rhs: x(),
            delay: Some(bx()),
            provenance: None,
        },
        Stmt::If {
            cond: x(),
            then_branch: vec![],
            else_branch: vec![],
            provenance: None,
        },
        Stmt::If {
            cond: x(),
            then_branch: vec![n()],
            else_branch: vec![n()],
            provenance: p(),
        },
        Stmt::Case {
            expr: x(),
            case_kind: String::new(),
            items: vec![CaseItem {
                choices: vec![x()],
                body: vec![n()],
            }],
            default: None,
            provenance: None,
        },
        Stmt::Case {
            expr: x(),
            case_kind: "casez".into(),
            items: vec![],
            default: Some(vec![]),
            provenance: p(),
        },
        Stmt::For {
            init: Box::new(n()),
            cond: x(),
            step: Box::new(n()),
            body: vec![n()],
            provenance: None,
        },
        Stmt::While {
            cond: x(),
            body: vec![],
            provenance: None,
        },
        Stmt::Repeat {
            count: x(),
            body: vec![n()],
            provenance: None,
        },
        Stmt::Forever {
            body: vec![n()],
            provenance: None,
        },
        Stmt::Wait {
            on: vec![],
            until: None,
            for_: None,
            provenance: None,
        },
        Stmt::Wait {
            on: vec![x()],
            until: Some(bx()),
            for_: Some(bx()),
            provenance: p(),
        },
        Stmt::Delay {
            amount: x(),
            body: vec![],
            provenance: None,
        },
        Stmt::Event {
            events: vec![Edge {
                edge: "posedge".into(),
                expr: x(),
            }],
            body: vec![n()],
            provenance: None,
        },
        Stmt::Assert {
            cond: x(),
            message: None,
            severity: "error".into(),
            provenance: None,
        },
        Stmt::Assert {
            cond: x(),
            message: Some(bx()),
            severity: "warning".into(),
            provenance: p(),
        },
        Stmt::Report {
            message: x(),
            severity: "note".into(),
            provenance: None,
        },
        Stmt::Disable {
            target: "blk".into(),
            provenance: None,
        },
        Stmt::Return {
            value: None,
            provenance: None,
        },
        Stmt::Return {
            value: Some(bx()),
            provenance: p(),
        },
        Stmt::Null {
            provenance: Some(Provenance::unknown()),
        },
        Stmt::ExprStmt {
            expr: x(),
            provenance: None,
        },
    ];
    let mut m = Module::new("m");
    for (i, d) in [Direction::In, Direction::Out, Direction::Inout]
        .into_iter()
        .enumerate()
    {
        m.ports.push(Port {
            name: format!("p{i}"),
            ty: Ty::Bit,
            direction: d,
            provenance: if i == 0 { p() } else { None },
        });
    }
    use NetKind::*;
    for (i, k) in [
        Signal,
        Wire,
        Reg,
        Tri,
        Wand,
        Wor,
        Supply0,
        Supply1,
        ResolvedSignal,
    ]
    .into_iter()
    .enumerate()
    {
        m.nets.push(Net {
            name: format!("n{i}"),
            ty: tys[i % tys.len()].clone(),
            kind: k,
            initial: if i == 0 { Some(x()) } else { None },
            provenance: if i == 0 { p() } else { None },
        });
    }
    m.parameters.push(Parameter {
        name: "W".into(),
        ty: Ty::Int,
        default: Expr::int_lit(8, 32),
        provenance: p(),
    });
    let map: HashMap<String, Expr> = [
        ("zeta", x()),
        ("alpha", x()),
        ("Beta", x()),
        ("", x()),
        ("é", x()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    m.instances.push(Instance {
        name: "u".into(),
        module: "sub".into(),
        connections: map.clone(),
        parameters: HashMap::new(),
        provenance: p(),
    });
    m.instances.push(Instance {
        name: "w".into(),
        module: "sub".into(),
        connections: HashMap::new(),
        parameters: map,
        provenance: None,
    });
    for e in &exprs {
        m.cont_assigns.push(ContAssign {
            target: x(),
            rhs: e.clone(),
            provenance: None,
        });
    }
    m.cont_assigns[0].provenance = p();
    use SensitivityKind::*;
    m.processes.push(Process {
        sensitivity: [Posedge, Negedge, Change, All]
            .into_iter()
            .map(|kind| SensitivityItem { kind, expr: x() })
            .collect(),
        variables: vec![
            Variable {
                name: "i".into(),
                ty: Ty::Int,
                initial: Some(x()),
                provenance: p(),
            },
            Variable {
                name: "j".into(),
                ty: Ty::Int,
                initial: None,
                provenance: None,
            },
        ],
        body: stmts,
        is_initial: false,
        provenance: p(),
    });
    m.processes.push(Process {
        sensitivity: vec![],
        variables: vec![],
        body: vec![],
        is_initial: true,
        provenance: None,
    });
    m.provenance = Some(Provenance::vhdl("a.vhd", 10, 5));
    let mut h = Hir::new("m");
    h.version = "0.9.0".into();
    h.modules.insert("m".into(), m);
    let mut s = Module::new("sub");
    s.level = Level::Structural;
    h.modules.insert("sub".into(), s);
    for name in ["work", "ieee"] {
        let mut lib = Library::new(name);
        let mut u = Module::new("u");
        u.level = Level::Unknown;
        lib.modules.insert("u".into(), u);
        h.libraries.insert(name.into(), lib);
    }
    h.libraries.insert("empty".into(), Library::new("empty"));
    h.provenance = Some(Provenance {
        lang: SourceLang::RubyDsl,
        location: None,
    });
    h
}
