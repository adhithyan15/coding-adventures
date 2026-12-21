//! G1-06: the whole chip, `build_top(lanes, w)`, simulated on the HNL simulator through `TopGpu`.
//!
//! What is checked, and against what:
//!
//! * **Shaders.** S1..S6, T1, T2 (spec section 8) run on the netlist, eight at a time (one
//!   shader per simulator lane, each with its own external ROM). Every pixel of the lines
//!   sampled is compared with the hand-written closed form (`ingotg1_isa::reference`), and,
//!   for four lanes, with the ISA model twice (`interp::run_group` and `lane_step`,
//!   `concrete::run_group_cases`).
//! * **Dirty state.** Every `seek` follows a run that left the registers full of the previous
//!   line's values (registers are not cleared per group), so the late-line samples are all
//!   taken from a dirty chip.
//! * **Lines.** From reset: lines 0 to 2. By `TopGpu::seek` (which writes the counters): lines
//!   3, 100, 239 (the last one) and the **first line of a frame** with `f` = 0, 1, 255 -> 0.
//! * **Pins.** `hsync_n`, `vsync_n` and the `active` window on every clock of two lines and of
//!   the vsync pulse; `rom_addr`, `grp`, `frm`, `uio_oe`.
//! * **Reset.** All flops 0, sync pins high and colour 0, at once and mid-run.
//! * **Twin.** Two lanes (G1-2L) and the 4-bit instance.
//!
//! The words are the evidence words of the spec: simulations here are **tested**; nothing is
//! enumerated, so nothing is called exhaustive.

mod common;

use common::*;
use hardware_vm::hnl::HnlError;
use hnl_builder::NetlistBuilder;
use ingotg1_isa::assembler::assemble_rom;
use ingotg1_isa::concrete::{run_group_cases, GroupCase};
use ingotg1_isa::interp::run_group;
use ingotg1_isa::reference::{closed_form, Golden};
use ingotg1_isa::state::ArrayScalar;
use ingotg1_netlist::{build_top, pin, TopGpu, UO_BITS, UO_COLOUR_BIT};

const LINE: usize = 800;

fn roms_of(goldens: &[Golden]) -> Vec<[u8; 16]> {
    goldens.iter().map(|g| g.image().rom_image()).collect()
}

/// Run `n` clocks, recording `uo_out` of every simulator lane after each edge. `rec[k][lane]` is
/// the pin word after `k` edges (`rec[0]` is before the first).
fn record(gpu: &mut TopGpu, n: usize) -> Vec<Vec<u64>> {
    let lanes = gpu.lanes();
    let mut rec = Vec::with_capacity(n + 1);
    let snap = |gpu: &TopGpu| -> Vec<u64> { (0..lanes).map(|l| gpu.uo(l).unwrap()).collect() };
    rec.push(snap(gpu));
    for _ in 0..n {
        gpu.tick().unwrap();
        rec.push(snap(gpu));
    }
    rec
}

/// The six colour bits `RRGGBB` out of a `uo_out` word.
fn colour_of(uo: u64) -> u8 {
    let mut c = 0u8;
    for (i, bit) in UO_COLOUR_BIT.iter().enumerate() {
        if let Some(bit) = bit {
            c |= (((uo >> i) & 1) as u8) << bit;
        }
    }
    c
}

/// The colour the closed form gives for screen pixel `(px, py)` of frame `f` with `lanes` GPU
/// lanes (a shader pixel is `16 / lanes` screen pixels wide and two lines high).
fn expect(g: Golden, lanes: usize, px: usize, py: usize, f: u8) -> u8 {
    closed_form(g, (px / (16 / lanes)) as u8, (py / 2) as u8, f)
}

/// The colours of a whole screen line from the ISA model, four lanes: group `px / 16`, lane
/// `(px / 4) mod 4`, run from a *dirty* start state by both model implementations (`None` if
/// they disagree with each other).
fn model_line(g: Golden, py: usize, f: u8) -> Option<Vec<u8>> {
    let image = g.image();
    let y = (py / 2) as u8;
    let mut dirty = ArrayScalar::default();
    for (l, lane) in dirty.lanes.iter_mut().enumerate() {
        lane.r = [0xA5 ^ l as u8, 0x5A, 0xFF, 0x13 * l as u8];
        lane.c = 0x2A;
        lane.d = 0x15;
    }
    let cases: Vec<GroupCase> = (0..40u8)
        .map(|group| GroupCase {
            start: dirty,
            g: group,
            y,
            f,
        })
        .collect();
    let by_lane_step = run_group_cases(&image, &cases).ok()?;
    let mut line = Vec::with_capacity(640);
    for (group, case) in by_lane_step.iter().enumerate() {
        let by_interp = run_group(&image, dirty, group as u8, y, f);
        if by_interp.colours() != case.colours() {
            return None;
        }
        for px in 0..16 {
            line.push(case.colours()[px / 4]);
        }
    }
    Some(line)
}

