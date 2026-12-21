//! The VCD of one group and of the hsync pulse, from the real chip (debug-fast: about 700
//! clocks). The file is checked for its declared signals, its time base, and the timestamps of
//! its two windows.

use ingotg1_isa::reference::Golden;
use ingotg1_render::chip::{chip, gpu};
use ingotg1_render::timing::SEEK_LEAD;
use ingotg1_render::vcd::{group_trace, GROUP_WINDOW_START, HSYNC_WINDOW_START, WINDOW_CLOCKS};

#[test]
fn the_group_trace_declares_its_signals_and_covers_both_windows() {
    let netlist = chip().unwrap();
    let rom = Golden::S3.image().rom_image();
    let mut harness = gpu(&netlist, &[rom]).unwrap();
    let text = group_trace(&mut harness, 0, &rom, 5, false).unwrap();

    assert!(text.contains("$timescale 1 ns $end"));
    assert!(text.contains("$scope module ingotg1_top $end"));
    for (name, width) in [
        ("uo_out", 8),
        ("hsync_n", 1),
        ("vsync_n", 1),
        ("colour", 6),
        ("uio_out", 8),
        ("rom_byte", 8),
        ("h", 10),
        ("v", 10),
        ("t", 4),
        ("f", 8),
    ] {
        let decl = format!(" {name} [{}:0] $end", width - 1);
        let single = format!(" {name} $end");
        assert!(
            text.contains(&decl) || (width == 1 && text.contains(&single)),
            "declares {name} of width {width}"
        );
    }
    assert!(text.contains("$enddefinitions"));

    // The first change of the group window is at its first clock: 40 ns per clock.
    let first_group_clock = SEEK_LEAD + GROUP_WINDOW_START;
    assert!(text.contains(&format!("#{}\n", 40 * first_group_clock)));
    // The hsync pulse starts at offset 656 of line 0: its window holds the falling edge.
    let hsync_fall = SEEK_LEAD + 656;
    assert!(text.contains(&format!("#{}\n", 40 * hsync_fall)));
    // Nothing is written after the last window.
    let last = SEEK_LEAD + HSYNC_WINDOW_START + WINDOW_CLOCKS - 1;
    let max_time: u64 = text
        .lines()
        .filter_map(|l| l.strip_prefix('#')?.parse().ok())
        .max()
        .unwrap();
    assert!(max_time <= 40 * last as u64, "max time {max_time}");
}

/// With `from_reset` (what `--vcd` does for `--frame 0`) the trace is the natural first frame:
/// timestamps count from the first clock after reset, so line 0 starts at clock 0, and the hsync
/// falling edge of line 0 is at clock 656.
#[test]
fn the_trace_from_reset_starts_line_zero_at_clock_zero() {
    let netlist = chip().unwrap();
    let rom = Golden::S3.image().rom_image();
    let mut harness = gpu(&netlist, &[rom]).unwrap();
    let text = group_trace(&mut harness, 0, &rom, 0, true).unwrap();
    assert!(text.contains(&format!("#{}\n", 40 * GROUP_WINDOW_START)));
    assert!(text.contains(&format!("#{}\n", 40 * 656)));
    let min_time: u64 = text
        .lines()
        .filter_map(|l| l.strip_prefix('#')?.parse().ok())
        .filter(|&t| t > 0)
        .min()
        .unwrap();
    assert_eq!(min_time, 40 * GROUP_WINDOW_START as u64);
    // Reusing a dirty harness gives the same text: the trace resets the chip itself.
    let again = group_trace(&mut harness, 0, &rom, 0, true).unwrap();
    assert_eq!(text, again);
}
