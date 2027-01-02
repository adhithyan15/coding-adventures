//! The real chip, in the debug profile: the golden shaders S1..S6, T1, T2 on the netlist, line by
//! line, from reset and from the seek point, recovered from the pins and compared with the
//! closed form. One simulator run carries all eight shaders, one per simulator lane.
//!
//! Whole frames (420,000 clocks each) are in `test_frames.rs`, marked `#[ignore]` and run in
//! release by BUILD. The lines here are short enough to run in every profile, and they cover
//! the same mechanisms: the pre-roll, the mask, the dirty state after a seek, and the wrap of the
//! frame counter from 255 to 0 (frame 256).

use ingotg1_isa::reference::Golden;
use ingotg1_netlist::TopGpu;
use ingotg1_render::chip::{capture, capture_from_reset, capture_seeked, chip, gpu};
use ingotg1_render::recover::{recover_line, Frame, HEIGHT, WIDTH};
use ingotg1_render::reference::expected;
use ingotg1_render::timing::{LINE_CLOCKS, SEEK_H, SEEK_LEAD};

/// One simulator lane per golden shader, each with its own ROM (the rotated image).
fn all_goldens() -> Vec<[u8; 16]> {
    Golden::ALL.iter().map(|g| g.image().rom_image()).collect()
}

/// The reference colours of screen row `py` of golden `g` in frame `f`.
fn expected_row(g: Golden, py: usize, f: u8) -> Vec<u8> {
    let frame: Frame = expected(g, f);
    frame.colours[py * WIDTH..(py + 1) * WIDTH].to_vec()
}

/// Recover screen line `line` (whose samples start at `line_start`) in each lane of `pins`.
fn lines_of(pins: &[Vec<u8>], line_start: usize, line: usize) -> Vec<Vec<u8>> {
    pins.iter()
        .map(|lane| {
            let mut out = Vec::with_capacity(WIDTH);
            recover_line(lane, line_start, line, &mut out).expect("a legal line");
            out
        })
        .collect()
}

/// Screen line `py` of frame `f`, seeked: frame 0 by the seek to the previous frame's last line,
/// and any other line by the seek to the line before it (the counter does not tick in between).
/// Line 0 of the capture starts at sample `SEEK_LEAD`.
fn seeked_line(gpu: &mut TopGpu, py: usize, f: u8) -> Vec<Vec<u8>> {
    if py == 0 {
        let pins = capture_seeked(gpu, f, SEEK_LEAD + LINE_CLOCKS).expect("capture");
        lines_of(&pins, SEEK_LEAD, 0)
    } else {
        gpu.release().expect("release");
        gpu.seek(SEEK_H, (py - 1) as u64, u64::from(f))
            .expect("seek");
        let pins = capture(gpu, SEEK_LEAD + LINE_CLOCKS).expect("capture");
        lines_of(&pins, SEEK_LEAD, py)
    }
}