/// Where pixel `px` of the line a `seek_line` run was aimed at appears in `record`'s output:
/// the run starts at `h' = 770` of the previous line, so cycle `30 + px` shows pixel `px`, and the
/// pins show cycle `c` after edge `c + 1`.
fn seek_line(gpu: &mut TopGpu, py: usize, f: u8) {
    let (v, f0) = if py == 0 {
        (524, f.wrapping_sub(1)) // f ticks at (783, 524), before the line starts
    } else {
        (py as u64 - 1, f)
    };
    gpu.seek(770, v, u64::from(f0)).unwrap();
}

const PIXEL_AT: usize = 31;

#[test]
fn the_pin_map_names_the_tiny_vga_order() {
    assert_eq!(
        UO_BITS,
        ["R1", "G1", "B1", "vsync_n", "R0", "G0", "B0", "hsync_n"]
    );
    // colour bits: R1 = c[5], R0 = c[4], G1 = c[3], G0 = c[2], B1 = c[1], B0 = c[0]
    let want = [
        Some(5),
        Some(3),
        Some(1),
        None,
        Some(4),
        Some(2),
        Some(0),
        None,
    ];
    assert_eq!(UO_COLOUR_BIT, want);
    assert_eq!(colour_of(0b0001_0001), 0x30); // R1 and R0: bits 0 and 4
    assert_eq!(colour_of(0xFF), 63);
    assert_eq!(colour_of(0x88), 0);
}

#[test]
fn the_top_builds_valid_netlists_with_the_documented_ports() {
    for (lanes, w) in [(4, 8), (2, 8), (4, 4), (2, 4), (4, 6)] {
        let nl = build_top(lanes, w).expect("builds");
        assert_valid(&nl);
        let top = &nl.modules[&nl.top];
        let ports: Vec<(&str, u32)> = top
            .ports
            .iter()
            .map(|p| (p.name.as_str(), p.width))
            .collect();
        for (name, width) in [
            ("ui_in", 8),
            ("uio_in", 8),
            ("clk", 1),
            ("rst_n", 1),
            ("ena", 1),
            ("uo_out", 8),
            ("uio_out", 8),
            ("uio_oe", 8),
        ] {
            assert!(ports.contains(&(name, width)), "{lanes}x{w}: port {name}");
        }
        assert_eq!(nl.top, "tt_um_ingot_g1");
    }
}

#[test]
fn flip_flop_counts_match_the_state_inventory_of_spec_3_5() {
    // 4 x 8: 229 (spec 3.5); two lanes: 229 - 2 x 45 = 139 (spec 1.3); W = 4 swaps in narrower
    // registers and colour (lane: 16 + 1 + 4 + 4 = 25) and a 4-bit f.
    for (lanes, w, flops) in [(4, 8, 229), (2, 8, 139), (4, 4, 145), (2, 4, 95)] {
        let nl = build_top(lanes, w).unwrap();
        assert_eq!(count_kind(&nl, "DFF_R"), flops, "{lanes}x{w} DFF_R");
        assert_eq!(count_kind(&nl, "DFF"), 0, "every flop has an async reset");
    }
}

#[test]
fn an_invalid_shape_is_a_build_error_not_a_panic() {
    for (lanes, w) in [
        (3, 8),
        (1, 8),
        (8, 8),
        (4, 2),
        (4, 5),
        (4, 10),
        (4, 16),
        (0, 0),
    ] {
        assert!(build_top(lanes, w).is_err(), "{lanes}x{w}");
    }
}

