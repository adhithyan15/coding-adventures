//! The netlist adapter on its own: construction, loading, one step, the
//! undefined-behaviour cases of PF46d section 10.2.

mod common;

use common::*;
use cpu_lockstep::adapters::SimulatorOracle;
use cpu_lockstep::{run_lockstep, LockstepError, Oracle, Verdict};
use ingot4_netlist::build_top;
use ingot4_oracles::{NetlistOracle, Undefined, MAX_UNDEFINED};

fn two_way(w: usize, rom: &[u8], bound: u64) -> (Result<Verdict, LockstepError>, NetlistOracle) {
    let mut sim = SimulatorOracle::new();
    let mut net = NetlistOracle::new(w).unwrap();
    let r = run_lockstep(&mut [&mut sim as &mut dyn Oracle, &mut net], rom, bound);
    (r, net)
}

#[test]
fn construction_names_the_width_and_rejects_bad_ones() {
    for w in [8usize, 12] {
        let n = NetlistOracle::new(w).unwrap();
        assert_eq!(n.width(), w);
        assert_eq!(n.name(), format!("ingot4-netlist-w{w}"));
        assert!(n.netlist().modules.contains_key(&n.netlist().top));
    }
    assert!(NetlistOracle::new(0).is_err());
    assert!(NetlistOracle::new(usize::MAX).is_err());
}

#[test]
fn a_hierarchical_netlist_and_the_flat_one_behave_alike() {
    let hier = build_top(8).unwrap();
    let mut a = NetlistOracle::from_netlist(&hier).unwrap();
    let mut b = NetlistOracle::new(8).unwrap();
    for n in [&mut a, &mut b] {
        n.reset();
        n.load(&golden("G1")).unwrap();
    }
    for _ in 0..11 {
        assert_eq!(a.step().unwrap(), b.step().unwrap());
        assert_eq!(a.state().unwrap(), b.state().unwrap());
    }
}

#[test]
fn a_netlist_that_is_not_the_cpu_is_refused_with_a_message() {
    let alu = {
        let mut b = hnl_builder::NetlistBuilder::new("not_a_cpu");
        let x = b.input("rom_addr", 8);
        b.output_bus("y", &x);
        b.finish().unwrap()
    };
    let e = NetlistOracle::from_netlist(&alu).err().expect("refused");
    assert!(
        e.0.contains("flip-flop") || e.0.contains("rst") || !e.0.is_empty(),
        "{e}"
    );
}

#[test]
fn load_accepts_the_whole_address_space_and_no_more() {
    let mut n = NetlistOracle::new(8).unwrap();
    n.load(&[0; 256]).unwrap();
    let e = n.load(&[0; 257]).unwrap_err();
    assert!(e.0.contains("257"), "{e}");
    let mut n = NetlistOracle::new(12).unwrap();
    n.load(&[0; 4096]).unwrap();
    assert!(n.load(&[0; 4097]).is_err());
}

#[test]
fn step_retires_one_instruction_and_a_halted_machine_refuses_to_step() {
    let mut n = NetlistOracle::new(8).unwrap();
    n.reset();
    n.load(&[0xD5, 0x50, 0x04, 0x00, 0x01]).unwrap(); // LDM 5; JMS 4; (pad); HLT
    let r = n.step().unwrap();
    assert_eq!((r.pc_before, r.mnemonic.as_str()), (0, "LDM"));
    assert_eq!(n.state().unwrap().acc, 5);
    let r = n.step().unwrap(); // two bytes, two clocks, one step
    assert_eq!((r.pc_before, r.mnemonic.as_str()), (1, "JMS"));
    assert_eq!(n.clocks(), 3);
    let s = n.state().unwrap();
    assert_eq!((s.pc, s.stack_ptr), (4, 1));
    let r = n.step().unwrap();
    assert_eq!(r.mnemonic, "HLT");
    assert!(n.state().unwrap().halted);
    assert!(n.step().unwrap_err().0.contains("halted"));
}

#[test]
fn reset_clears_the_rom_and_the_state() {
    let mut n = NetlistOracle::new(8).unwrap();
    n.load(&golden("G1")).unwrap();
    n.step().unwrap();
    n.reset();
    assert_eq!(n.state().unwrap(), Default::default());
    assert_eq!(n.clocks(), 0);
    // With the ROM gone every fetch reads 0x00: a NOP.
    assert_eq!(n.step().unwrap().mnemonic, "NOP");
}

// ------------------------------------------------- PF46d section 10.2 cases

#[test]
fn an_out_of_subset_opcode_is_reported_not_agreed_with() {
    // SRC P0 (0x21): the simulator implements it, the netlist executes a NOP.
    let (verdict, net) = two_way(8, &[0x21, 0x01], 10);
    let Verdict::Diverged(d) = verdict.unwrap() else {
        panic!("must diverge");
    };
    assert_eq!(d.step, 1);
    assert_eq!(d.disagreeing, ["ingot4-netlist-w8"]);
    assert_eq!(d.fields[0].field, "step");
    assert!(
        d.fields[0].values[1].contains("outside the Ingot-4 subset"),
        "{d}"
    );
    assert_eq!(
        net.undefined(),
        [Undefined::OutOfSubset {
            address: 0,
            byte: 0x21
        }]
    );
}