/// The first frame after reset, lines 0 to 2: lines 1 and 2 are exact, and in line 0 the first
/// 32 pixels are the start-up exception (spec 4.6) while the rest of the line is exact.
#[test]
fn the_goldens_from_reset_match_the_closed_form_after_the_start_up_exception() {
    let netlist = chip().unwrap();
    let mut harness = gpu(&netlist, &all_goldens()).unwrap();
    let pins = capture_from_reset(&mut harness, 3 * LINE_CLOCKS).unwrap();
    let mut checked = 0;
    for (lane, g) in Golden::ALL.iter().enumerate() {
        for py in 0..3 {
            let got = lines_of(&pins, py * LINE_CLOCKS, py)[lane].clone();
            let want = expected_row(*g, py, 0);
            let first = if py == 0 { 32 } else { 0 };
            for px in first..WIDTH {
                assert_eq!(got[px], want[px], "{} px {px} line {py}", g.name());
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 8 * (3 * WIDTH - 32));
}

/// The start-up exception is real, and it is exactly the first 32 pixels: the groups that the
/// reset path never pre-rolled are black for S1 and S2, and group 2 (pixel 32) is right again.
#[test]
fn the_start_up_exception_is_the_first_two_groups_and_nothing_more() {
    let netlist = chip().unwrap();
    let mut harness = gpu(&netlist, &all_goldens()).unwrap();
    let pins = capture_from_reset(&mut harness, LINE_CLOCKS).unwrap();
    let line0 = lines_of(&pins, 0, 0);
    let s1 = &line0[Golden::ALL.iter().position(|g| *g == Golden::S1).unwrap()];
    let s2 = &line0[Golden::ALL.iter().position(|g| *g == Golden::S2).unwrap()];
    assert!(
        s1[..32].iter().all(|&c| c == 0),
        "S1 is black in the first 32 pixels"
    );
    assert!(
        s2[..32].iter().all(|&c| c == 0),
        "S2 is black in the first 32 pixels"
    );
    assert_eq!(s1[32], 48, "S1 is red from pixel 32");
}

/// Screen lines of the frame at f = 0 and f = 1, seeked: the top, the middle, the bottom, and the
/// last line (`y = 239`, the largest shader row). Every pixel of every golden matches the
/// closed form.
#[test]
fn the_goldens_on_seeked_lines_match_the_closed_form() {
    let netlist = chip().unwrap();
    let mut harness = gpu(&netlist, &all_goldens()).unwrap();
    for (py, f) in [
        (0usize, 0u8),
        (1, 0),
        (3, 1),
        (100, 1),
        (240, 7),
        (478, 77),
        (479, 0),
    ] {
        let rows = seeked_line(&mut harness, py, f);
        for (lane, g) in Golden::ALL.iter().enumerate() {
            assert_eq!(
                rows[lane],
                expected_row(*g, py, f),
                "{} line {py} f {f}",
                g.name()
            );
        }
    }
}

/// The wrap: the counter holds 255 before the tick at (783, 524), so the frame after the seek
/// point shows 0, and the S5 shader moves back to its f = 0 picture (frame 256).
#[test]
fn the_frame_counter_wraps_from_255_to_0_on_the_chip() {
    let netlist = chip().unwrap();
    let s5 = Golden::ALL.iter().position(|g| *g == Golden::S5).unwrap();
    let mut harness = gpu(&netlist, &all_goldens()).unwrap();
    let rows = seeked_line(&mut harness, 0, 0);
    assert_eq!(
        rows[s5],
        expected_row(Golden::S5, 0, 0),
        "f = 0 after the wrap"
    );
    let rows = seeked_line(&mut harness, 0, 255);
    assert_eq!(rows[s5], expected_row(Golden::S5, 0, 255), "f = 255");
    assert_ne!(
        expected_row(Golden::S5, 0, 255),
        expected_row(Golden::S5, 0, 0),
        "the two frames really differ"
    );
}

/// The whole-picture size constant agrees with the lines the chip is asked for.
#[test]
fn a_frame_has_the_screen_size() {
    assert_eq!((WIDTH, HEIGHT), (640, 480));
    assert_eq!(expected(Golden::S1, 0).colours.len(), WIDTH * HEIGHT);
}

/// The comparison has teeth on the real chip: one changed byte of the shader changes the picture.
/// S1 loads its colour with `LDI r0,3` (`0x83`); `LDI r0,1` (`0x81`) makes the colour
/// `0x10` = 16 instead of 48, and the seeked line must fail the closed form.
#[test]
fn a_one_byte_change_in_the_shader_is_visible_on_the_chip() {
    let netlist = chip().unwrap();
    let mut bytes = Golden::S1.bytes().to_vec();
    assert_eq!(bytes[0], 0x83, "S1 starts with LDI r0,3");
    bytes[0] = 0x81;
    let changed = ingotg1_isa::ShaderImage::new(&bytes).unwrap().rom_image();
    let mut harness = gpu(&netlist, &[changed]).unwrap();
    let rows = seeked_line(&mut harness, 3, 0);
    assert_eq!(rows[0][100], 16, "LDI r0,1 then SWP gives colour 16");
    assert_ne!(rows[0], expected_row(Golden::S1, 3, 0));
}

/// The scratch shader that makes the high bits of `y` visible: `RDS r0,Y ; SHR ; SHR ; OUT ; END`
/// shows `y >> 2` as the colour. No golden has an output that depends on bits 6 and 7 of `y`
/// (the goldens use `y` only through its low bits), so without this test a chip that dropped
/// those bits would pass every golden. `y` runs to 239, so rows 128..479 have bit 6 or 7 set.
fn y_shift_shader() -> [u8; 16] {
    let image = ingotg1_isa::assembler::assemble("RDS r0,Y ; SHR r0 ; SHR r0 ; OUT r0 ; END")
        .expect("the scratch shader assembles");
    assert_eq!(
        image.written(),
        &[0xD1, 0xC1, 0xC1, 0xE0, 0xFF],
        "RDS r0,Y is D1, SHR r0 is C1, OUT r0 is E0, END is FF"
    );
    image.rom_image()
}

/// Rows around the changes of bits 6 and 7 of `y` (rows 128, 256 and 384 are `y` = 64, 128,
/// 192), and the last rows (`y` = 239), each recovered from the pins and compared with `y >> 2`
/// computed here from the reference's pixel mapping (two screen rows per shader line).
#[test]
fn the_high_bits_of_y_reach_the_pins() {
    let netlist = chip().unwrap();
    let mut harness = gpu(&netlist, &[y_shift_shader()]).unwrap();
    let rows = [
        126usize, 127, 128, 129, 254, 255, 256, 257, 300, 382, 383, 384, 385, 440, 478, 479,
    ];
    for py in rows {
        let got = &seeked_line(&mut harness, py, 1)[0];
        let y = py / ingotg1_render::reference::ROWS_PER_SHADER_LINE;
        let want = vec![(y >> 2) as u8 & 63; WIDTH];
        assert_eq!(got, &want, "row {py} (y = {y})");
    }
}
