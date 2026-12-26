//! The pin model against the netlist: the testbench's expected vectors come from the closed
//! form and the VGA numbers; here the netlist itself (`TopGpu`, without the wrapper's two
//! synchronizer clocks) must produce the same words.

use ingotg1_isa::reference::Golden;
use ingotg1_netlist::{build_top, pin, TopGpu};
use ingotg1_tt_package::model::{
    colour, line, uio_out, uo_out, Vectors, FRAME, FRM_AT, LINE, LINES, STARTUP_CLOCKS,
};
use ingotg1_tt_package::scenes::SCENES;

fn word(gpu: &TopGpu, lane: usize) -> u16 {
    let uio = gpu.pins(pin::UIO_OUT, lane).unwrap() as u16;
    (uio << 8) | gpu.uo(lane).unwrap() as u16
}

/// The mask of the bits checked at clock `c` from reset.
fn mask(c: usize) -> u16 {
    if c < STARTUP_CLOCKS {
        0xFF88
    } else {
        0xFFFF
    }
}

#[test]
fn the_pin_byte_is_the_tiny_vga_order() {
    assert_eq!(uo_out(0, 0, 0), 0x88);
    assert_eq!(uo_out(0, 0, 63), 0xFF);
    assert_eq!(uo_out(0, 0, 0b10_00_00), 0x89); // R1
    assert_eq!(uo_out(0, 0, 0b01_00_00), 0x98); // R0
    assert_eq!(uo_out(0, 0, 0b00_10_00), 0x8A); // G1
    assert_eq!(uo_out(0, 0, 0b00_00_01), 0xC8); // B0
    assert_eq!(uo_out(640, 0, 63), 0x88); // blanking
    assert_eq!(uo_out(656, 0, 63), 0x08); // hsync
    assert_eq!(uo_out(752, 0, 63), 0x88);
    assert_eq!(uo_out(0, 480, 63), 0x88);
    assert_eq!(uo_out(0, 490, 0), 0x80); // vsync
    assert_eq!(uo_out(0, 492, 0), 0x88);
    assert_eq!(uio_out(1), 1);
    assert_eq!(uio_out(16), 0x10);
    assert_eq!(uio_out(FRM_AT), 0x30);
    assert_eq!(uio_out(FRM_AT + FRAME), 0x30);
}

#[test]
fn equal_lines_are_stored_once_and_looked_up() {
    let v = Vectors::new(Golden::S5, &[0, 1, 1]);
    assert_eq!(v.index.len(), 3 * LINES);
    assert_eq!(v.lines.len(), 5);
    assert_eq!(v.at(3 * FRAME), None);
    assert_eq!(v.at(FRAME), Some(line(Golden::S5, 0, 1)[0]));
    assert_eq!(v.at(2 * FRAME + 3), v.at(FRAME + 3));
    assert_ne!(v.at(12), v.at(FRAME + 12));
    assert_eq!(v.lines_text().lines().count(), 5 * LINE);
    assert_eq!(v.index_text().lines().count(), 3 * LINES);
    assert_eq!(colour(Golden::S5, 4, 0, 3), 1);
}

#[test]
fn the_netlist_matches_the_model_from_reset() {
    let nl = build_top(4, 8).unwrap();
    let roms: Vec<_> = SCENES
        .iter()
        .map(|s| s.shader.image().rom_image())
        .collect();
    let mut gpu = TopGpu::new(&nl, &roms).unwrap();
    gpu.release().unwrap();
    let want: Vec<Vectors> = SCENES
        .iter()
        .map(|s| Vectors::new(s.shader, &[0]))
        .collect();
    for c in 0..3 * LINE {
        gpu.tick().unwrap();
        for (lane, v) in want.iter().enumerate() {
            let m = mask(c);
            assert_eq!(
                word(&gpu, lane) & m,
                v.at(c).unwrap() & m,
                "lane {lane} c {c}"
            );
        }
    }
}

#[test]
fn the_netlist_matches_the_model_on_late_lines_and_later_frames() {
    let nl = build_top(4, 8).unwrap();
    for s in SCENES {
        let mut gpu = TopGpu::new(&nl, &[s.shader.image().rom_image()]).unwrap();
        gpu.release().unwrap();
        for (v, f) in [
            (3, 0),
            (239, 1),
            (479, 0),
            (480, 0),
            (490, 0),
            (524, 1),
            (0, 1),
        ] {
            // Start in the pre-roll of the previous line; f ticks at (783, 524).
            let (pv, pf) = if v == 0 {
                (524, f - 1u64)
            } else {
                (v as u64 - 1, f)
            };
            gpu.seek(770, pv, pf).unwrap();
            gpu.run(30).unwrap();
            // Line 524 ends by ticking f, so its own words still show the old f.
            let want = line(s.shader, v, f as u8);
            for (h, w) in want.iter().enumerate() {
                gpu.tick().unwrap();
                assert_eq!(word(&gpu, 0), *w, "{} v {v} f {f} h {h}", s.name());
            }
        }
    }
}

/// Every pin on every clock of every frame of every scene, as the testbench will see it, but
/// on the netlist.  Slow without optimisation; BUILD runs it in release.
#[test]
#[ignore = "three whole frames: run with --release -- --ignored"]
fn the_netlist_matches_every_vector_of_every_scene() {
    let nl = build_top(4, 8).unwrap();
    for s in SCENES {
        let want = s.vectors();
        let mut gpu = TopGpu::new(&nl, &[s.shader.image().rom_image()]).unwrap();
        gpu.release().unwrap();
        for c in 0..s.frames.len() * FRAME {
            if s.hold_from.map(|f| f * FRAME) == Some(c) {
                gpu.set_hold(true).unwrap();
            }
            gpu.tick().unwrap();
            let m = mask(c);
            assert_eq!(
                word(&gpu, 0) & m,
                want.at(c).unwrap() & m,
                "{} clock {c}",
                s.name()
            );
        }
    }
}