#[test]
fn an_opcode_every_machine_refuses_ends_the_run_as_a_harness_error() {
    // 0x02 is rejected by both 4004 models and is outside the subset.
    let r = three_way(8, &[0x02], 10);
    assert!(
        matches!(r, Err(LockstepError::AllOraclesFailed { step: 1, .. })),
        "{r:?}"
    );
}

#[test]
fn falling_off_the_end_of_the_address_space_is_a_wrap_the_simulator_does_not_make() {
    // 256 NOPs fill the W=8 address space; the PC wraps to 0, the simulator's goes to 256.
    let (verdict, net) = two_way(8, &[0; 256], 300);
    let Verdict::Diverged(d) = verdict.unwrap() else {
        panic!("must diverge");
    };
    assert_eq!(d.step, 257);
    assert_eq!(d.fields[0].field, "pc_before");
    assert_eq!(d.fields[0].values, ["256", "0"]);
    assert_eq!(
        net.undefined(),
        [Undefined::PcWrapped {
            address: 255,
            next: 256
        }]
    );
}

#[test]
fn a_jump_target_wider_than_the_pc_is_truncated_and_reported() {
    // JUN 0x105 at W=8: the netlist keeps the low byte, 0x05, where an HLT waits.
    let mut rom = vec![0u8; 8];
    rom[0..2].copy_from_slice(&[0x41, 0x05]);
    rom[5] = 0x01;
    let (verdict, net) = two_way(8, &rom, 20);
    let Verdict::Diverged(d) = verdict.unwrap() else {
        panic!("must diverge");
    };
    assert_eq!(d.step, 2);
    assert_eq!(d.fields[0].values, ["261", "5"]);
    assert_eq!(
        net.undefined(),
        [Undefined::JumpTruncated {
            address: 0,
            target: 0x105
        }]
    );
    // The same bytes at W = 12 keep the whole target: no undefined behaviour at all.
    let (verdict, net) = two_way(12, &rom, 20);
    assert!(matches!(verdict.unwrap(), Verdict::Agree(_)));
    assert!(net.undefined().is_empty());
}

#[test]
fn a_jump_that_lands_on_the_wrapped_address_is_a_jump_not_a_wrap() {
    // JUN 0x0FE at 0, and at 0xFE (the last two bytes at W = 8) JUN 0x000:
    // the PC after the second jump equals "0xFE + 2 wrapped", but the jump set
    // it, so nothing undefined happened (security review, INFO).
    let mut rom = vec![0u8; 256];
    rom[0..2].copy_from_slice(&[0x40, 0xFE]);
    rom[0xFE..].copy_from_slice(&[0x40, 0x00]);
    let mut net = NetlistOracle::new(8).unwrap();
    net.load(&rom).unwrap();
    for _ in 0..8 {
        net.step().unwrap();
    }
    assert!(net.undefined().is_empty(), "{:?}", net.undefined());
    // The same bytes, with the jump at the end replaced by a fall-through
    // NOP pair, do wrap.
    rom[0xFE..].copy_from_slice(&[0x00, 0x00]);
    net.load(&rom).unwrap();
    for _ in 0..3 {
        net.step().unwrap();
    }
    assert_eq!(
        net.undefined(),
        [Undefined::PcWrapped {
            address: 255,
            next: 256
        }]
    );
}

#[test]
fn a_netlist_whose_pc_is_wider_than_an_ingot4_pc_is_refused() {
    // A caller-supplied netlist sets the width the oracle shifts by and sizes
    // its probe ROM from: 0 and anything past 16 bits are refused up front
    // (security review, LOW).  Checked before any simulator is built.
    use gate_netlist_format::{Direction, Module, Netlist, Port};
    for width in [0u32, 17, 40, 64] {
        let mut nl = Netlist::new("t");
        let mut m = Module::new("t");
        if width > 0 {
            m.ports
                .push(Port::new("rom_addr", Direction::Output, width));
        }
        nl.modules.insert("t".into(), m);
        let Err(e) = NetlistOracle::from_netlist(&nl) else {
            panic!("{width}: a {width}-bit rom_addr was accepted");
        };
        assert!(
            e.0.contains(&format!("rom_addr port is {width} bits")),
            "{width}: {e}"
        );
    }
}

#[test]
fn a_looping_wrap_keeps_a_bounded_event_list() {
    // The runner stops at the first divergence, so drive the oracle directly.
    let mut net = NetlistOracle::new(8).unwrap();
    net.load(&[0; 256]).unwrap();
    for _ in 0..256 * 40 {
        net.step().unwrap();
    }
    assert_eq!(net.undefined().len(), MAX_UNDEFINED);
    assert!(net.undefined().iter().all(|u| matches!(
        u,
        Undefined::PcWrapped {
            address: 255,
            next: 256
        }
    )));
}

#[test]
fn a_jump_at_the_end_of_the_address_space_is_not_a_wrap() {
    // JUN 5 sits in the last two bytes (254, 255): the sequential next address is 256,
    // but the jump leaves, so the PC does not fall through the end.
    let mut rom = vec![0u8; 256];
    rom[254..256].copy_from_slice(&[0x40, 0x05]);
    rom[5] = 0x01;
    rom[0..2].copy_from_slice(&[0x40, 0xFE]); // JUN 254 first
    let (verdict, net) = two_way(8, &rom, 20);
    assert!(matches!(verdict.unwrap(), Verdict::Agree(_)));
    assert!(net.undefined().is_empty(), "{:?}", net.undefined());
}
