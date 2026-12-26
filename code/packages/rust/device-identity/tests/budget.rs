//! DV-P6: DIO06's budget. Work depends on the crate's caps, never on how much
//! a device or a caller put in: every case here is far over every cap, and is
//! measured in bytes allocated (counted work, not time).

use coding_adventures_test_bootstrap::counting_alloc::measure;
use device_identity::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// DIO06's heap budget for one case.
const HEAP: u64 = 1 << 20;

fn allocated(f: impl FnOnce()) -> u64 {
    let ((), stats) = measure(f);
    stats
        .expect("the counting allocator is installed")
        .bytes_allocated
}

/// A parsed ID whose public fields were filled by hand, far past every cap.
fn huge() -> DeviceId1284 {
    let mut id = parse_device_id(b"SN:TEST0001;").unwrap();
    id.manufacturer = Some("m".repeat(4 << 20));
    id.model = Some("\u{1}".repeat(4 << 20));
    id.command_sets = vec!["c".repeat(100_000); 500];
    id.fields = vec![("k".repeat(10_000), "v".repeat(10_000)); 500];
    id
}

fn holds(apply: fn(&mut DeviceIdentity, &DeviceId1284)) -> bool {
    let id = huge();
    let mut identity = DeviceIdentity::new(DeviceAddress::Ble {
        id: BoundedText::cut("b"),
    });
    allocated(|| apply(&mut identity, &id)) <= HEAP
}

#[test]
fn dv_p6_apply_is_bounded_whatever_the_fields_hold() {
    assert!(holds(DeviceIdentity::apply_device_id));
    // Mutant: copies every command set it is given.
    assert!(!holds(|identity, id| {
        let copy = id.command_sets.clone();
        identity.apply_device_id(id);
        drop(copy);
    }));
}

#[test]
fn dv_p6_formatting_is_bounded() {
    let id = huge();
    let cost = allocated(|| drop(format!("{id:?}")));
    assert!(cost < 4_096, "{cost}");
    // Negative control: printing the public fields costs what they hold.
    assert!(allocated(|| drop(format!("{:?}", id.fields))) > HEAP);
}

#[test]
fn dv_p6_cut_reads_a_bounded_prefix() {
    let cut = |text: &str| BoundedText::cut(text).as_str().to_string();
    let invisible = "\u{1}".repeat(MAX_CUT_SCAN_BYTES);
    assert_eq!(cut(&format!("{invisible}x")), "");
    assert_eq!(cut(&format!("{}x", &invisible[1..])), "x");
    // Mutant: reads until it has 128 bytes, however far that is.
    let mutant = |t: &str| {
        t.chars()
            .filter(|c| !c.is_control())
            .take(128)
            .collect::<String>()
    };
    assert_ne!(mutant(&format!("{invisible}x")), "");
}

/// The most work `parse_device_id` can be given: refused past 65,535 bytes,
/// and bounded below it for the worst shapes.
#[test]
fn dv_p6_parse_is_bounded_on_the_worst_inputs() {
    let over = vec![b';'; MAX_DEVICE_ID_BYTES + 1];
    let cost = allocated(|| assert_eq!(parse_device_id(&over), Err(IdError::TooLong)));
    assert_eq!(cost, 0);
    for unit in ["A:;", "SN:x;", "Q:abcd;", ";", "S:serial-number;", "\0"] {
        let text = unit.repeat(MAX_DEVICE_ID_BYTES / unit.len());
        let cost = allocated(|| drop(parse_device_id(text.as_bytes())));
        // 4 KiB of input has a 1 MiB budget; this is 16 times the input.
        assert!(cost <= 16 * HEAP, "{unit:?}: {cost}");
    }
}
