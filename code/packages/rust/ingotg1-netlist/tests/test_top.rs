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
//!   3, 100, 240, 478 and 479 (the last one has `y = 239`) and the **first line of a frame**
//!   with `f` = 0, 1, 255 -> 0. A ninth shader, `y >> 2`, makes `y[7:6]` visible.
//! * **Whole frames, no seek.** `full_frame_*` (`#[ignore]`d in the debug profile and run in
//!   release by BUILD): two frames from reset, every pin on every clock; and a short natural
//!   crossing of the frame boundary that runs in every profile.
//! * **The `start` wire.** Two raw images with live code after `END` and with `END` in slot 15
//!   (the goldens are all padded with zeros after `END`, which hides a wrong `start`).
//! * **Pins.** `hsync_n`, `vsync_n` and the `active` window on every clock of three lines and of
//!   the vsync pulse; `rom_addr`, `grp`, `frm`, `uio_oe`.
//! * **Reset.** All flops 0, sync pins high and colour 0, at once and mid-run.
//! * **Twin.** Two lanes (G1-2L) and the 4-bit instance. **Switching the shader** with
//!   `TopGpu::set_rom`: the contract of the README.
//!
//! The netlist is compared with the hand-written closed form, and the ISA model is compared
//! with the same closed form, so the netlist and the model agree through it, not directly.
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
use ingotg1_isa::ShaderImage;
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
    // lane 8 is `y >> 2` (y up to 239 sets y[7:6], which no golden shows)
    let mut roms = roms_of(&Golden::ALL);
    roms.push(assemble_rom("RDS r0,Y ; SHR r0 ; SHR r0 ; OUT r0 ; END").unwrap());
    let mut gpu = TopGpu::new(&nl, &roms).unwrap();
    gpu.release().unwrap();
    // (screen line, f). Line 479 has y = 239, the largest; line 0 with f = 255 and 0 is a frame
    // boundary (f ticks 16 clocks before the line starts), including the wrap 255 -> 0.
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
        for px in 0..640 {
            let want = ((py / 2) as u8) >> 2;
            assert_eq!(
                colour_of(rec[PIXEL_AT + px][8]),
                want,
                "y>>2 px {px} py {py}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, samples.len() * 9 * 640);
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
    gpu.seek(780, 488, 0).unwrap(); // 20 clocks before the end of line 488; vsync starts at line 490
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
    // Three views of `RDS r0,LANE`, so that every bit of the W-bit `lane_id` port can show:
    //   A: OUT r0              -> k            (lane_id[5:0])
    //   B: SWP ; OUT           -> k << 4       (lane_id[1:0] as the red pair)
    //   C: SWP ; SHR ; SHR ; OUT -> k << 2 | lane_id[7:6]   (lane_id[7:6] through the swap)
    // `lane_id` is a constant k, so the upper bits must read 0.
    let roms = [
        assemble_rom("RDS r0,LANE ; OUT r0 ; END").unwrap(),
        assemble_rom("RDS r0,LANE ; SWP r0 ; OUT r0 ; END").unwrap(),
        assemble_rom("RDS r0,LANE ; SWP r0 ; SHR r0 ; SHR r0 ; OUT r0 ; END").unwrap(),
    ];
    // At 4 lanes the lane is (px / 4) mod 4; at two lanes it is (px / 8) mod 2.
    for (lanes, per_lane) in [(4usize, 4usize), (2, 8)] {
        let nl = build_top(lanes, 8).unwrap();
        let mut gpu = TopGpu::new(&nl, &roms).unwrap();
        gpu.release().unwrap();
        seek_line(&mut gpu, 10, 0);
        let rec = record(&mut gpu, 30 + 640 + 2);
        for px in 0..640 {
            let k = (px / per_lane) % lanes;
            let got: Vec<usize> = (0..3)
                .map(|l| colour_of(rec[PIXEL_AT + px][l]) as usize)
                .collect();
            assert_eq!(got, vec![k, k * 16, k * 4], "{lanes} lanes px {px}");
        }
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
    // seek and set_rom range checks
    for (h, v, f) in [(800, 0, 0), (0, 525, 0), (0, 0, 256)] {
        assert!(
            matches!(gpu.seek(h, v, f), Err(HnlError::BadLane(_))),
            "{h} {v} {f}"
        );
    }
    assert!(gpu.seek(799, 524, 255).is_ok());
    assert!(matches!(gpu.set_rom(3, [0; 16]), Err(HnlError::BadLane(_))));
    assert!(gpu.set_rom(2, [0; 16]).is_ok());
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
    // before the frame starts). S4 (`(x ^ y) & 63`) pins `y`, so a counter that did not wrap
    // to (0, 0) would show in the picture.
    let nl = build_top(4, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &roms_of(&[Golden::S1, Golden::S5, Golden::S4])).unwrap();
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
        let (c0, c1, c2) = (colour_of(uo0), colour_of(uo1), colour_of(rec[c + 1][2]));
        if visible && c >= 3 * LINE {
            assert_eq!(c0, 0x30, "S1 at c={c}");
            assert_eq!(c1, expect(Golden::S5, 4, h, v, frame), "S5 at c={c}");
            assert_eq!(c2, expect(Golden::S4, 4, h, v, frame), "S4 at c={c}");
            lit += 1;
        } else if !visible {
            assert_eq!((c0, c1, c2), (0, 0, 0), "blanking at c={c}");
        }
    }
    assert_eq!(hs_low, 96 * 6);
    assert_eq!(lit, 3 * 640);
    // S4's `y` was checked on the three lines after the wrap (v = 0, 1, 2 -> y = 0, 0, 1), so
    // (h, v) really wrapped to (0, 0); and the slot counter is where it must be.
    assert_eq!(gpu.pins(pin::UIO_OUT, 0).unwrap() & 0xF, (n % 16) as u64);
}

/// The natural image of `bytes` (at most 16), rotated for the ROM.
fn raw_rom(bytes: &[u8]) -> [u8; 16] {
    ShaderImage::new(bytes).unwrap().rom_image()
}

#[test]
fn live_code_after_end_and_end_in_slot_15_both_behave() {
    // The goldens are padded with 0x00 after END, which is a no-op whether or not the freeze is
    // released at slot 0 correctly, so they cannot see the `start` wire into `ig1_front`
    // (a `start` that is really `nstart` passes every golden). Two raw images can:
    //   A: LDI r0,3 ; SWP r0 ; OUT r0 ; END ; LDI r0,0 ; OUT r0
    //      code after END is frozen out: the colour stays 48, not 0.
    //   B: the same shader with END in slot 15 as well: `done` is set in the last slot, and
    //      slot 0 of the next group must still run (done_eff = done AND NOT start).
    let a = raw_rom(&[0x83, 0xC3, 0xE0, 0xFF, 0x80, 0xE0]);
    let mut b_bytes = [0u8; 16];
    b_bytes[..4].copy_from_slice(&[0x83, 0xC3, 0xE0, 0xFF]);
    b_bytes[15] = 0xFF;
    let b = raw_rom(&b_bytes);
    for lanes in [4, 2] {
        let nl = build_top(lanes, 8).unwrap();
        let mut gpu = TopGpu::new(&nl, &[a, b]).unwrap();
        gpu.release().unwrap();
        seek_line(&mut gpu, 40, 0);
        let rec = record(&mut gpu, 30 + 640 + 2);
        for px in 0..640 {
            for (lane, uo) in rec[PIXEL_AT + px].iter().enumerate() {
                assert_eq!(colour_of(*uo), 48, "{lanes} lanes: image {lane} px {px}");
            }
        }
    }
}

/// The result of changing the ROM so that the data for `h' = switch_at` (and every later clock)
/// of line 524 comes from the new image, as the colours of the first 32 pixels of line 0 and the
/// colour of pixel 100.
fn switch_run(switch_at: usize) -> (Vec<u8>, u8) {
    let old = raw_rom(&[0x83, 0xC3, 0xE0, 0xFF]); // S1: red 0x30
    let new = raw_rom(&[0x8C, 0xE0, 0xFF]); // LDI r0,12 ; OUT r0: green 12
    let nl = build_top(4, 8).unwrap();
    let mut gpu = TopGpu::new(&nl, &[old]).unwrap();
    gpu.release().unwrap();
    gpu.seek(700, 523, 4).unwrap();
    gpu.run(800).unwrap(); // (h', v') = (700, 524), reached by clocking
    let mut line0 = Vec::new();
    let mut at_100 = 0;
    for c in 0..100 + 32 + 100 + 2 {
        if (700 + c) % 800 == switch_at && c < 100 {
            gpu.set_rom(0, new).unwrap();
        }
        gpu.tick().unwrap();
        // the pins show cycle c, so line 0 pixel p is cycle 100 + p
        if (100..132).contains(&c) {
            line0.push(colour_of(gpu.uo(0).unwrap()));
        }
        if c == 200 {
            at_100 = colour_of(gpu.uo(0).unwrap());
        }
    }
    (line0, at_100)
}

#[test]
fn a_shader_switch_is_clean_only_if_the_new_slot_0_byte_is_there_by_783_524() {
    // The contract (spec 5): the byte of slot 0 of the first group is fetched at h' = 783 of
    // line 524 (address 15 of the rotated image). New data on the pins from h' <= 783 gives a
    // clean first line; from 784 the first group runs the old slot 0, from 785 the old slots
    // 0 and 1 (it shows 3 and 48 here: neither shader's colour). Groups 1.. are always clean.
    for switch_at in [700, 760, 782, 783] {
        let (line0, p100) = switch_run(switch_at);
        assert!(
            line0[16..].iter().all(|&c| c == 12),
            "switch at {switch_at}: {line0:?}"
        );
        assert!(
            line0[..16].iter().all(|&c| c == 12),
            "switch at {switch_at}: group 0"
        );
        assert_eq!(p100, 12);
    }
    let (line0, p100) = switch_run(784);
    assert!(
        line0[..16].iter().all(|&c| c == 3),
        "one old byte: {line0:?}"
    );
    assert!(line0[16..].iter().all(|&c| c == 12));
    assert_eq!(p100, 12);
    let (line0, p100) = switch_run(785);
    assert!(
        line0[..16].iter().all(|&c| c == 48),
        "two old bytes: {line0:?}"
    );
    assert!(line0[16..].iter().all(|&c| c == 12));
    assert_eq!(p100, 12);
}

/// Every pin on every clock for `frames` frames plus `extra` clocks, from reset, with no seek.
fn full_frames(frames: usize, extra: usize) {
    let nl = build_top(4, 8).unwrap();
    let mut roms: Vec<[u8; 16]> = roms_of(&Golden::ALL);
    roms.push(assemble_rom("RDS r0,Y ; SHR r0 ; SHR r0 ; OUT r0 ; END").unwrap());
    roms.push(raw_rom(&[0x83, 0xC3, 0xE0, 0xFF, 0x80, 0xE0]));
    let mut b15 = [0u8; 16];
    b15[..4].copy_from_slice(&[0x83, 0xC3, 0xE0, 0xFF]);
    b15[15] = 0xFF;
    roms.push(raw_rom(&b15));
    let mut gpu = TopGpu::new(&nl, &roms).unwrap();
    gpu.release().unwrap();
    let frame = 800 * 525;
    let n = frames * frame + extra;
    let (mut hs_low, mut vs_low, mut frm_high) = (0usize, 0usize, 0usize);
    for c in 0..n {
        // before the edge the chip is in canonical cycle c: strobes are functions of it
        let (h, v, fr) = (c % 800, (c / 800) % 525, c / frame);
        let u = gpu.pins(pin::UIO_OUT, 0).unwrap();
        assert_eq!(u & 0xF, (h % 16) as u64, "rom_addr c={c}");
        assert_eq!((u >> 4) & 1 == 1, h % 16 == 0 && c > 0, "grp c={c}");
        let frm = (u >> 5) & 1 == 1;
        assert_eq!(frm, h == 784 && v == 524, "frm c={c}");
        frm_high += usize::from(frm);
        gpu.tick().unwrap();
        // the pins now show cycle c
        let uo = gpu.uo(0).unwrap();
        assert_eq!((uo >> 7) & 1 == 0, (656..752).contains(&h), "hsync_n c={c}");
        assert_eq!((uo >> 3) & 1 == 0, (490..492).contains(&v), "vsync_n c={c}");
        hs_low += usize::from((uo >> 7) & 1 == 0);
        vs_low += usize::from((uo >> 3) & 1 == 0);
        let visible = h < 640 && v < 480;
        // the 32 clocks of the start-up exception (spec 4.5): excluded, and only those
        if c < 32 {
            continue;
        }
        let f = fr as u8;
        for l in 0..roms.len() {
            let col = colour_of(gpu.uo(l).unwrap());
            let want = match l {
                0..=7 => closed_form(Golden::ALL[l], (h / 4) as u8, (v / 2) as u8, f),
                8 => ((v / 2) as u8) >> 2,
                _ => 0x30,
            };
            let want = if visible { want } else { 0 };
            assert_eq!(
                col, want,
                "colour c={c} (h={h}, v={v}, frame {fr}) lane {l}"
            );
        }
    }
    // the counts, by brute force over the clock numbers
    let count = |f: &dyn Fn(usize) -> bool| (0..n).filter(|&c| f(c)).count();
    assert_eq!(hs_low, count(&|c| (656..752).contains(&(c % 800))));
    assert_eq!(vs_low, count(&|c| (490..492).contains(&((c / 800) % 525))));
    assert_eq!(frm_high, count(&|c| c % frame == 524 * 800 + 784));
}

#[test]
#[ignore = "840,000 clocks: run in release by BUILD (--ignored full_frame)"]
fn full_frame_two_frames_from_reset_match_every_pin_every_clock() {
    // The natural orbit (spec 7.5 T-d): 840,000 clocks and the start of a third frame, no seek.
    // It takes about 20 seconds in release and minutes in debug, so it is `#[ignore]`d here and
    // BUILD and BUILD_windows run it with `--release -- --ignored full_frame`.
    full_frames(2, 1600);
}

#[test]
fn full_frame_smoke_run_covers_the_same_checks_for_the_first_lines() {
    // The same checker on the first 3.5 lines, so the check itself runs in every profile.
    full_frames(0, 2800);
}
