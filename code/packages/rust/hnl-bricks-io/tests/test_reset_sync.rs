//! `reset-sync` in the cycle simulator: assert with no clock edge, release only on edges, in
//! inline and instance form; hostile parameters; and the composition limit (a reset made by a
//! flop may not drive another flop's reset in the kit's cut model).

use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;
use hnl_bricks_io::{
    reset_sync, reset_sync_inst, reset_sync_module, ResetSyncCfg, RESET_SYNC_MAX_STAGES,
    RESET_SYNC_MIN_STAGES,
};
use hnl_builder::{BuildError, NetlistBuilder};

fn netlist(cfg: ResetSyncCfg, instance: bool) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst_in = b.input_bit("rst_in");
    let q = if instance {
        reset_sync_inst(&mut b, "u0", &cfg, clk, rst_in).unwrap()
    } else {
        reset_sync(&mut b, &cfg, clk, rst_in).unwrap()
    };
    b.output_sig("rst_out", q);
    b.finish().expect("builds")
}

#[test]
fn assert_needs_no_clock_and_release_needs_exactly_stages_edges() {
    for stages in RESET_SYNC_MIN_STAGES..=RESET_SYNC_MAX_STAGES {
        for instance in [false, true] {
            let nl = netlist(ResetSyncCfg { stages }, instance);
            let mut sim = HnlSimulator64::new(&nl).unwrap();
            // drain the power-up value first
            sim.set_input("rst_in", 0).unwrap();
            for _ in 0..stages {
                sim.tick("clk").unwrap();
            }
            assert_eq!(sim.read_lane("rst_out", 0).unwrap(), 0);
            // assert between edges: high at once, with no tick
            sim.set_input("rst_in", 1).unwrap();
            assert_eq!(sim.read_lane("rst_out", 0).unwrap(), 1, "stages={stages}");
            // release between edges: nothing happens until an edge arrives
            sim.set_input("rst_in", 0).unwrap();
            for edge in 1..=stages {
                assert_eq!(
                    sim.read_lane("rst_out", 0).unwrap(),
                    1,
                    "before edge {edge}"
                );
                sim.tick("clk").unwrap();
            }
            assert_eq!(sim.read_lane("rst_out", 0).unwrap(), 0, "stages={stages}");
            // a reset that arrives during a release restarts it
            sim.set_input("rst_in", 1).unwrap();
            sim.set_input("rst_in", 0).unwrap();
            sim.tick("clk").unwrap();
            sim.set_input("rst_in", 1).unwrap();
            sim.tick("clk").unwrap();
            sim.set_input("rst_in", 0).unwrap();
            for _ in 1..stages {
                sim.tick("clk").unwrap();
                assert_eq!(sim.read_lane("rst_out", 0).unwrap(), 1);
            }
            sim.tick("clk").unwrap();
            assert_eq!(sim.read_lane("rst_out", 0).unwrap(), 0);
        }
    }
}

#[test]
fn hostile_parameters_are_typed_errors() {
    for stages in [0, 1, RESET_SYNC_MAX_STAGES + 1, usize::MAX] {
        let cfg = ResetSyncCfg { stages };
        assert!(!cfg.is_valid());
        let mut b = NetlistBuilder::new("top");
        let clk = b.input_bit("clk");
        let rst_in = b.input_bit("rst_in");
        assert!(reset_sync(&mut b, &cfg, clk, rst_in).is_none());
        assert!(b.finish().is_err(), "{stages}");
        let mut b = NetlistBuilder::new("top");
        let clk = b.input_bit("clk");
        let rst_in = b.input_bit("rst_in");
        assert!(reset_sync_inst(&mut b, "u0", &cfg, clk, rst_in).is_none());
        assert!(b.finish().is_err(), "{stages}");
        let mut b = NetlistBuilder::new("top");
        reset_sync_module(&mut b, &cfg);
        assert!(b.finish().is_err(), "{stages}");
    }
}

