//! CWE-190 / CWE-704 (integer overflow, incorrect conversion) and the
//! out-of-bounds read/write classes that overflowing indices lead to: widths
//! and bit indices near u32::MAX / u64::MAX, sums that would wrap, and every
//! cast site. All must end in a clean error, never a panic or a wrap.
//!
//! (The crate is `forbid(unsafe_code)`: an out-of-range index could at worst
//! panic in safe Rust, never corrupt memory; these tests pin that it does not
//! even panic.)

use gate_netlist_format::{Direction, Instance, Module, Net, NetSlice, Netlist, Port, MAX_WIDTH};

fn doc(width: &str, bits: &str) -> String {
    format!(
        r#"{{"format":"HNL","top":"t","modules":{{"t":{{
          "ports":[{{"name":"a","dir":"input","width":{width}}},{{"name":"y","dir":"output","width":1}}],
          "nets":[],"instances":[{{"name":"g","type":"BUF","connections":{{
            "A":{{"net":"a","bits":{bits}}},"Y":{{"net":"y","bits":[0]}}}}}}]}}}}}}"#
    )
}

#[test]
fn cwe190_widths_around_the_integer_limits() {
    for w in [
        "4294967295",
        "4294967296",
        "4294967297",
        "9223372036854775807",
        "18446744073709551615",
        "18446744073709551616",
        "1e10",
        "-1",
        "65537",
    ] {
        assert!(Netlist::from_json(&doc(w, "[0]")).is_err(), "width {w}");
    }
    assert!(Netlist::from_json(&doc("65536", "[0]")).is_ok());
}

#[test]
fn cwe190_bit_indices_around_the_integer_limits() {
    for bits in [
        "[4294967295]",
        "[4294967294]",
        "[2147483648]",
        "[65536]",
        "[65535]",
    ] {
        // parses (u32 fits), must be flagged by R7 and refused by flatten
        let nl = Netlist::from_json(&doc("1", bits)).unwrap();
        assert!(
            nl.validate().errors.iter().any(|e| e.contains("R7")),
            "{bits}"
        );
        assert!(nl.flatten().is_err(), "{bits}");
    }
    for bits in [
        "[4294967296]",
        "[18446744073709551615]",
        "[-1]",
        "[1.0]",
        "[1e3]",
    ] {
        assert!(Netlist::from_json(&doc("1", bits)).is_err(), "{bits}");
    }
}

#[test]
fn cwe190_sum_of_many_maximal_widths_cannot_wrap() {
    // 1,000 nets of width u32::MAX: the declared-bit sum is ~4.3e12, which
    // would wrap a u32 or even a 32-bit usize; it is accumulated in u64.
    let mut m = Module::new("t");
    for i in 0..1000 {
        m.nets.push(Net {
            name: format!("n{i}"),
            width: u32::MAX,
        });
    }
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), m);
    let r = nl.validate();
    assert!(!r.ok());
    assert!(r.errors.iter().any(|e| e.contains("LIMIT")));
    assert!(nl.flatten().is_err());
}

#[test]
fn cwe190_pin_width_mismatch_with_enormous_slice() {
    // A 70,000-entry slice on a 1-bit pin: width() is exact (no truncation),
    // so R5 fires and flatten reports WidthMismatch.
    let bits: Vec<String> = (0..70_000).map(|_| "0".to_string()).collect();
    let nl = Netlist::from_json(&doc("1", &format!("[{}]", bits.join(",")))).unwrap();
    assert!(nl.validate().errors.iter().any(|e| e.contains("R5")));
    assert!(matches!(
        nl.flatten().unwrap_err(),
        gate_netlist_format::NetlistError::WidthMismatch(_)
    ));
    assert_eq!(
        NetSlice {
            net: "n".into(),
            bits: vec![0; 70_000]
        }
        .width(),
        70_000
    );
}

#[test]
fn cwe704_netslice_range_span_is_capped() {
    // The helper used to allocate lsb..=msb entries: 4 billion for (MAX, 0).
    let ok = NetSlice::range("n", 3, 0);
    assert_eq!(ok.bits, vec![3, 2, 1, 0]);
    let max_ok = NetSlice::range("n", MAX_WIDTH - 1, 0);
    assert_eq!(max_ok.bits.len(), MAX_WIDTH as usize);
    // msb < lsb is an empty slice, as before
    assert!(NetSlice::range("n", 0, 5).bits.is_empty());
    let r = std::panic::catch_unwind(|| NetSlice::range("n", u32::MAX, 0));
    assert!(r.is_err(), "span over MAX_WIDTH must be refused");
}

#[test]
fn cwe704_constructors_assert_zero_width_but_the_loader_never_calls_them() {
    assert!(std::panic::catch_unwind(|| Port::new("a", Direction::Input, 0)).is_err());
    assert!(std::panic::catch_unwind(|| Net::new("n", 0)).is_err());
    // the untrusted path returns Err instead
    assert!(Netlist::from_json(&doc("0", "[0]")).is_err());
}

#[test]
fn cwe125_cwe787_out_of_range_indices_never_panic_in_any_entry_point() {
    // bit indices far outside every net, on inputs, outputs and nested modules
    let mut child = Module::new("c");
    child.ports.push(Port::new("p", Direction::Input, 2));
    child.ports.push(Port::new("q", Direction::Output, 2));
    child.instances.push(
        Instance::new("b", "BUF")
            .connect("A", NetSlice::single("p", u32::MAX))
            .connect("Y", NetSlice::single("q", 7)),
    );
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, 2));
    top.ports.push(Port::new("y", Direction::Output, 2));
    top.instances.push(
        Instance::new("u", "c")
            .connect("p", NetSlice::single("a", 0)) // wrong width too
            .connect(
                "q",
                NetSlice {
                    net: "y".into(),
                    bits: vec![u32::MAX, 0],
                },
            ),
    );
    let mut nl = Netlist::new("top");
    nl.modules.insert("c".into(), child);
    nl.modules.insert("top".into(), top);
    let r = nl.validate();
    assert!(!r.ok());
    assert!(nl.flatten().is_err());
    let _ = nl.stats();
    let _ = nl.to_json().unwrap();
}
