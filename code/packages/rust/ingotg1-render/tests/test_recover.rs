//! The pin-to-image recovery on synthetic pin streams with known answers (no simulator).
//!
//! A synthetic frame is what a perfect chip would show: the sync pins at their VGA positions,
//! the colour pins at the colour of each active clock, and black everywhere else. Each test
//! then breaks one thing and checks that the recovery names it. A check that names its
//! planted fault is the evidence that the check has teeth.

use ingotg1_netlist::UO_COLOUR_BIT;
use ingotg1_render::chip::{recover_seeked, RenderError};
use ingotg1_render::recover::{
    find_frame_start, hsync_low, recover_frame, recover_line, vsync_low, RecoverError, HEIGHT,
    WIDTH,
};
use ingotg1_render::timing::{FRAME_CLOCKS, FRAME_LINES, HSYNC_OFFSET, H_SYNC, LINE_CLOCKS};

/// The pin byte of colour `c`, with both sync pins high (inactive).
fn pins_of(c: u8) -> u8 {
    let mut uo = 0x88u8;
    for (pin, bit) in UO_COLOUR_BIT.iter().enumerate() {
        if let Some(bit) = bit {
            uo |= ((c >> bit) & 1) << pin;
        }
    }
    uo
}

/// A perfect frame: line `l`, clock `o` shows `colour(l, o)` inside the active window and black
/// in the blanking, with hsync low for clocks `656..752` of each line and vsync low for lines
/// `490..492`. `prefix` clocks of black come before line 0.
fn synthetic(prefix: usize, colour: impl Fn(usize, usize) -> u8) -> Vec<u8> {
    let mut pins = vec![0x88u8; prefix];
    for line in 0..FRAME_LINES {
        for o in 0..LINE_CLOCKS {
            let mut uo = if o < 640 && line < 480 {
                pins_of(colour(o, line))
            } else {
                pins_of(0)
            };
            if (HSYNC_OFFSET..HSYNC_OFFSET + H_SYNC).contains(&o) {
                uo &= !0x80;
            }
            if (490..492).contains(&line) {
                uo &= !0x08;
            }
            pins.push(uo);
        }
    }
    pins
}

/// A frame whose colour is a pattern that depends on both coordinates and uses every colour
/// bit, so that a wrong pin order cannot hide.
fn pattern(x: usize, y: usize) -> u8 {
    ((x * 7 + y * 3) ^ (x >> 2)) as u8 & 63
}

#[test]
fn a_synthetic_frame_is_recovered_exactly() {
    let pins = synthetic(0, pattern);
    assert_eq!(pins.len(), FRAME_CLOCKS);
    let frame = recover_frame(&pins).unwrap();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            assert_eq!(frame.at(x, y), pattern(x, y), "x {x} y {y}");
        }
    }
}

#[test]
fn a_frame_after_a_pre_roll_is_found_at_its_own_start() {
    // A seeked capture starts 30 clocks before line 0: the frame starts at sample 30.
    let pins = synthetic(30, pattern);
    assert_eq!(find_frame_start(&pins), Ok(30));
    let frame = recover_frame(&pins).unwrap();
    assert_eq!(frame.at(639, 479), pattern(639, 479));
}

/// A seeked capture must put line 0 exactly 30 clocks in: 29 or 31 is an error, not a picture.
#[test]
fn a_seeked_capture_with_a_shifted_line_zero_is_refused() {
    assert!(recover_seeked(&synthetic(30, pattern)).is_ok());
    for prefix in [29, 31, 0] {
        let pins = synthetic(prefix, pattern);
        assert!(
            matches!(
                recover_seeked(&pins),
                Err(RenderError::SeekAlignment { found }) if found == prefix
            ),
            "prefix {prefix}"
        );
    }
    // A recovery error still surfaces as itself.
    assert!(matches!(
        recover_seeked(&[0x88; 10]),
        Err(RenderError::Recover(RecoverError::NoVsync))
    ));
}

#[test]
fn the_sync_predicates_read_the_active_low_pins() {
    assert!(hsync_low(0x00));
    assert!(!hsync_low(0x80));
    assert!(vsync_low(0x00));
    assert!(!vsync_low(0x08));
    assert!(hsync_low(0x08), "vsync bit does not move hsync");
}

#[test]
fn no_vsync_pulse_is_refused() {
    let pins = vec![0x88u8; FRAME_CLOCKS];
    assert_eq!(find_frame_start(&pins), Err(RecoverError::NoVsync));
    assert_eq!(recover_frame(&pins), Err(RecoverError::NoVsync));
}

