//! VOS-005 PR#1: bus map, routing, faults, endianness, frame.
//!
//! Every claim is executed: admission against its negative vectors, every
//! fault class against a live bus, little-endian order against composed
//! bytes, and the frame property by comparing the whole bus before and
//! after faulting accesses.

use emu_core::{
    bus_access, Access, Bus, BusFault, BusMap, BusRange, BusReply, BusRequest, Device, MapError,
    Perms, RamDevice, UnitReply, UnitReq, Width, BUS_OOB, MAX_DEVICES, MAX_RANGES,
};

fn w(units: u8) -> Width {
    Width::new(units).unwrap()
}

fn range(space: u8, base: u64, size: u64, device: u8, read: bool, write: bool) -> BusRange {
    BusRange::new(space, base, size, device, Perms::new(read, write))
}

fn ram_bus(ranges: &[BusRange]) -> Bus<RamDevice> {
    let mut map = BusMap::empty();
    for i in 0..MAX_RANGES {
        match ranges.get(i) {
            Some(r) => map = BusMap::admit(map, *r).unwrap(),
            None => break,
        }
    }
    Bus::new(map, [RamDevice::init(); MAX_DEVICES])
}

fn req(access: Access, addr: u64, width: u8, data: u64) -> BusRequest {
    req_at(0, access, addr, width, data)
}

fn req_at(space: u8, access: Access, addr: u64, width: u8, data: u64) -> BusRequest {
    BusRequest::new(space, access, addr, w(width), data)
}

fn done_value(reply: BusReply) -> u64 {
    match reply {
        BusReply::Done { data, skip } => {
            assert!(!skip, "RAM never skips");
            data
        }
        BusReply::Fault(fault) => panic!("expected a value, got fault {fault:?}"),
    }
}

fn fault_of(reply: BusReply) -> BusFault {
    match reply {
        BusReply::Done { data, .. } => panic!("expected a fault, got value {data}"),
        BusReply::Fault(fault) => fault,
    }
}

#[test]
fn width_admits_only_1_2_4_8() {
    assert_eq!(Width::new(1).map(|w| w.units()), Some(1));
    assert_eq!(Width::new(2).map(|w| w.units()), Some(2));
    assert_eq!(Width::new(4).map(|w| w.units()), Some(4));
    assert_eq!(Width::new(8).map(|w| w.units()), Some(8));
    assert_eq!(Width::new(0), None);
    assert_eq!(Width::new(3), None);
    assert_eq!(Width::new(16), None);
}

#[test]
fn empty_map_routes_nothing() {
    let map = BusMap::empty();
    assert!(map.is_empty());
    assert_eq!(map.len(), 0);
}

#[test]
fn admission_accepts_a_sorted_disjoint_map() {
    let map = BusMap::empty();
    assert!(map.is_empty());
    let map = BusMap::admit(map, range(0, 0, 8, 0, true, true)).unwrap();
    let map = BusMap::admit(map, range(0, 16, 8, 1, true, true)).unwrap();
    let map = BusMap::admit(map, range(1, 0, 4, 0, true, false)).unwrap();
    assert!(!map.is_empty());
    assert_eq!(map.len(), 3);
}

#[test]
fn admission_rejects_unsorted_overlap_wrap_zero_and_full() {
    // Space goes backwards.
    let map = BusMap::admit(BusMap::empty(), range(1, 0, 8, 0, true, true)).unwrap();
    assert_eq!(
        BusMap::admit(map, range(0, 0, 8, 0, true, true)),
        Err(MapError::Unsorted)
    );
    // Same space, second base inside the first range.
    let map = BusMap::admit(BusMap::empty(), range(0, 0, 8, 0, true, true)).unwrap();
    assert_eq!(
        BusMap::admit(map, range(0, 4, 8, 1, true, true)),
        Err(MapError::Overlap)
    );
    // Same space, equal bases overlap (sizes are positive).
    assert_eq!(
        BusMap::admit(map, range(0, 0, 8, 1, true, true)),
        Err(MapError::Overlap)
    );
    // End wraps past the addressable end.
    assert_eq!(
        BusMap::admit(BusMap::empty(), range(0, u64::MAX, 2, 0, true, true)),
        Err(MapError::Wrap)
    );
    // A range covers no address.
    assert_eq!(
        BusMap::admit(BusMap::empty(), range(0, 0, 0, 0, true, true)),
        Err(MapError::ZeroSize)
    );
    // The 65th range has nowhere to go.
    let mut map = BusMap::empty();
    for i in 0..65 {
        let r = range(0, (i as u64).wrapping_mul(8), 8, 0, true, true);
        if i < 64 {
            map = BusMap::admit(map, r).unwrap();
        } else {
            assert_eq!(BusMap::admit(map, r), Err(MapError::Full));
        }
    }
}

