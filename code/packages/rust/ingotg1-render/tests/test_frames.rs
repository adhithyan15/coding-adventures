//! Whole frames: the acceptance of G1-11, pixel by pixel, for the golden shaders S1..S6, T1 and
//! T2 at the frames the spec lists (`f = 0, 1, 255, 256`).
//!
//! Every test here is `#[ignore]`: one frame is 420,000 clocks, which takes minutes in the debug
//! profile. BUILD and BUILD_windows run them in release with
//! `cargo test --release -p ingotg1-render -- --ignored` (every ignored test of the crate is in
//! this file, and the names all start with `full_frame`). Nothing is skipped or weakened: a plain
//! `cargo test` still runs every line-level test in `test_chip.rs`.
//!
//! Each test runs the eight shaders at once, one per simulator lane, so one run checks eight
//! pictures.

use std::path::PathBuf;

use ingotg1_isa::reference::Golden;
use ingotg1_render::chip::{chip, gpu, render, render_consecutive};
use ingotg1_render::cli::run;
use ingotg1_render::ppm::decode;
use ingotg1_render::recover::{Frame, HEIGHT, WIDTH};
use ingotg1_render::reference::{compare, expected};
use ingotg1_render::timing::STARTUP_EXCLUDED;

fn all_goldens() -> Vec<[u8; 16]> {
    Golden::ALL.iter().map(|g| g.image().rom_image()).collect()
}

/// Frames 0 and 1 from one natural run from reset (no seek). Frame 0 carries the start-up
/// exception, so its 32 colour clocks are excluded and nothing else is; frame 1 is exact.
/// Also checks that frame 1 from the seek shortcut is identical to the natural frame 1.
#[test]
#[ignore = "Slow in debug. Both build recipes run this full-frame test in release."]
fn full_frame_natural_run_frames_0_and_1_match_the_closed_form() {
    let netlist = chip().unwrap();
    let mut harness = gpu(&netlist, &all_goldens()).unwrap();
    let frames = render_consecutive(&mut harness, 2).unwrap();
    for (lane, g) in Golden::ALL.iter().enumerate() {
        let c0 = compare(&frames[0][lane], &expected(*g, 0), true);
        assert!(
            c0.is_exact(),
            "{} frame 0: {:?}",
            g.name(),
            &c0.mismatches[..c0.mismatches.len().min(5)]
        );
        assert_eq!(
            c0.excluded,
            STARTUP_EXCLUDED,
            "{} frame 0 start-up",
            g.name()
        );
        assert_eq!(c0.checked + c0.excluded, WIDTH * HEIGHT);
        let c1 = compare(&frames[1][lane], &expected(*g, 1), false);
        assert!(
            c1.is_exact(),
            "{} frame 1: {:?}",
            g.name(),
            &c1.mismatches[..c1.mismatches.len().min(5)]
        );
        assert_eq!(c1.checked, WIDTH * HEIGHT);
    }
}

/// The seek shortcut is the natural run: frame 1 reached by seek (the pre-roll, dirty chip) is
/// identical, pixel for pixel and for every lane, to frame 1 of the natural run from reset.
#[test]
#[ignore = "Slow in debug. Both build recipes run this full-frame test in release."]
fn full_frame_seek_matches_the_natural_run() {
    let netlist = chip().unwrap();
    let mut harness = gpu(&netlist, &all_goldens()).unwrap();
    let natural: Vec<Frame> = render_consecutive(&mut harness, 2).unwrap().remove(1);
    let seeked = render(&mut harness, 1).unwrap();
    assert_eq!(
        seeked, natural,
        "frame 1 by seek equals the natural frame 1"
    );
}

/// Frames 255 and 256, both by seek: the frame counter shows 255, then (after the wrap) 0. The
/// closed form takes f mod 256, so frame 256 is checked against f = 0.
#[test]
#[ignore = "Slow in debug. Both build recipes run this full-frame test in release."]
fn full_frame_seeked_frames_255_and_256_match_the_closed_form() {
    let netlist = chip().unwrap();
    let mut harness = gpu(&netlist, &all_goldens()).unwrap();
    for (n, shown) in [(255u64, 255u8), (256, 0)] {
        let frames = render(&mut harness, n).unwrap();
        for (lane, g) in Golden::ALL.iter().enumerate() {
            let c = compare(&frames[lane], &expected(*g, shown), false);
            assert!(
                c.is_exact(),
                "{} frame {n} (f = {shown}): {:?}",
                g.name(),
                &c.mismatches[..c.mismatches.len().min(5)]
            );
            assert_eq!(c.checked, WIDTH * HEIGHT);
        }
    }
}

