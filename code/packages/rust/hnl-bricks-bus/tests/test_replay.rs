//! # The acceptance test of slice B-cbus
//!
//! 1. The monitor stays silent on the bus traffic of real 4004 programs, taken from
//!    `intel4004-simulator` (the historical oracle), with that traffic answered by the simulator
//!    itself, and again with netlist slaves answering.
//! 2. Each planted slave makes the monitor (and, where it has a shape, the structural check)
//!    refuse the run.
//!
//! This is `tested` evidence on these programs, not a claim.

mod common;

use common::bus::{programs, traffic, Clock};
use common::slaves::{ram_bank, rom_port, Plant};
use common::{clock, module, out, peek};
use hnl_bricks_bus::*;
use hnl_flat::{FlatNetlist, Machine};

fn monitor() -> FlatNetlist {
    module(|b| cbus4_monitor_module(b, &Cbus4Cfg::REAL))
}

/// The netlist slaves of one bus: the ROM port and four RAM banks, one of which may be planted.
fn slaves(rom: Plant, ram: (usize, Plant)) -> Vec<FlatNetlist> {
    let mut v = vec![module(|b| rom_port(b, rom))];
    for bank in 0..4 {
        let plant = if bank == ram.0 { ram.1 } else { Plant::None };
        v.push(module(|b| ram_bank(b, bank, plant)));
    }
    v
}

/// What a run on a bus showed.
#[derive(Debug, Default)]
struct Seen {
    /// The rules that fired in any clock.
    fired: [bool; CBUS4_RULES],
    /// The sticky flags at the end.
    sticky: u64,
    /// Clocks in which the OR of the slaves differed from the oracle.
    wrong_answers: usize,
}

/// Run `clocks` on the monitor, the bus answered by `slaves` (or by the oracle if empty).
fn run(clocks: &[Clock], nets: &[FlatNetlist]) -> Seen {
    let mon = monitor();
    let mut mm = Machine::new(&mon).unwrap();
    let mut sm: Vec<Machine<'_>> = nets.iter().map(|n| Machine::new(n).unwrap()).collect();
    clock(&mon, &mut mm, &|n| u64::from(n == "rst"));
    for (net, m) in nets.iter().zip(sm.iter_mut()) {
        clock(net, m, &|n| u64::from(n == "rst"));
    }
    let mut seen = Seen::default();
    for c in clocks {
        // First ask each slave for a strobe of its own (only a planted one has one): the bus
        // is a wired OR.
        let mut cm_rom = c.cm_rom;
        for (net, m) in nets.iter().zip(&sm) {
            cm_rom |= out(&peek(net, m, &|n| c.input(n, 0)), "cm_rom");
        }
        let bus = Clock { cm_rom, ..*c };
        let mut rdata = 0;
        for (net, m) in nets.iter().zip(sm.iter_mut()) {
            rdata |= out(&clock(net, m, &|n| bus.input(n, 0)), "rdata");
        }
        if nets.is_empty() {
            rdata = c.rdata;
        }
        seen.wrong_answers += usize::from(rdata != c.rdata);
        let o = clock(&mon, &mut mm, &|n| bus.input(n, rdata));
        for (k, f) in seen.fired.iter_mut().enumerate() {
            *f |= (out(&o, "bad") >> k) & 1 == 1;
        }
    }
    let o = clock(&mon, &mut mm, &|_| 0);
    seen.sticky = out(&o, "seen");
    seen
}

fn all_clocks() -> Vec<(&'static str, Vec<Clock>)> {
    programs()
        .iter()
        .map(|p| (p.name, traffic(&p.code)))
        .collect()
}

#[test]
fn the_programs_exercise_every_class_of_traffic() {
    let all: Vec<Clock> = all_clocks().into_iter().flat_map(|(_, c)| c).collect();
    for m in [
        "SRC", "RDM", "WRM", "WRR", "RDR", "WMP", "WR0", "WR1", "WR2", "WR3", "RD0", "RD1", "RD2",
        "RD3", "ADM", "SBM", "FIN", "JUN", "ISZ", "DCL", "WPM",
    ] {
        assert!(all.iter().any(|c| c.is(m)), "{m}");
    }
    for bank in 0..4 {
        assert!(all
            .iter()
            .any(|c| c.src_strobe == 1 && c.cm_ram == 1 << bank));
    }
    // the free opa during SRC walks all sixteen values
    for v in 0..16 {
        assert!(all.iter().any(|c| c.src_strobe == 1 && c.opa == v), "{v}");
    }
    assert!(all.iter().any(|c| c.exec == 0));
}

#[test]
fn the_monitor_accepts_the_simulators_replay() {
    for (name, clocks) in all_clocks() {
        let s = run(&clocks, &[]);
        assert_eq!(s.fired, [false; CBUS4_RULES], "{name}");
        assert_eq!(s.sticky, 0, "{name}");
    }
}

#[test]
fn the_monitor_accepts_the_correct_netlist_slaves_and_they_agree_with_the_oracle() {
    let nets = slaves(Plant::None, (0, Plant::None));
    for n in &nets {
        check_cbus4_slave(n).unwrap();
    }
    for (name, clocks) in all_clocks() {
        let s = run(&clocks, &nets);
        assert_eq!(s.fired, [false; CBUS4_RULES], "{name}");
        assert_eq!((s.sticky, s.wrong_answers), (0, 0), "{name}");
    }
}