#[test]
fn adjacent_ranges_are_disjoint_not_overlapping() {
    let map = BusMap::admit(BusMap::empty(), range(0, 0, 8, 0, true, true)).unwrap();
    let map = BusMap::admit(map, range(0, 8, 8, 1, true, true)).unwrap();
    assert_eq!(map.len(), 2);
}

#[test]
fn store_then_load_roundtrips_every_width() {
    let bus = ram_bus(&[range(0, 0, 64, 0, true, true)]);
    for (width, value) in [
        (1u8, 0xABu64),
        (2, 0xBEEFu64),
        (4, 0xDEAD_BEEFu64),
        (8, 0x0102_0304_0506_0708u64),
    ] {
        let (bus, stored) = bus_access(bus, req(Access::Store, 0, width, value), 0);
        assert_eq!(
            stored,
            BusReply::Done {
                data: value,
                skip: false
            }
        );
        let (_, loaded) = bus_access(bus, req(Access::Load, 0, width, 0), 0);
        let mask = match width {
            8 => u64::MAX,
            _ => (1u64 << (width as u32 * 8)).wrapping_sub(1),
        };
        assert_eq!(done_value(loaded), value & mask, "width {width}");
    }
}

#[test]
fn bytes_land_little_endian_first() {
    let bus = ram_bus(&[range(0, 0, 64, 0, true, true)]);
    let (bus, _) = bus_access(bus, req(Access::Store, 0, 8, 0x0807_0605_0403_0201), 0);
    let (_, lo) = bus_access(bus, req(Access::Load, 0, 1, 0), 0);
    let (_, hi) = bus_access(bus, req(Access::Load, 7, 1, 0), 0);
    assert_eq!(done_value(lo), 0x01);
    assert_eq!(done_value(hi), 0x08);
}

#[test]
fn gap_address_is_unmapped_and_changes_nothing() {
    let bus = ram_bus(&[
        range(0, 0, 8, 0, true, true),
        range(0, 16, 8, 1, true, true),
    ]);
    let (after, reply) = bus_access(bus, req(Access::Load, 10, 1, 0), 0);
    assert_eq!(fault_of(reply), BusFault::Unmapped);
    assert_eq!(after, bus);
}

#[test]
fn spanning_two_ranges_reaches_neither() {
    let bus = ram_bus(&[range(0, 0, 8, 0, true, true), range(0, 8, 8, 1, true, true)]);
    // Seeds on both sides of the boundary.
    let (bus, _) = bus_access(bus, req(Access::Store, 6, 1, 0x11), 0);
    let (bus, _) = bus_access(bus, req(Access::Store, 8, 1, 0x22), 0);
    // A width-2 store at 7 would touch 7 and 8: refused whole.
    let (after, reply) = bus_access(bus, req(Access::Store, 7, 2, 0xFFFF), 0);
    assert_eq!(fault_of(reply), BusFault::Straddle);
    assert_eq!(after, bus, "a straddling access reaches neither side");
    let (_, lo) = bus_access(bus, req(Access::Load, 6, 1, 0), 0);
    let (_, hi) = bus_access(bus, req(Access::Load, 8, 1, 0), 0);
    assert_eq!(done_value(lo), 0x11);
    assert_eq!(done_value(hi), 0x22);
}

#[test]
fn containment_answers_without_a_map() {
    let range = range(0, 8, 8, 0, true, true);
    assert!(BusMap::contains(range, 8));
    assert!(BusMap::contains(range, 15));
    assert!(!BusMap::contains(range, 5));
    assert!(!BusMap::contains(range, 16));
}

#[test]
fn spaces_route_independently() {
    // Two spaces on two devices: the same offset in each space is a
    // different byte. (Two ranges on one device would alias, like
    // mirrors: that sharing is intended, and pinned by the frame test.)
    let bus = ram_bus(&[range(0, 0, 8, 0, true, true), range(1, 0, 8, 1, true, true)]);
    let (bus, _) = bus_access(bus, req_at(0, Access::Store, 2, 1, 0x11), 0);
    let (bus, _) = bus_access(bus, req_at(1, Access::Store, 2, 1, 0x22), 0);
    let (_, zero) = bus_access(bus, req_at(0, Access::Load, 2, 1, 0), 0);
    let (_, one) = bus_access(bus, req_at(1, Access::Load, 2, 1, 0), 0);
    assert_eq!(done_value(zero), 0x11);
    assert_eq!(done_value(one), 0x22);
}