#[test]
fn a_vsync_pulse_that_is_not_two_lines_is_refused() {
    let mut pins = synthetic(0, pattern);
    // Make the pulse three lines long.
    let start = 490 * LINE_CLOCKS;
    for p in &mut pins[start + 2 * LINE_CLOCKS..start + 3 * LINE_CLOCKS] {
        *p &= !0x08;
    }
    assert_eq!(
        find_frame_start(&pins),
        Err(RecoverError::VsyncWidth {
            clocks: 3 * LINE_CLOCKS
        })
    );
}

#[test]
fn a_vsync_pulse_too_early_leaves_no_frame_before_it() {
    // A pulse at sample 100 cannot be line 490 of a frame that starts at sample 0.
    let mut pins = vec![0x88u8; 100 + 2 * LINE_CLOCKS + 50];
    for p in &mut pins[100..100 + 2 * LINE_CLOCKS] {
        *p &= !0x08;
    }
    assert_eq!(
        find_frame_start(&pins),
        Err(RecoverError::NoFrameStart { vsync_at: 100 })
    );
}

#[test]
fn a_truncated_capture_is_refused_with_the_clocks_needed() {
    let pins = synthetic(0, pattern);
    let cut = &pins[..pins.len() - 5];
    assert_eq!(
        recover_frame(cut),
        Err(RecoverError::Short {
            need: FRAME_CLOCKS,
            have: FRAME_CLOCKS - 5
        })
    );
    let mut out = Vec::new();
    assert_eq!(
        recover_line(&pins[..100], 0, 0, &mut out),
        Err(RecoverError::Short {
            need: LINE_CLOCKS,
            have: 100
        })
    );
}

#[test]
fn a_hsync_pulse_one_clock_late_is_refused_at_its_line() {
    // Shift the pulse of line 5 by one clock: the first low clock is then at offset 657.
    let mut pins = synthetic(0, pattern);
    let line = 5 * LINE_CLOCKS;
    pins[line + HSYNC_OFFSET] |= 0x80;
    pins[line + HSYNC_OFFSET + 1] &= !0x80;
    assert_eq!(
        recover_frame(&pins),
        Err(RecoverError::HsyncOffset {
            line_start: line,
            found: Some(HSYNC_OFFSET + 1)
        })
    );
}

#[test]
fn a_line_with_no_hsync_pulse_is_refused() {
    let mut pins = synthetic(0, pattern);
    let line = 7 * LINE_CLOCKS;
    for p in &mut pins[line..line + LINE_CLOCKS] {
        *p |= 0x80;
    }
    assert_eq!(
        recover_frame(&pins),
        Err(RecoverError::HsyncOffset {
            line_start: line,
            found: None
        })
    );
}

#[test]
fn a_hsync_pulse_of_the_wrong_width_is_refused() {
    let mut pins = synthetic(0, pattern);
    let line = 9 * LINE_CLOCKS;
    // The last clock of the pulse goes high: 95 clocks of pulse.
    pins[line + HSYNC_OFFSET + H_SYNC - 1] |= 0x80;
    assert_eq!(
        recover_frame(&pins),
        Err(RecoverError::HsyncWidth {
            line_start: line,
            width: H_SYNC - 1
        })
    );
}

#[test]
fn colour_in_the_blanking_is_refused_at_its_clock() {
    let mut pins = synthetic(0, pattern);
    let line = 3 * LINE_CLOCKS;
    // Clock 770 is in the back porch, after the pulse, so the pulse is still 96 clocks wide.
    pins[line + 770] = pins_of(9);
    assert_eq!(
        recover_frame(&pins),
        Err(RecoverError::BlankingColour {
            line_start: line,
            offset: 770
        })
    );
}

// ---- the vertical blanking and the whole of every line are examined -------------------------
//
// Each test plants one fault where the old sweep of the 480 visible lines did not look, and
// checks that the recovery names it.

/// Colour pins high in the vertical blanking (line 500) are refused at that line.
#[test]
fn colour_in_the_vertical_blanking_is_refused() {
    let mut pins = synthetic(0, pattern);
    let line = 500 * LINE_CLOCKS;
    pins[line + 100] = pins_of(21);
    assert_eq!(
        recover_frame(&pins),
        Err(RecoverError::BlankingColour {
            line_start: line,
            offset: 100
        })
    );
}

