//! The netlist cuts: each cut piece must behave like the module it was cut from, and the cutting
//! code must refuse what it cannot cut faithfully.

mod common;

use common::{blocks, step_at};
use hnl_flat::FlatNetlist;
use ingotg1_proofs::blocks::{input_bit_id, lead_net, symbol_flop, tied_top, LeadCuts, PipeLayout};
use ingotg1_proofs::cutnet::{cut, output_bits, output_flops, port_index, CutSpec};

fn xorshift(x: &mut u64) -> u64 {
    *x ^= *x << 13;
    *x ^= *x >> 7;
    *x ^= *x << 17;
    *x
}

/// Index of input bit `name[bit]` in the AIG input vector (the clock bit is not in it).
fn input_pos(net: &FlatNetlist, name: &str, bit: u32) -> usize {
    let id = input_bit_id(net, name, bit).unwrap();
    let below_clock = net.clock_id().is_some_and(|c| c < id);
    (id - 2 - u32::from(below_clock)) as usize
}

/// A random point of the original lead and the three pieces run on the values at the cut nets:
/// the pieces' next state and outputs must be the original's.
#[test]
fn the_three_pieces_of_the_lead_behave_like_the_lead() {
    let lead = lead_net().unwrap();
    let cuts = LeadCuts::of(&lead).unwrap();
    let n_i = lead.input_bits() as usize - 1;
    let n_s = lead.flops.len();
    let mut x = 0x1234_5678_9ABC_DEF1u64;
    let q0 = lead.first_flop_id() as u32;
    for _ in 0..2000 {
        let i: Vec<bool> = (0..n_i).map(|_| xorshift(&mut x) & 1 == 1).collect();
        let s: Vec<bool> = (0..n_s).map(|_| xorshift(&mut x) & 1 == 1).collect();
        let (o, d) = step_at(&lead, &i, &s);
        // pieces -----------------------------------------------------------
        // decode: h and v come from the lead's input bits.
        let dec = &cuts.decode.net;
        let di: Vec<bool> = (0..10)
            .map(|k| i[input_pos(&lead, "h", k)])
            .chain((0..10).map(|k| i[input_pos(&lead, "v", k)]))
            .collect();
        let (dec_o, _) = step_at(dec, &di, &[]);
        let want: Vec<bool> = ["nstart", "start", "dload", "x0", "x1", "x2", "x3", "y"]
            .iter()
            .flat_map(|n| {
                output_bits(&lead, n)
                    .unwrap()
                    .into_iter()
                    .map(|id| value_of(&lead, &i, &s, id))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(&dec_o[..want.len()], &want[..]);
        let tick_raw = d[cuts.frm];
        assert_eq!(dec_o[want.len()], tick_raw);
        // strobes and f counter: inputs by port name.
        let by_name = |net: &FlatNetlist, tick: bool, dload: bool, hold_s: bool| -> Vec<bool> {
            let mut v = vec![false; net.input_bits() as usize - 1];
            for (name, val) in [
                ("hold", i[input_pos(&lead, "hold", 0)]),
                ("rst", i[input_pos(&lead, "rst", 0)]),
                ("tick_raw", tick),
                ("dload", dload),
                ("hold_s", hold_s),
            ] {
                if port_index(net, name).is_ok() {
                    v[input_pos(net, name, 0)] = val;
                }
            }
            v
        };
        let dload = d[cuts.grp];
        let hold_s_q = s[cuts.hold_s];
        let st = &cuts.strobes;
        let st_s: Vec<bool> = st.kept.iter().map(|&k| s[k]).collect();
        let (_, st_d) = step_at(&st.net, &by_name(&st.net, tick_raw, dload, hold_s_q), &st_s);
        for (j, &k) in st.kept.iter().enumerate() {
            assert_eq!(st_d[j], d[k], "strobe flop {k}");
        }
        let fc = &cuts.fcnt;
        let fc_s: Vec<bool> = fc.kept.iter().map(|&k| s[k]).collect();
        let (_, fc_d) = step_at(&fc.net, &by_name(&fc.net, tick_raw, dload, hold_s_q), &fc_s);
        for (j, &k) in fc.kept.iter().enumerate() {
            assert_eq!(fc_d[j], d[k], "f flop {k}");
        }
        let _ = (o, q0);
    }
}

/// The value of net `id` of `net` at `(i, s)`, by evaluating a copy whose single output is `id`.
fn value_of(net: &FlatNetlist, i: &[bool], s: &[bool], id: u32) -> bool {
    let mut n = net.clone();
    n.outputs = vec![hnl_flat::OutputPort {
        name: "probe".into(),
        bits: vec![id],
    }];
    let (o, _) = step_at(&n, i, s);
    o[0]
}

#[test]
fn the_cut_finds_every_flop_of_the_lead_exactly_once() {
    let cuts = LeadCuts::of(&lead_net().unwrap()).unwrap();
    assert_eq!(cuts.f.len(), 8);
    let mut all = vec![cuts.grp, cuts.frm, cuts.hold_a, cuts.hold_s];
    all.extend(&cuts.f);
    all.sort_unstable();
    assert_eq!(all, (0..12).collect::<Vec<_>>());
    assert_eq!(cuts.fcnt.net.flops.len(), 8);
    assert_eq!(cuts.strobes.net.flops.len(), 4);
    assert_eq!(cuts.decode.net.flops.len(), 0);
}

#[test]
fn a_cut_refuses_a_cone_that_reaches_an_unkept_flop() {
    let lead = lead_net().unwrap();
    let f = output_bits(&lead, "f").unwrap();
    let spec = CutSpec {
        top: "bad".into(),
        outputs: vec![("f".into(), f)],
        ..CutSpec::default()
    };
    let e = cut(&lead, &spec).unwrap_err();
    assert!(e.contains("neither kept, cut nor tied"), "{e}");
}

#[test]
fn a_cut_refuses_bad_requests() {
    let lead = lead_net().unwrap();
    let f = output_bits(&lead, "f").unwrap();
    let mk = |spec: CutSpec| cut(&lead, &spec).unwrap_err();
    let base = || CutSpec {
        top: "t".into(),
        outputs: vec![("f".into(), f.clone())],
        ..CutSpec::default()
    };
    assert!(mk(CutSpec {
        keep_flops: vec![99],
        ..base()
    })
    .contains("does not exist"));
    assert!(mk(CutSpec {
        tie: vec![(99, false)],
        ..base()
    })
    .contains("does not exist"));
    assert!(mk(CutSpec {
        keep_flops: vec![0],
        tie: vec![(0, true)],
        ..base()
    })
    .contains("both kept and tied"));
    assert!(mk(CutSpec {
        free_nets: vec![(1_000_000, "x".into())],
        ..base()
    })
    .contains("not a net"));
    assert!(mk(CutSpec {
        free_nets: vec![(0, "x".into())],
        ..base()
    })
    .contains("not a net"));
    let q0 = lead.first_flop_id() as u32;
    assert!(mk(CutSpec {
        keep_flops: vec![0],
        free_nets: vec![(q0, "x".into())],
        ..base()
    })
    .contains("also kept or tied"));
    let bad_out = CutSpec {
        outputs: vec![("o".into(), vec![1_000_000])],
        ..base()
    };
    assert!(mk(bad_out).contains("outside"));
}

#[test]
fn tying_every_flop_leaves_a_combinational_netlist_with_all_the_pins() {
    let b = blocks();
    assert!(b.top_pins.flops.is_empty());
    assert_eq!(b.top_pins.input_bits(), b.top.input_bits());
    let names = |n: &FlatNetlist| n.outputs.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&b.top_pins), names(&b.top));
    let again = tied_top(&b.top).unwrap();
    assert_eq!(again, b.top_pins);
}