#[test]
fn module_names_are_injective_and_defined_once() {
    let mut b = NetlistBuilder::new("top");
    let two = reset_sync_module(&mut b, &ResetSyncCfg { stages: 2 });
    let three = reset_sync_module(&mut b, &ResetSyncCfg { stages: 3 });
    assert_ne!(two, three);
    assert_eq!(two, reset_sync_module(&mut b, &ResetSyncCfg { stages: 2 }));
    assert_eq!(three, "reset_sync_s3");
}

/// Another circuit under the brick's name, with the brick's ports.
fn impostors() -> [fn(&mut NetlistBuilder); 3] {
    [
        // no synchroniser at all: the reset passes straight through
        |m| {
            m.input_bit("clk");
            let rst_in = m.input_bit("rst_in");
            m.output_sig("rst_out", rst_in);
        },
        // one stage too few, under the 3-stage name
        |m| {
            let clk = m.input_bit("clk");
            let rst_in = m.input_bit("rst_in");
            let q = reset_sync(m, &ResetSyncCfg { stages: 2 }, clk, rst_in).unwrap();
            m.output_sig("rst_out", q);
        },
        // the right chain without its inverter
        |m| {
            let clk = m.input_bit("clk");
            let rst_in = m.input_bit("rst_in");
            let mut d = m.konst(true);
            for _ in 0..3 {
                d = m.dff_r(d, clk, rst_in);
            }
            m.output_sig("rst_out", d);
        },
    ]
}

#[test]
fn a_foreign_module_of_the_same_name_is_refused_not_instantiated() {
    let cfg = ResetSyncCfg { stages: 3 };
    for (i, impostor) in impostors().into_iter().enumerate() {
        let exists = BuildError::ModuleExists("reset_sync_s3".to_string());
        let mut b = NetlistBuilder::new("top");
        b.define_module("reset_sync_s3", impostor);
        assert!(b.is_ok(), "{i}: {:?}", b.error());
        let clk = b.input_bit("clk");
        let rst_in = b.input_bit("rst_in");
        assert!(
            reset_sync_inst(&mut b, "u0", &cfg, clk, rst_in).is_none(),
            "{i}"
        );
        assert_eq!(b.finish().unwrap_err(), exists, "{i}");

        let mut b = NetlistBuilder::new("top");
        b.define_module("reset_sync_s3", impostor);
        reset_sync_module(&mut b, &cfg);
        assert_eq!(b.error(), Some(&exists), "{i}");
    }
}

#[test]
fn the_bricks_own_module_is_reused_from_an_enclosing_scope() {
    let cfg = ResetSyncCfg { stages: 3 };
    let mut b = NetlistBuilder::new("top");
    reset_sync_module(&mut b, &cfg);
    b.define_module("wrapper", |m| {
        let clk = m.input_bit("clk");
        let rst_in = m.input_bit("rst_in");
        let q = reset_sync_inst(m, "u0", &cfg, clk, rst_in).unwrap();
        m.output_sig("rst_out", q);
    });
    assert!(b.is_ok(), "{:?}", b.error());
}

#[test]
fn a_reset_made_by_a_flop_may_not_drive_another_reset_in_the_cut_model() {
    // VER18 3.5: asynchronous controls depend on primary inputs only.  So `rst_out` cannot be
    // connected to a flop's reset pin inside one checked netlist: the brick belongs in a wrapper
    // outside it (ING05 4.2, as built B9).
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst_in = b.input_bit("rst_in");
    let d = b.input_bit("d");
    let rst = reset_sync(&mut b, &ResetSyncCfg { stages: 2 }, clk, rst_in).unwrap();
    let q = b.dff_r(d, clk, rst);
    b.output_sig("q", q);
    let nl = b.finish().expect("it is a netlist");
    assert!(HnlSimulator64::new(&nl).is_err());
}