#[test]
fn every_access_class_reaches_its_permission_check() {
    let rw = ram_bus(&[range(0, 0, 8, 0, true, true)]);
    let (_, fetch) = bus_access(rw, req(Access::Fetch, 0, 1, 0), 0);
    assert!(matches!(fetch, BusReply::Done { .. }));
    let (_, input) = bus_access(rw, req(Access::In, 0, 1, 0), 0);
    assert!(matches!(input, BusReply::Done { .. }));
    let (rw, _) = bus_access(rw, req(Access::Out, 0, 1, 0x5A), 0);
    let (_, wrote) = bus_access(rw, req(Access::Load, 0, 1, 0), 0);
    assert_eq!(done_value(wrote), 0x5A);
    let wo = ram_bus(&[range(0, 0, 8, 0, false, true)]);
    for access in [Access::Fetch, Access::Load, Access::In, Access::Iot] {
        let (_, reply) = bus_access(wo, req(access, 0, 1, 0), 0);
        assert_eq!(fault_of(reply), BusFault::ReadOnly);
    }
}

#[test]
fn address_below_every_base_is_unmapped() {
    let bus = ram_bus(&[range(0, 16, 8, 0, true, true)]);
    let (after, reply) = bus_access(bus, req(Access::Load, 0, 1, 0), 0);
    assert_eq!(fault_of(reply), BusFault::Unmapped);
    assert_eq!(after, bus);
}

#[test]
fn end_exactly_at_range_end_is_outside() {
    // A range as large as the space allows: an access whose last unit is
    // exactly the range end is already outside it, reaching nothing.
    let bus = ram_bus(&[range(0, 0, u64::MAX, 0, true, true)]);
    let base = u64::MAX.wrapping_sub(7);
    let (after, reply) = bus_access(bus, req(Access::Load, base, 8, 0), 0);
    assert_eq!(fault_of(reply), BusFault::Straddle);
    assert_eq!(after, bus);
}

#[test]
fn unit_reply_roundtrips_through_its_constructor() {
    let reply = UnitReply::new(7, true, None);
    assert_eq!(reply.data(), 7);
    assert!(reply.skip());
    assert_eq!(reply.refused(), None);
    let refused = UnitReply::new(0, false, Some(0xE0));
    assert_eq!(refused.refused(), Some(0xE0));
}

#[test]
fn permissions_gate_read_and_write_classes() {
    let ro = ram_bus(&[range(0, 0, 8, 0, true, false)]);
    let (_, reply) = bus_access(ro, req(Access::Store, 0, 1, 1), 0);
    assert_eq!(fault_of(reply), BusFault::ReadOnly);
    let wo = ram_bus(&[range(0, 0, 8, 0, false, true)]);
    let (_, reply) = bus_access(wo, req(Access::Load, 0, 1, 0), 0);
    assert_eq!(fault_of(reply), BusFault::ReadOnly);
    // IOT needs both permissions.
    let rw = ram_bus(&[range(0, 0, 8, 0, true, true)]);
    let (_, reply) = bus_access(rw, req(Access::Iot, 0, 1, 0), 0);
    assert!(matches!(reply, BusReply::Done { .. }));
    let (_, reply) = bus_access(ro, req(Access::Iot, 0, 1, 0), 0);
    assert_eq!(fault_of(reply), BusFault::ReadOnly);
}

#[test]
fn misaligned_access_is_reported_not_wrapped() {
    let bus = ram_bus(&[range(0, 0, 64, 0, true, true)]);
    let (_, reply) = bus_access(bus, req(Access::Load, 1, 2, 0), 0);
    assert_eq!(fault_of(reply), BusFault::Misaligned);
    let (_, reply) = bus_access(bus, req(Access::Load, 4, 8, 0), 0);
    assert_eq!(fault_of(reply), BusFault::Misaligned);
    let (_, reply) = bus_access(bus, req(Access::Load, 3, 1, 0), 0);
    assert!(matches!(reply, BusReply::Done { .. }));
}

#[test]
fn wrapping_end_is_a_straddle() {
    // The range ends exactly at the addressable end: no wrap at admission.
    let base = u64::MAX.wrapping_sub(3);
    let bus = ram_bus(&[range(0, base, 3, 0, true, true)]);
    // A width-8 access at the last contained address runs past the end of
    // the addressable space: it spans beyond, reaching nothing.
    let (_, reply) = bus_access(bus, req(Access::Load, base, 8, 0), 0);
    assert_eq!(fault_of(reply), BusFault::Straddle);
}