#[test]
fn port_and_flop_helpers_report_what_is_missing() {
    let b = blocks();
    assert!(port_index(&b.alu, "nope").is_err());
    assert!(output_bits(&b.alu, "nope").is_err());
    assert!(output_flops(&b.alu, "result").is_err());
    assert!(symbol_flop(&b.pipe, "no_such_flop", 0).is_err());
    assert!(input_bit_id(&b.alu, "a", 8).is_err());
    assert!(input_bit_id(&b.alu, "zz", 0).is_err());
}

#[test]
fn the_pipe_layout_is_a_permutation_of_the_flops_and_rejects_a_damaged_one() {
    let b = blocks();
    let lay = &b.pipe_layout;
    assert_eq!(b.pipe.flops.len(), 54);
    lay.check(&b.pipe).unwrap();
    let mut bad: PipeLayout = lay.clone();
    bad.ir.pop();
    assert!(bad.check(&b.pipe).is_err());
    let mut dup = lay.clone();
    dup.moff = dup.done;
    assert!(dup.check(&b.pipe).is_err());
    assert_eq!(PipeLayout::of(&b.pipe).unwrap(), *lay);
}

#[test]
fn each_lane_cut_keeps_the_front_end_and_one_lane_and_frees_the_counters() {
    use ingotg1_proofs::blocks::free_port;
    let b = blocks();
    assert_eq!(b.lanes.len(), 4);
    for (k, lc) in b.lanes.iter().enumerate() {
        let net = &lc.cut.net;
        assert_eq!(
            (lc.k, net.top.as_str()),
            (k, format!("tt_um_ingot_g1_lane{k}").as_str())
        );
        // 9 front flops + 45 lane flops, every one in exactly one field of the layout.
        assert_eq!(net.flops.len(), 54);
        lc.layout.check(net).unwrap();
        // The ports: the chip's own ui_in, clk and rst_n, then one free port per counter bit.
        let names: Vec<&str> = net.inputs.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(&names[..3], ["ui_in", "clk", "rst_n"]);
        assert_eq!(names.len(), 3 + 28);
        for (counter, n) in [("vga_h", 10), ("vga_v", 10), ("lead_f", 8)] {
            for bit in 0..n {
                assert!(port_index(net, &free_port(counter, bit)).is_ok());
            }
        }
        // Only lane k's flops: the kept flops are the original's, by name.
        let lane_flops = lc
            .cut
            .kept
            .iter()
            .filter(|&&o| {
                b.top.symbols.iter().any(|s| {
                    s.id as usize == b.top.first_flop_id() as usize + o
                        && s.name.starts_with(&format!("u_lane{k}_"))
                })
            })
            .count();
        assert_eq!(lane_flops, 45);
    }
}

#[test]
fn a_lane_cut_refuses_what_is_not_a_lane_of_the_chip() {
    use ingotg1_proofs::blocks::lane_cut;
    let b = blocks();
    // Lane 4 does not exist in a 4-lane chip, and the harness is not the chip.
    assert!(lane_cut(&b.top, 4).is_err());
    assert!(lane_cut(&b.pipe, 0).is_err());
}

#[test]
fn the_lane_specification_refuses_a_netlist_without_the_cut_ports() {
    use ingotg1_proofs::pipe_spec::LaneStepSpec;
    use ingotg1_proofs::top_spec::LaneOnTop;
    let b = blocks();
    let lc = &b.lanes[0];
    let spec = LaneStepSpec::new(lc.layout.clone(), 54);
    assert!(LaneOnTop::new(spec.clone(), 0, &lc.cut.net).is_ok());
    assert!(LaneOnTop::new(spec, 0, &b.pipe).is_err());
}