/// Run every program with one planted bus and give the union of what was seen.
fn planted(rom: Plant, ram: (usize, Plant)) -> Seen {
    let nets = slaves(rom, ram);
    let mut total = Seen::default();
    for (_, clocks) in all_clocks() {
        let s = run(&clocks, &nets);
        for (t, f) in total.fired.iter_mut().zip(s.fired) {
            *t |= f;
        }
        total.sticky |= s.sticky;
        total.wrong_answers += s.wrong_answers;
    }
    total
}

fn rule(name: &str) -> usize {
    CBUS4_RULE_NAMES.iter().position(|n| *n == name).unwrap()
}

fn assert_rejected(seen: &Seen, name: &str) {
    assert!(seen.fired[rule(name)], "{seen:?}");
    assert_eq!((seen.sticky >> rule(name)) & 1, 1, "{seen:?}");
}

#[test]
fn planted_slave_that_registers_rdata_is_rejected() {
    // the card's first plant, on the ROM port and on a RAM bank
    for (rom, ram) in [
        (Plant::RegisteredRdata, (0, Plant::None)),
        (Plant::None, (0, Plant::RegisteredRdata)),
    ] {
        let s = planted(rom, ram);
        assert_rejected(&s, "idle-rdata");
        assert!(s.wrong_answers > 0);
    }
    let rom = module(|b| rom_port(b, Plant::RegisteredRdata));
    let ram = module(|b| ram_bank(b, 0, Plant::RegisteredRdata));
    for net in [&rom, &ram] {
        let e = check_cbus4_slave(net).unwrap_err();
        assert!(e.contains("does not answer combinationally"), "{e}");
    }
}

#[test]
fn planted_slave_whose_rdata_depends_on_a_strobe_it_drives_is_rejected() {
    // the card's second plant
    let s = planted(Plant::DrivesAStrobe, (0, Plant::None));
    for r in ["no-exec", "src-rom", "both-lines", "opa-class"] {
        assert_rejected(&s, r);
    }
    let e = check_cbus4_slave(&module(|b| rom_port(b, Plant::DrivesAStrobe))).unwrap_err();
    assert!(e.contains("drives `cm_rom`"), "{e}");
}

#[test]
fn planted_slave_that_decodes_opa_during_src_is_rejected() {
    for bank in 0..4 {
        let s = planted(Plant::None, (bank, Plant::DecodesOpaDuringSrc));
        assert_rejected(&s, "idle-rdata");
    }
    let e = check_cbus4_slave(&module(|b| ram_bank(b, 0, Plant::DecodesOpaDuringSrc))).unwrap_err();
    assert!(e.contains("not src_strobe"), "{e}");
}

#[test]
fn planted_slave_that_drives_the_bus_when_not_selected_is_rejected() {
    let s = planted(Plant::None, (1, Plant::DrivesUnselected));
    assert_rejected(&s, "idle-rdata");
    let e = check_cbus4_slave(&module(|b| ram_bank(b, 1, Plant::DrivesUnselected))).unwrap_err();
    assert!(e.contains("does not answer combinationally"), "{e}");
}

/// A read that returns `wdata` answers in exactly the right clocks, so the **monitor alone does
/// not catch it**: no rule fires.  The structural check refuses it, and the comparison with the
/// oracle sees the wrong values.
#[test]
fn planted_slave_whose_read_returns_wdata_is_rejected_by_the_structural_check() {
    for bank in 0..4 {
        let s = planted(Plant::None, (bank, Plant::ReadsWdata));
        assert_eq!(s.fired, [false; CBUS4_RULES], "{s:?}");
        assert_eq!(s.sticky, 0, "{s:?}");
        assert!(s.wrong_answers > 0, "{s:?}");
        let e = check_cbus4_slave(&module(|b| ram_bank(b, bank, Plant::ReadsWdata))).unwrap_err();
        assert!(e.contains("depends on wdata"), "{e}");
    }
}

/// The same foul through a flip-flop's asynchronous pins instead of a gate.  Again the monitor is
/// silent, the structural check refuses the slave and the oracle sees wrong values.
#[test]
fn planted_slave_that_reads_wdata_through_a_reset_or_set_is_rejected_by_the_structural_check() {
    // One bank per plant: each replay is slow under coverage, and `test_check.rs` runs the
    // shape check on every bank.
    for (bank, plant) in [
        Plant::WdataThroughReset,
        Plant::WdataThroughSet,
        Plant::WdataThroughSetReset,
    ]
    .into_iter()
    .enumerate()
    {
        let s = planted(Plant::None, (bank, plant));
        assert_eq!(s.fired, [false; CBUS4_RULES], "{plant:?}: {s:?}");
        assert_eq!(s.sticky, 0, "{plant:?}: {s:?}");
        assert!(s.wrong_answers > 0, "{plant:?}: {s:?}");
        let e = check_cbus4_slave(&module(|b| ram_bank(b, bank, plant))).unwrap_err();
        assert!(e.contains("depends on wdata"), "{plant:?}: {e}");
    }
}

/// The limit of a monitor, kept visible: a slave that answers for another bank is not a protocol
/// foul.  Only the comparison with the oracle sees it.
#[test]
fn a_slave_that_ignores_the_bank_is_seen_only_by_the_oracle() {
    let s = planted(Plant::None, (0, Plant::IgnoresBank));
    assert_eq!(s.fired, [false; CBUS4_RULES], "{s:?}");
    assert!(s.wrong_answers > 0);
    check_cbus4_slave(&module(|b| ram_bank(b, 0, Plant::IgnoresBank))).unwrap();
}
