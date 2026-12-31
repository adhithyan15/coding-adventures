//! VOS-005 PR#3: the recording bus against a live RAM bus.
//!
//! Every claim is executed: each access appends its tick, request, and
//! reply in order; padding past the prefix is not an event; a full log
//! still executes the access and latches saturation; saturation never
//! clears.

use emu_core::{
    bus_access, recording_bus_access, Access, Bus, BusEvent, BusLog, BusMap, BusRange, BusReply,
    BusRequest, Device, Perms, RamDevice, Width, MAX_DEVICES, MAX_EVENTS, MAX_RANGES,
};

fn ram_bus() -> Bus<RamDevice> {
    let mut map = BusMap::empty();
    let ranges = [BusRange::new(0, 0, 256, 0, Perms::new(true, true))];
    for i in 0..MAX_RANGES {
        match ranges.get(i) {
            Some(r) => map = BusMap::admit(map, *r).unwrap(),
            None => break,
        }
    }
    Bus::new(map, [RamDevice::init(); MAX_DEVICES])
}

fn store(addr: u64, data: u64) -> BusRequest {
    BusRequest::new(0, Access::Store, addr, Width::new(1).unwrap(), data)
}

fn load(addr: u64) -> BusRequest {
    BusRequest::new(0, Access::Load, addr, Width::new(1).unwrap(), 0)
}

#[test]
fn each_access_appends_tick_request_and_reply_in_order() {
    let bus = ram_bus();
    let log = BusLog::new();
    assert_eq!(log.len(), 0);
    assert!(!log.saturated());
    assert_eq!(log.event(0), None);

    let (bus, log, _) = recording_bus_access(bus, log, store(0, 7), 10);
    let (bus, log, _) = recording_bus_access(bus, log, load(0), 11);
    assert_eq!(log.len(), 2);
    assert!(!log.saturated());

    let first = log.event(0).expect("first access recorded");
    assert_eq!(first.tick(), 10);
    assert_eq!(first.req(), store(0, 7));
    assert_eq!(
        first.reply(),
        BusReply::Done {
            data: 7,
            skip: false,
        }
    );
    let second = log.event(1).expect("second access recorded");
    assert_eq!(second.tick(), 11);
    assert_eq!(second.req(), load(0));
    match second.reply() {
        BusReply::Done { data, .. } => assert_eq!(data, 7),
        BusReply::Fault(fault) => panic!("expected the stored value, got fault {fault:?}"),
    }
    assert_eq!(log.event(2), None);

    // The accesses really executed: RAM holds the store.
    let (_, reply) = bus_access(bus, load(0), 12);
    match reply {
        BusReply::Done { data, .. } => assert_eq!(data, 7),
        BusReply::Fault(fault) => panic!("expected the stored value, got fault {fault:?}"),
    }
}

#[test]
fn faults_are_recorded_like_values() {
    let (_, log, reply) = recording_bus_access(ram_bus(), BusLog::new(), load(300), 4);
    match reply {
        BusReply::Fault(_) => {}
        BusReply::Done { data, .. } => panic!("address 300 is unmapped, got {data}"),
    }
    let event = log.event(0).expect("fault recorded");
    assert_eq!(event.tick(), 4);
    assert_eq!(event.req(), load(300));
    assert!(matches!(event.reply(), BusReply::Fault(_)));
}

#[test]
fn a_full_log_executes_but_drops_and_latches_saturation() {
    let mut bus = ram_bus();
    let mut log = BusLog::new();
    for tick in 0..MAX_EVENTS {
        let (b, l, _) = recording_bus_access(bus, log, store(0, tick as u64), tick as u64);
        bus = b;
        log = l;
    }
    assert_eq!(log.len(), MAX_EVENTS as u16);
    assert!(!log.saturated());

    // One more access: it executes (RAM changes) but is not recorded.
    let (bus, log, _) = recording_bus_access(bus, log, store(0, 99), MAX_EVENTS as u64);
    assert_eq!(log.len(), MAX_EVENTS as u16);
    assert!(log.saturated());

    let (_, reply) = bus_access(bus, load(0), 0);
    match reply {
        BusReply::Done { data, .. } => assert_eq!(data, 99, "the dropped access still executed"),
        BusReply::Fault(fault) => panic!("expected 99, got fault {fault:?}"),
    }
    assert_eq!(
        log.event(MAX_EVENTS as u16),
        None,
        "padding is not an event"
    );

    // Saturation latches: later accesses keep executing and stay dropped.
    let (bus, log, _) = recording_bus_access(bus, log, load(0), 0);
    assert!(log.saturated());
    assert_eq!(log.len(), MAX_EVENTS as u16);
    let _ = bus;
}