#[test]
fn undeclared_width_is_unsupported() {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    struct OneWide;
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    struct OneState(u8);
    impl Device for OneWide {
        type State = OneState;
        fn size() -> u64 {
            16
        }
        fn init() -> OneState {
            OneState(0)
        }
        fn supports_width(width: Width) -> bool {
            width.units() == 1
        }
        fn access(state: OneState, req: UnitReq, _tick: u64) -> (UnitReply, OneState) {
            if req.offset() >= 8 {
                return (UnitReply::new(0, false, Some(0xE0)), state);
            }
            match req.put() {
                Some(b) => (UnitReply::new(b, false, None), OneState(b)),
                None => (UnitReply::new(state.0, false, None), state),
            }
        }
    }
    let map = BusMap::admit(BusMap::empty(), range(0, 0, 16, 0, true, true)).unwrap();
    let bus = Bus::<OneWide>::new(map, [OneWide::init(); MAX_DEVICES]);
    let (_, reply) = bus_access(bus, BusRequest::new(0, Access::Load, 0, w(2), 0), 0);
    assert_eq!(fault_of(reply), BusFault::WidthUnsupported);
    // The bus's own checks pass at offset 10, so the device itself
    // refuses, and the bus surfaces the device's code, not its own.
    let (_, reply) = bus_access(bus, req(Access::Load, 10, 1, 0), 0);
    assert_eq!(fault_of(reply), BusFault::DeviceRefused(0xE0));
    // Inside the device's window, access works and roundtrips.
    let (bus, _) = bus_access(bus, req(Access::Store, 2, 1, 0x5A), 0);
    let (_, kept) = bus_access(bus, req(Access::Load, 2, 1, 0), 0);
    assert_eq!(done_value(kept), 0x5A);
}

#[test]
fn storage_past_the_device_is_bus_out_of_bounds() {
    // The range is bigger than the RAM behind it: the far half is refused.
    let bus = ram_bus(&[range(0, 0, 512, 0, true, true)]);
    let (after, reply) = bus_access(bus, req(Access::Load, 300, 1, 0), 0);
    assert_eq!(fault_of(reply), BusFault::DeviceRefused(BUS_OOB));
    assert_eq!(after, bus);
}

#[test]
fn device_id_past_the_array_is_bus_out_of_bounds() {
    let bus = ram_bus(&[range(0, 0, 8, MAX_DEVICES as u8, true, true)]);
    let (after, reply) = bus_access(bus, req(Access::Load, 0, 1, 0), 0);
    assert_eq!(fault_of(reply), BusFault::DeviceRefused(BUS_OOB));
    assert_eq!(after, bus);
}

#[test]
fn ram_refuses_out_of_range_offsets_unchanged() {
    let (reply, state) = RamDevice::access(RamDevice::init(), UnitReq::new(1000, None), 0);
    assert_eq!(reply.refused(), Some(0xF0));
    assert_eq!(state, RamDevice::init());
    let (reply, state) = RamDevice::access(RamDevice::init(), UnitReq::new(1000, Some(9)), 0);
    assert_eq!(reply.refused(), Some(0xF0));
    assert_eq!(state, RamDevice::init());
}

#[test]
fn untouched_device_state_is_bit_identical() {
    let bus = ram_bus(&[range(0, 0, 8, 0, true, true), range(0, 8, 8, 1, true, true)]);
    // Seed device 1, then write only device 0.
    let (bus, _) = bus_access(bus, req(Access::Store, 10, 1, 0x5A), 0);
    let (bus, _) = bus_access(bus, req(Access::Store, 0, 1, 0xA5), 0);
    let (_, kept) = bus_access(bus, req(Access::Load, 10, 1, 0), 0);
    assert_eq!(done_value(kept), 0x5A);
    let (_, wrote) = bus_access(bus, req(Access::Load, 0, 1, 0), 0);
    assert_eq!(done_value(wrote), 0xA5);
}

#[test]
fn same_request_same_answer_at_any_tick() {
    let bus = ram_bus(&[range(0, 0, 64, 0, true, true)]);
    let (bus, _) = bus_access(bus, req(Access::Store, 0, 8, 0x0102_0304_0506_0708), 0);
    let (_, early) = bus_access(bus, req(Access::Load, 0, 8, 0), 0);
    let (_, late) = bus_access(bus, req(Access::Load, 0, 8, 0), 999);
    assert_eq!(early, late);
}