#[test]
fn reset_puts_every_flop_at_0_and_the_sync_pins_high() {
    let nl = build_top(4, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &roms_of(&[Golden::S1])).unwrap();
    // Before the first clock, with rst_n low: the asynchronous reset has already acted.
    let state = gpu.sim().state();
    assert_eq!(state.len(), 229);
    assert!(state.iter().all(|&q| q == 0), "every flop is 0 in reset");
    assert_eq!(
        gpu.syncs(0).unwrap(),
        (true, true),
        "both syncs high (inactive)"
    );
    assert_eq!(gpu.colour(0).unwrap(), 0);
    assert_eq!(gpu.uo(0).unwrap(), 0x88, "uo_out: only the two sync bits");
    assert_eq!(gpu.pins(pin::UIO_OUT, 0).unwrap(), 0);
    assert_eq!(gpu.pins(pin::UIO_OE, 0).unwrap(), 0x3F);
    // Clocking while in reset changes nothing.
    gpu.run(40).unwrap();
    assert_eq!(gpu.uo(0).unwrap(), 0x88);
    assert!(gpu.sim().state().iter().all(|&q| q == 0));
    // Run into the middle of the first hsync pulse of the frame, then reset again at once.
    gpu.release().unwrap();
    gpu.run(700).unwrap();
    assert_eq!(gpu.cycles(), 700);
    assert!(!gpu.syncs(0).unwrap().0, "inside the hsync pulse");
    gpu.assert_reset().unwrap();
    assert_eq!(gpu.cycles(), 0);
    assert!(gpu.sim().state().iter().all(|&q| q == 0));
    assert_eq!(gpu.syncs(0).unwrap(), (true, true));
    assert_eq!(gpu.uo(0).unwrap(), 0x88);
}

#[test]
fn the_pins_follow_the_vga_timing_one_clock_late() {
    // Pins after edge k+1 show canonical cycle k (the output registers delay every pin by one
    // clock, so no relative timing changes). S1 gives a constant colour, so the colour pins are
    // the `active` window (visible = non-zero), apart from the first two groups after reset.
    let nl = build_top(4, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &roms_of(&[Golden::S1])).unwrap();
    gpu.release().unwrap();
    let rec = record(&mut gpu, 3 * LINE);
    for c in 0..3 * LINE {
        let (h, v) = (c % LINE, c / LINE);
        let uo = rec[c + 1][0];
        let hs_low = (656..752).contains(&h);
        let vs_low = false; // v < 490 for these lines
        assert_eq!((uo >> 7) & 1 == 0, hs_low, "hsync_n at h={h} v={v}");
        assert_eq!((uo >> 3) & 1 == 0, vs_low, "vsync_n at h={h} v={v}");
        let col = colour_of(uo);
        if h >= 640 {
            assert_eq!(col, 0, "blanking at h={h} v={v}");
        } else if c >= 32 {
            // S1 is solid red: 0x30 inside the window (groups 0 and 1 of the very first line
            // are the documented start-up exception, see the test below)
            assert_eq!(col, 0x30, "active window at h={h} v={v}");
        }
    }
    // The pulse widths, from the recorded pins: 96 low clocks per line.
    for line in 0..3 {
        let low = (0..LINE)
            .filter(|h| (rec[line * LINE + h + 1][0] >> 7) & 1 == 0)
            .count();
        assert_eq!(low, 96, "hsync_n low clocks in line {line}");
    }
}

#[test]
fn the_first_two_groups_after_reset_are_the_documented_start_up_exception() {
    // Spec 3.3 and 4.5: group 0 of line 0 is computed in the pre-roll that does not exist after
    // reset (its display register is still 0), and group 1 runs its slot 0 as the reset no-op.
    // So px 0..15 are black, and the first complete frame is the second one.
    let nl = build_top(4, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &roms_of(&[Golden::S1, Golden::S2])).unwrap();
    gpu.release().unwrap();
    let rec = record(&mut gpu, 64);
    for px in 0..16 {
        for (lane, uo) in rec[px + 1].iter().enumerate() {
            assert_eq!(colour_of(*uo), 0, "group 0, px {px}, lane {lane}");
        }
    }
    // Group 1 misses its slot 0 (LDI r0,3 for S1, RDS r0,X for S2): r0 stays 0, so both
    // shaders show black there.
    for px in 16..32 {
        assert_eq!(colour_of(rec[px + 1][0]), 0, "S1 group 1, px {px}");
        assert_eq!(colour_of(rec[px + 1][1]), 0, "S2 group 1, px {px}");
    }
    // Group 2 on is right.
    for px in 32..64 {
        assert_eq!(colour_of(rec[px + 1][0]), 0x30, "S1 px {px}");
        assert_eq!(colour_of(rec[px + 1][1]), (px / 4 % 64) as u8, "S2 px {px}");
    }
}

