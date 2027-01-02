//! VOS-005 PR#4: the board validator.
//!
//! Every claim is executed: the empty board validates, a valid board
//! serves through its map, each rejection names its first bad range,
//! the exact-size boundary is admitted, and content errors report
//! before position errors.

use emu_core::{
    bus_access, validate_board, Access, Bus, BusMap, BusRange, BusReply, BusRequest, Device,
    MapError, Perms, RamDevice, Width, MAX_DEVICES, MAX_RANGES, RAM_BYTES,
};

fn w(units: u8) -> Width {
    Width::new(units).unwrap()
}

fn range(space: u8, base: u64, size: u64, device: u8) -> BusRange {
    BusRange::new(space, base, size, device, Perms::new(true, true))
}

fn board_list(items: &[BusRange]) -> ([BusRange; MAX_RANGES], u8) {
    let mut ranges = [range(0, 0, 1, 0); MAX_RANGES];
    // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
    #[allow(clippy::needless_range_loop)]
    for i in 0..MAX_RANGES {
        match items.get(i) {
            Some(r) => ranges[i] = *r,
            None => break,
        }
    }
    (ranges, items.len() as u8)
}

fn validate(items: &[BusRange]) -> Result<BusMap, MapError> {
    let (ranges, len) = board_list(items);
    validate_board::<RamDevice>(ranges, len)
}

#[test]
fn empty_board_validates_to_empty_map() {
    let map = validate(&[]).unwrap();
    assert!(map.is_empty());
    assert_eq!(map.len(), 0);
}

#[test]
fn valid_board_serves_through_its_map() {
    let map = validate(&[range(0, 0, 16, 0), range(0, 16, 16, 0)]).unwrap();
    assert_eq!(map.len(), 2);
    let bus: Bus<RamDevice> = Bus::new(map, [RamDevice::init(); MAX_DEVICES]);
    let store = BusRequest::new(0, Access::Store, 4, w(4), 0xAABBCCDD);
    let (bus, reply) = bus_access(bus, store, 0);
    assert!(matches!(reply, BusReply::Done { .. }));
    let (_, reply) = bus_access(bus, BusRequest::new(0, Access::Load, 4, w(4), 0), 1);
    match reply {
        BusReply::Done { data, .. } => assert_eq!(data, 0xAABBCCDD),
        BusReply::Fault(fault) => panic!("expected a value, got fault {fault:?}"),
    }
}

#[test]
fn unknown_device_fails_the_build() {
    assert_eq!(
        validate(&[range(0, 0, 16, MAX_DEVICES as u8)]),
        Err(MapError::UnknownDevice)
    );
    assert_eq!(
        validate(&[range(0, 0, 16, 255)]),
        Err(MapError::UnknownDevice)
    );
}

#[test]
fn oversized_range_fails_the_build() {
    assert_eq!(
        validate(&[range(0, 0, RAM_BYTES as u64 + 1, 0)]),
        Err(MapError::Oversized)
    );
}

#[test]
fn exact_size_range_is_admitted() {
    let map = validate(&[range(0, 0, RAM_BYTES as u64, 0)]).unwrap();
    assert_eq!(map.len(), 1);
}

#[test]
fn admission_failures_propagate() {
    assert_eq!(
        validate(&[range(1, 0, 8, 0), range(0, 8, 8, 0)]),
        Err(MapError::Unsorted)
    );
    assert_eq!(
        validate(&[range(0, 0, 16, 0), range(0, 8, 16, 0)]),
        Err(MapError::Overlap)
    );
    assert_eq!(validate(&[range(0, u64::MAX, 1, 0)]), Err(MapError::Wrap));
    assert_eq!(validate(&[range(0, 0, 0, 0)]), Err(MapError::ZeroSize));
}

#[test]
fn content_errors_report_before_position_errors() {
    // The second range is both unsorted and unknown: the validator
    // names the device, not the order.
    assert_eq!(
        validate(&[range(1, 0, 8, 0), range(0, 8, 8, MAX_DEVICES as u8)]),
        Err(MapError::UnknownDevice)
    );
}