/// Hsync missing on the lines `480..525` is refused at line 480 (the first line without it).
#[test]
fn hsync_missing_in_the_vertical_blanking_is_refused() {
    let mut pins = synthetic(0, pattern);
    for p in &mut pins[480 * LINE_CLOCKS..525 * LINE_CLOCKS] {
        *p |= 0x80;
    }
    assert_eq!(
        recover_frame(&pins),
        Err(RecoverError::HsyncOffset {
            line_start: 480 * LINE_CLOCKS,
            found: None
        })
    );
}

/// An extra two-clock hsync glitch at offset 780 of every visible line is refused at line 0.
#[test]
fn an_extra_hsync_glitch_is_refused() {
    let mut pins = synthetic(0, pattern);
    for line in 0..480 {
        for o in [780, 781] {
            pins[line * LINE_CLOCKS + o] &= !0x80;
        }
    }
    assert_eq!(
        recover_frame(&pins),
        Err(RecoverError::HsyncGlitch {
            line_start: 0,
            offset: 780
        })
    );
}

/// A second two-line vsync pulse at line 510 is refused at its first clock.
#[test]
fn a_second_vsync_pulse_is_refused() {
    let mut pins = synthetic(0, pattern);
    for p in &mut pins[510 * LINE_CLOCKS..512 * LINE_CLOCKS] {
        *p &= !0x08;
    }
    assert_eq!(
        recover_frame(&pins),
        Err(RecoverError::VsyncMisplaced {
            line_start: 510 * LINE_CLOCKS,
            line: 510,
            offset: 0,
            low: true
        })
    );
}

/// A single stray vsync clock inside a visible line is refused too (the pulse that
/// `find_frame_start` uses is the first one, so the stray one is placed after it).
#[test]
fn a_one_clock_vsync_glitch_is_refused() {
    let mut pins = synthetic(0, pattern);
    pins[520 * LINE_CLOCKS + 3] &= !0x08;
    assert_eq!(
        recover_frame(&pins),
        Err(RecoverError::VsyncMisplaced {
            line_start: 520 * LINE_CLOCKS,
            line: 520,
            offset: 3,
            low: true
        })
    );
}

/// Every error prints the number that makes it a fault, so a log line names the clock.
#[test]
fn every_error_message_names_its_numbers() {
    let cases = [
        (RecoverError::NoVsync, "no vsync"),
        (RecoverError::VsyncWidth { clocks: 123 }, "123"),
        (RecoverError::NoFrameStart { vsync_at: 77 }, "77"),
        (RecoverError::Short { need: 9, have: 4 }, "4 samples"),
        (
            RecoverError::HsyncOffset {
                line_start: 800,
                found: Some(3),
            },
            "800",
        ),
        (
            RecoverError::HsyncWidth {
                line_start: 1600,
                width: 95,
            },
            "95",
        ),
        (
            RecoverError::BlankingColour {
                line_start: 0,
                offset: 650,
            },
            "650",
        ),
        (
            RecoverError::HsyncGlitch {
                line_start: 0,
                offset: 780,
            },
            "780",
        ),
        (
            RecoverError::VsyncMisplaced {
                line_start: 0,
                line: 510,
                offset: 0,
                low: true,
            },
            "line 510",
        ),
        (
            RecoverError::VsyncMisplaced {
                line_start: 0,
                line: 490,
                offset: 5,
                low: false,
            },
            "high at offset 5",
        ),
    ];
    for (err, needle) in cases {
        let text = err.to_string();
        assert!(text.contains(needle), "{text:?} should contain {needle:?}");
    }
}

/// A fault in the colour pin order, injected into the pins, changes the recovered picture: the
/// recovery does not normalise it away. (The same error is what the golden check would catch.)
#[test]
fn a_swapped_colour_pin_is_seen_by_the_recovery() {
    let mut pins = synthetic(0, pattern);
    for p in pins.iter_mut() {
        // Swap the R1 and G1 pins (bits 0 and 1).
        let (a, b) = (*p & 1, (*p >> 1) & 1);
        *p = (*p & !3) | (a << 1) | b;
    }
    let frame = recover_frame(&pins).unwrap();
    let truth: Vec<u8> = (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| pattern(x, y)))
        .collect();
    assert_ne!(frame.colours, truth, "the swap changes some pixels");
    // The swap is exactly the relabelling of two pins: applying it again gives the truth back.
    // Bits 3 and 5 of the colour (G1 and R1) trade places, and every other bit stays.
    let swap = |c: u8| (c & !0b10_1000) | (((c >> 3) & 1) << 5) | (((c >> 5) & 1) << 3);
    let unswapped: Vec<u8> = frame.colours.iter().map(|&c| swap(c)).collect();
    assert_eq!(unswapped, truth);
}