#[test]
fn the_goldens_from_reset_match_the_closed_form_and_the_isa_model() {
    let nl = build_top(4, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &roms_of(&Golden::ALL)).unwrap();
    gpu.release().unwrap();
    let rec = record(&mut gpu, 3 * LINE);
    let mut checked = 0;
    for (lane, g) in Golden::ALL.iter().enumerate() {
        for py in 0..3 {
            let modelled = model_line(*g, py, 0).expect("both models agree");
            for px in 0..640 {
                if py == 0 && px < 32 {
                    continue; // the start-up exception, tested on its own
                }
                let got = colour_of(rec[py * LINE + px + 1][lane]);
                let want = expect(*g, 4, px, py, 0);
                assert_eq!(got, want, "{} px {px} py {py}", g.name());
                assert_eq!(modelled[px], want, "{} model px {px} py {py}", g.name());
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 8 * (3 * 640 - 32));
}

#[test]
fn the_goldens_on_late_lines_and_frames_match_the_closed_form_and_the_isa_model() {
    let nl = build_top(4, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &roms_of(&Golden::ALL)).unwrap();
    gpu.release().unwrap();
    // (screen line, f). Lines 100 and 239 * 2 + 1 = 479 reach the largest y; line 0 with f
    // = 255 and 0 is a frame boundary (f ticks 16 clocks before the line starts), including
    // the wrap 255 -> 0.
    let samples = [
        (3, 0u8),
        (100, 1),
        (479, 0),
        (478, 77),
        (0, 1),
        (0, 0),
        (0, 255),
        (1, 255),
        (240, 130),
    ];
    let mut checked = 0;
    for (py, f) in samples {
        seek_line(&mut gpu, py, f);
        let rec = record(&mut gpu, 30 + 640 + 2);
        for (lane, g) in Golden::ALL.iter().enumerate() {
            let modelled = model_line(*g, py, f).expect("both models agree");
            for px in 0..640 {
                let got = colour_of(rec[PIXEL_AT + px][lane]);
                let want = expect(*g, 4, px, py, f);
                assert_eq!(got, want, "{} px {px} py {py} f {f}", g.name());
                assert_eq!(
                    modelled[px],
                    want,
                    "{} model px {px} py {py} f {f}",
                    g.name()
                );
                checked += 1;
            }
        }
    }
    assert_eq!(checked, samples.len() * 8 * 640);
}

#[test]
fn hold_freezes_the_frame_counter() {
    // S5 moves with f. At the frame boundary f ticks unless hold (after its two-flop
    // synchroniser) is high; the `frm` strobe pulses either way.
    let nl = build_top(4, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &roms_of(&[Golden::S5])).unwrap();
    gpu.release().unwrap();
    for hold in [false, true] {
        gpu.set_hold(hold).unwrap();
        gpu.seek(770, 524, 9).unwrap(); // f = 9 before the tick at (783, 524)
        let rec = record(&mut gpu, 30 + 640 + 2);
        let f_shown = if hold { 9u8 } else { 10u8 };
        for px in (0..640).step_by(7) {
            let got = colour_of(rec[PIXEL_AT + px][0]);
            assert_eq!(
                got,
                expect(Golden::S5, 4, px, 0, f_shown),
                "hold={hold} px {px}"
            );
        }
    }
}

#[test]
fn rom_addr_grp_and_frm_are_the_registered_strobes_of_the_pin_map() {
    let nl = build_top(4, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &roms_of(&[Golden::S1])).unwrap();
    gpu.release().unwrap();
    for c in 0..96u64 {
        let u = gpu.pins(pin::UIO_OUT, 0).unwrap();
        assert_eq!(u & 0xF, c % 16, "rom_addr at cycle {c}");
        // grp is the registered `t == 15`: high during slot 0, but not at cycle 0 (reset)
        assert_eq!((u >> 4) & 1 == 1, c % 16 == 0 && c > 0, "grp at cycle {c}");
        assert_eq!((u >> 5) & 3, 0, "frm low, uio[7:6] zero at cycle {c}");
        gpu.tick().unwrap();
    }
    // frm: one clock per frame, at (h', v') = (784, 524) (stored h = v = 0), whether or not hold
    for hold in [false, true] {
        gpu.set_hold(hold).unwrap();
        gpu.seek(770, 524, 0).unwrap();
        let mut high = Vec::new();
        for c in 0..40u64 {
            if (gpu.pins(pin::UIO_OUT, 0).unwrap() >> 5) & 1 == 1 {
                high.push(c);
            }
            gpu.tick().unwrap();
        }
        assert_eq!(
            high,
            vec![14],
            "frm pulses once, one clock after (783, 524) (hold {hold})"
        );
    }
}

#[test]
fn vsync_is_two_lines_low_at_lines_490_and_491() {
    let nl = build_top(4, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &roms_of(&[Golden::S1])).unwrap();
    gpu.release().unwrap();
    gpu.seek(780, 488, 0).unwrap(); // 20 clocks before line 489 ends... into 490
    let n = 5 * LINE;
    let rec = record(&mut gpu, n);
    // cycle c shows canonical (h', v') = (780 + c) mod 800 on line 488 + ...
    let mut low = 0;
    for c in 0..n {
        let pos = 780 + c;
        let (h, v) = (pos % LINE, 488 + pos / LINE);
        let vs_low = (rec[c + 1][0] >> 3) & 1 == 0;
        assert_eq!(vs_low, (490..492).contains(&v), "vsync_n at h={h} v={v}");
        low += usize::from(vs_low);
    }
    assert_eq!(low, 2 * LINE, "vsync_n low for exactly two lines");
}

#[test]
fn the_lane_number_reaches_the_shader() {
    // RDS LANE then SWP: lane k shows k << 4. At 4 lanes the lane is (px / 4) mod 4.
    let rom = assemble_rom("RDS r0,LANE ; SWP r0 ; OUT r0 ; END").unwrap();
    let nl = build_top(4, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &[rom]).unwrap();
    gpu.release().unwrap();
    seek_line(&mut gpu, 10, 0);
    let rec = record(&mut gpu, 30 + 640 + 2);
    for px in 0..640 {
        let k = (px / 4) % 4;
        assert_eq!(colour_of(rec[PIXEL_AT + px][0]) as usize, k * 16, "px {px}");
    }
    // ... and at two lanes it is (px / 8) mod 2
    let nl = build_top(2, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &[rom]).unwrap();
    gpu.release().unwrap();
    seek_line(&mut gpu, 10, 0);
    let rec = record(&mut gpu, 30 + 640 + 2);
    for px in 0..640 {
        let k = (px / 8) % 2;
        assert_eq!(
            colour_of(rec[PIXEL_AT + px][0]) as usize,
            k * 16,
            "2 lanes px {px}"
        );
    }
}

#[test]
fn the_two_lane_twin_draws_the_goldens_with_pixels_eight_wide() {
    let nl = build_top(2, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &roms_of(&Golden::ALL)).unwrap();
    gpu.release().unwrap();
    let mut checked = 0;
    for (py, f) in [(0usize, 3u8), (7, 0), (333, 200)] {
        seek_line(&mut gpu, py, f);
        let rec = record(&mut gpu, 30 + 640 + 2);
        for (lane, g) in Golden::ALL.iter().enumerate() {
            for px in 0..640 {
                let got = colour_of(rec[PIXEL_AT + px][lane]);
                assert_eq!(
                    got,
                    expect(*g, 2, px, py, f),
                    "2L {} px {px} py {py}",
                    g.name()
                );
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 3 * 8 * 640);
}

#[test]
fn the_four_bit_instance_wraps_the_coordinates_and_the_colour() {
    // W = 4: RDS gives the low 4 bits of X, Y, F; the colour is 4 bits (c[3:0] = G1 G0 B1 B0).
    let nl = build_top(4, 4).unwrap();
    let s2 = assemble_rom("RDS r0,X ; OUT r0 ; END").unwrap();
    let s4 = assemble_rom("RDS r0,X ; RDS r1,Y ; XOR r0,r1 ; OUT r0 ; END").unwrap();
    let s5 =
        assemble_rom("RDS r0,X ; RDS r1,F ; ADD r0,r1 ; SHR r0 ; SHR r0 ; OUT r0 ; END").unwrap();
    let mut gpu = TopGpu::new(&nl, &[s2, s4, s5]).unwrap();
    gpu.release().unwrap();
    for (py, f) in [(0usize, 2u8), (45, 5), (300, 15)] {
        seek_line(&mut gpu, py, f);
        let rec = record(&mut gpu, 30 + 640 + 2);
        for px in 0..640 {
            let (x, y) = ((px / 4) as u8, (py / 2) as u8);
            let want = [x & 15, (x ^ y) & 15, ((x.wrapping_add(f)) & 15) >> 2];
            for (lane, w) in want.iter().enumerate() {
                let got = colour_of(rec[PIXEL_AT + px][lane]);
                assert_eq!(got, *w, "W=4 shader {lane} px {px} py {py} f {f}");
                assert!(got < 16, "no red bits at W = 4");
            }
        }
    }
}

#[test]
fn the_harness_rejects_bad_use_with_errors() {
    let nl = build_top(4, 8).unwrap();
    assert!(matches!(TopGpu::new(&nl, &[]), Err(HnlError::BadLane(_))));
    let many = vec![[0u8; 16]; 65];
    assert!(matches!(TopGpu::new(&nl, &many), Err(HnlError::BadLane(_))));
    let mut gpu = TopGpu::new(&nl, &[[0u8; 16]; 3]).unwrap();
    assert_eq!(gpu.lanes(), 3);
    assert!(gpu.pins("nope", 0).is_err());
    assert!(gpu.sim_mut().flop_count() > 0);
    // seek on a netlist that has the pins but none of the counters
    let mut b = NetlistBuilder::new("stub");
    let _ = b.input(pin::UI_IN, 8);
    let _ = b.input(pin::UIO_IN, 8);
    let _ = b.input_bit(pin::CLK);
    let _ = b.input_bit(pin::RST_N);
    let _ = b.input_bit(pin::ENA);
    let z = b.konst_bus(0, 8);
    b.output_bus(pin::UO_OUT, &z);
    b.output_bus(pin::UIO_OUT, &z);
    b.output_bus(pin::UIO_OE, &z);
    let stub = b.finish().unwrap();
    let mut gpu = TopGpu::new(&stub, &[[0u8; 16]]).unwrap();
    assert!(matches!(gpu.seek(0, 0, 0), Err(HnlError::UnknownSignal(_))));
}

#[test]
fn the_frame_boundary_is_crossed_naturally_with_the_counters_wrapping() {
    // Spec 7.5 T-d in miniature (a whole frame is 420,000 clocks, too slow for the default
    // profile): start three lines before the end of frame f = 6, run through the wrap with
    // no seek, and check every pin on every clock against the spec machine. The last three
    // lines are blank; lines 0 and 1 of the next frame are drawn with f = 7 (f ticks 16 clocks
    // before the frame starts); (h, v) are back at (0, 0) at the end of the orbit.
    let nl = build_top(4, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &roms_of(&[Golden::S1, Golden::S5])).unwrap();
    gpu.release().unwrap();
    gpu.seek(0, 522, 6).unwrap();
    let n = 6 * LINE;
    let rec = record(&mut gpu, n);
    let (mut hs_low, mut lit) = (0usize, 0usize);
    for c in 0..n {
        let (h, v) = (c % LINE, 522 + c / LINE);
        let (v, frame) = if v >= 525 { (v - 525, 7u8) } else { (v, 6u8) };
        let (uo0, uo1) = (rec[c + 1][0], rec[c + 1][1]);
        assert_eq!(
            (uo0 >> 7) & 1 == 0,
            (656..752).contains(&h),
            "hsync_n c={c}"
        );
        assert!((uo0 >> 3) & 1 == 1, "vsync_n c={c}");
        hs_low += usize::from((uo0 >> 7) & 1 == 0);
        let visible = h < 640 && v < 480;
        // group 0 of line 0 comes out of the pre-roll, which exists here (c >= 784)
        let (c0, c1) = (colour_of(uo0), colour_of(uo1));
        if visible && c >= 3 * LINE {
            assert_eq!(c0, 0x30, "S1 at c={c}");
            assert_eq!(c1, expect(Golden::S5, 4, h, v, frame), "S5 at c={c}");
            lit += 1;
        } else if !visible {
            assert_eq!((c0, c1), (0, 0), "blanking at c={c}");
        }
    }
    assert_eq!(hs_low, 96 * 6);
    assert_eq!(lit, 3 * 640);
    // the counters wrapped: 3 lines after v = 522 is (0, 0); a further 3 lines are lines 0..2
    assert_eq!(gpu.pins(pin::UIO_OUT, 0).unwrap() & 0xF, (n % 16) as u64);
}
