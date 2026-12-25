//! NIB00 N18: the port built-ins `port_read`, `port_write`, `ram_port_write`
//! and `nib.E29-port-selector` (#22963).
//!
//! The reference interpreter's table (`nib-semantics/tests/ports.rs`) has the
//! same rows, so the production frontend and the oracle are held to one list.

use nib_type_checker::{check_source, PortBuiltin};

/// The id of the first refusal, or `None` if the program is accepted.
fn id_of(src: &str) -> Option<String> {
    let r = check_source(src);
    if r.ok {
        None
    } else {
        let msg = &r.errors.first().expect("a diagnostic").message;
        Some(msg.split(':').next().unwrap_or("").to_string())
    }
}

/// `fn main() -> u8 { BODY }`.
fn body(b: &str) -> String {
    format!("fn main() -> u8 {{ {b} }}")
}

#[test]
fn every_shape_of_port_program_is_accepted() {
    for src in [
        "port_write(0, 1); return 0;",
        "port_write(15, 15); return 0;",
        "port_write(0x0F, 0xF); return 0;",
        "port_write(((3)), 1); return 0;",
        "ram_port_write(0, 1); return 0;",
        "ram_port_write(3, 15); return 0;",
        "let v: u4 = port_read(0); port_write(1, v); return 0;",
        "port_read(15); return 0;",
        "port_write(0, port_read(0) +% 1); return 0;",
        "for i: u4 in 0..4 { port_write(0, i); } return 0;",
        "let b: u8 = 0xAB; port_write(0, lo(b)); port_write(1, hi(b)); return 0;",
        "return widen(port_read(0));",
    ] {
        assert_eq!(id_of(&body(src)), None, "{src}");
    }
}

#[test]
fn each_misuse_has_its_id() {
    for (src, id) in [
        ("port_write(16, 1);", "E29-port-selector"),
        ("let x: u4 = port_read(16);", "E29-port-selector"),
        ("ram_port_write(4, 1);", "E29-port-selector"),
        ("let p: u4 = 0; port_write(p, 1);", "E29-port-selector"),
        ("port_write(1 + 1, 1);", "E29-port-selector"),
        ("port_write(~0, 1);", "E29-port-selector"),
        ("port_write(port_read(0), 1);", "E29-port-selector"),
        ("port_write(99999999999999999999, 1);", "E29-port-selector"),
        ("port_write(0);", "E07-arity"),
        ("port_write(0, 1, 2);", "E07-arity"),
        ("let x: u4 = port_read();", "E07-arity"),
        ("let x: u4 = port_read(0, 1);", "E07-arity"),
        ("ram_port_write();", "E07-arity"),
        ("port_write(0, 16);", "E01-literal-range"),
        ("let b: u8 = 1; port_write(0, b);", "E08-arg-type"),
        ("ram_port_write(0, true);", "E08-arg-type"),
        ("let x: u8 = port_read(0);", "E02-type-mismatch"),
        ("let x: u4 = port_write(0, 1);", "E23-void-value"),
        ("let port_read: u4 = 0;", "E12-duplicate-local"),
        ("return port_write;", "E09-unknown-name"),
        ("for i: u4 in 0..port_read(0) { }", "E18-for-bound-nonconst"),
    ] {
        let program = body(&format!("{src} return 0;"));
        assert_eq!(
            id_of(&program).as_deref(),
            Some(format!("nib.{id}").as_str()),
            "{program}"
        );
    }
}

#[test]
fn the_names_cannot_be_declared_and_a_const_is_not_a_selector() {
    for name in ["port_read", "port_write", "ram_port_write"] {
        let program = format!("fn {name}() {{ }} fn main() {{ }}");
        assert_eq!(id_of(&program).as_deref(), Some("nib.E11-duplicate-global"));
        assert!(PortBuiltin::from_name(name).is_some_and(|p| p.name() == name));
    }
    assert_eq!(
        id_of("const P: u4 = 0; fn main() { port_write(P, 1); }").as_deref(),
        Some("nib.E29-port-selector")
    );
    assert_eq!(
        id_of("static s: u4 = port_read(0); fn main() { }").as_deref(),
        Some("nib.E24-nonconst-init")
    );
    assert!(PortBuiltin::from_name("Port_write").is_none());
}