/// The command line end to end: a PPM of frame 0 and a PPM and VCD of frame 1, each checked
/// against the closed form (exit code 0), with the files read back from disk.
#[test]
#[ignore = "Slow in debug. Both build recipes run this full-frame test in release."]
fn full_frame_cli_writes_checked_ppm_and_vcd_files() {
    let dir: PathBuf = std::env::temp_dir().join(format!("ingotg1-render-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();

    let frame0 = dir.join("s6-frame0.ppm");
    let args: Vec<String> = ["--shader", "S6", "--frame", "0", "--check", "--out"]
        .iter()
        .map(|s| s.to_string())
        .chain([frame0.to_string_lossy().into_owned()])
        .collect();
    assert_eq!(
        run(&args, &mut out, &mut err),
        0,
        "{}",
        String::from_utf8_lossy(&err)
    );
    let vcd0 = dir.join("s6-frame0.vcd");
    let args: Vec<String> = args
        .into_iter()
        .chain(["--vcd".to_string(), vcd0.to_string_lossy().into_owned()])
        .collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(
        run(&args, &mut out, &mut err),
        0,
        "{}",
        String::from_utf8_lossy(&err)
    );
    // `--frame 0` traces from reset: the first change of the group window is at clock 312.
    let text = std::fs::read_to_string(&vcd0).unwrap();
    assert!(text.contains(&format!("#{}\n", 40 * 312)));
    assert!(!text.contains(&format!("#{}\n", 40 * (312 - 1))));
    let image = decode(&std::fs::read(&frame0).unwrap()).unwrap();
    assert_eq!((image.width, image.height), (WIDTH, HEIGHT));
    // S6 is red (48 = [255, 0, 0]) at the left of the picture and blue (3) at the right.
    let right = (100 * WIDTH + 600) * 3;
    assert_eq!(&image.rgb[right..right + 3], &[0, 0, 255]);

    let frame1 = dir.join("t2-frame1.ppm");
    let vcd = dir.join("t2-frame1.vcd");
    let args: Vec<String> = [
        "--shader",
        "T2",
        "--frame",
        "1",
        "--check",
        "--out",
        &frame1.to_string_lossy(),
        "--vcd",
        &vcd.to_string_lossy(),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(
        run(&args, &mut out, &mut err),
        0,
        "{}",
        String::from_utf8_lossy(&err)
    );
    assert!(String::from_utf8_lossy(&out).contains("0 mismatches"));
    let text = std::fs::read_to_string(&vcd).unwrap();
    assert!(text.contains("$enddefinitions"));
    assert!(decode(&std::fs::read(&frame1).unwrap()).is_ok());

    // Without --check the picture is written and the exit code is 0 whatever it shows.
    let plain = dir.join("s5-frame256.ppm");
    let args: Vec<String> = ["--shader", "S5", "--frame", "256", "--out"]
        .iter()
        .map(|s| s.to_string())
        .chain([plain.to_string_lossy().into_owned()])
        .collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(run(&args, &mut out, &mut err), 0);
    assert!(!String::from_utf8_lossy(&out).contains("mismatches"));
    assert!(decode(&std::fs::read(&plain).unwrap()).is_ok());

    std::fs::remove_dir_all(&dir).unwrap();
}

/// The whole frame of the `y >> 2` scratch shader (`RDS r0,Y ; SHR ; SHR ; OUT ; END`, bytes
/// `D1 C1 C1 E0 FF`) at frame 1: every row of every column is `y >> 2`, with `y` the shader line
/// (two screen rows each) up to 239, so bits 6 and 7 of `y` are observed on rows 128..479.
#[test]
#[ignore = "Slow in debug. Both build recipes run this full-frame test in release."]
fn full_frame_the_high_bits_of_y_reach_the_pins() {
    let image =
        ingotg1_isa::assembler::assemble("RDS r0,Y ; SHR r0 ; SHR r0 ; OUT r0 ; END").unwrap();
    assert_eq!(image.written(), &[0xD1, 0xC1, 0xC1, 0xE0, 0xFF]);
    let netlist = chip().unwrap();
    let mut harness = gpu(&netlist, &[image.rom_image()]).unwrap();
    let frame = render(&mut harness, 1).unwrap().remove(0);
    for py in 0..HEIGHT {
        let y = py / ingotg1_render::reference::ROWS_PER_SHADER_LINE;
        for px in 0..WIDTH {
            assert_eq!(frame.at(px, py), (y >> 2) as u8 & 63, "x {px} row {py}");
        }
    }
}

/// The vertical-blanking and sync faults, planted on the pins of the **real chip** (S1, frame 1,
/// from the seek point): the clean capture recovers, and each planted fault is refused by name.
#[test]
#[ignore = "Slow in debug. Both build recipes run this full-frame test in release."]
fn full_frame_planted_faults_on_the_real_pins_are_refused() {
    use ingotg1_render::chip::capture_seeked;
    use ingotg1_render::recover::{recover_frame, RecoverError};
    use ingotg1_render::timing::{LINE_CLOCKS, SEEK_CAPTURE, SEEK_LEAD};

    let netlist = chip().unwrap();
    let mut harness = gpu(&netlist, &[Golden::S1.image().rom_image()]).unwrap();
    let clean = capture_seeked(&mut harness, 1, SEEK_CAPTURE)
        .unwrap()
        .remove(0);
    assert!(recover_frame(&clean).is_ok(), "the unplanted capture");
    let line = |l: usize| SEEK_LEAD + l * LINE_CLOCKS;

    let mut pins = clean.clone();
    pins[line(500) + 100] |= 0x01;
    assert!(matches!(
        recover_frame(&pins),
        Err(RecoverError::BlankingColour { offset: 100, .. })
    ));

    let mut pins = clean.clone();
    for p in &mut pins[line(480)..line(525)] {
        *p |= 0x80;
    }
    assert!(matches!(
        recover_frame(&pins),
        Err(RecoverError::HsyncOffset { found: None, .. })
    ));

    let mut pins = clean.clone();
    for l in 0..480 {
        pins[line(l) + 780] &= !0x80;
        pins[line(l) + 781] &= !0x80;
    }
    assert!(matches!(
        recover_frame(&pins),
        Err(RecoverError::HsyncGlitch { offset: 780, .. })
    ));

    let mut pins = clean;
    for p in &mut pins[line(510)..line(512)] {
        *p &= !0x08;
    }
    assert!(matches!(
        recover_frame(&pins),
        Err(RecoverError::VsyncMisplaced { line: 510, .. })
    ));
}
