# Changelog

## Unreleased

### Added

- New crate `ingotg1-render` (Ingot-G1 slice **G1-11**, `code/specs/GPU00-ingot-g1.md` section 10):
  the frame renderer. It runs `ingotg1-netlist`'s `build_top(4, 8)` through `TopGpu` for one
  640x480 VGA frame and recovers the picture from the `uo_out` pins alone.
- `timing`: the VESA 640x480 clocks (800 per line, 525 lines, 420,000 per frame), the vsync line
  490, the hsync offset 656, the start-up exception of 32 colour clocks (spec 4.6), and the seek
  point (`h = 770`, `v = 524`, 30 clocks of pre-roll).
- `colour`: the Tiny VGA pin order (taken from the netlist's `UO_COLOUR_BIT`) and the 8-bit
  channels (`level x 85`).
- `recover`: `find_frame_start` (the vsync pulse must be two lines), `recover_line` (the hsync
  pulse must be at offset 656 and 96 clocks wide; the blanking must be black), `recover_frame`,
  and `RecoverError` with one variant per fault, each naming its clock or line.
- `chip`: `chip`, `gpu`, `capture`, `capture_from_reset`, `seek_before_frame` (which releases the
  chip before it seeks: `TopGpu::new` leaves it in reset), `capture_seeked`, `render` (frame 0
  from reset; frame `n >= 1` by seek, showing `n mod 256`), `render_consecutive` (the natural run)
  and the flip-flop readers used by the waveform.
- `reference`: `expected` (the closed form of `ingotg1_isa::reference::closed_form` per frame, with
  `x = column >> 2`, `y = row >> 1`) and `compare`, a pixel-by-pixel comparison that counts checked,
  excluded (start-up only) and mismatched pixels.
- `ppm`: the P6 encoder and decoder, with the exact header `P6\n640 480\n255\n`.
- `vcd`: `group_trace`, a VCD (through `vcd-writer`) of group 20 (8 clocks before its slot 0, 12
  after) and of the hsync pulse of line 0 (12 clocks before, 8 after), with the colour, the ROM
  byte, `h`, `v`, `t` and `f`.
- `cli` and the binary `ingotg1-render`: `--shader`, `--frame`, `--out`, `--vcd`, `--check`. The
  exit codes are 0 (success), 1 (a `--check` mismatch) and 2 (a usage or I/O error). The output
  directories are checked before the render.
- Tests: `test_recover` (synthetic pin streams, one fault per check, and a swapped-pin fault),
  `test_chip` (the real chip, line by line, from reset and from the seek point, the start-up
  exception, the frame-counter wrap, and a one-byte change that must be seen), `test_vcd`,
  `test_cli`, and `test_frames` (whole frames, `#[ignore]`, run in release by BUILD: frames 0 and
  1 from one natural run, frame 1 by seek equal to the natural frame 1, frames 255 and 256, and
  the CLI end to end).
- `required_capabilities.json` (five declared effects, the output paths only for `fs:write`), the
  generated `capabilities.rs` and a committed `effect_certificate.json`; BUILD and BUILD_windows.
- README.md.

### Fixed

- `recover_frame` now walks all 525 lines of 800 clocks, not only the 480 visible lines: hsync
  must be low exactly on offsets 656..752 of every line (`HsyncOffset`, `HsyncWidth`, and the new
  `HsyncGlitch` for a stray low clock), vsync low exactly on lines 490..492 (`VsyncMisplaced`, new,
  in addition to the width of the first pulse), and the colour pins 0 on every clock outside the
  640 x 480 window (`BlankingColour`, now also for lines 480..525). `recover_line` takes the line
  index. Planted faults that used to pass (colour on line 500, hsync removed on lines 480..525, a
  hsync glitch at offset 780, a second vsync pulse at line 510) are now refused, in synthetic
  streams and on the real chip's pins.
- New test of the high bits of `y`: the scratch shader `RDS r0,Y ; SHR ; SHR ; OUT ; END` (`D1 C1
  C1 E0 FF`) shows `y >> 2`, checked on sample rows (`test_chip`) and on the whole frame
  (`full_frame_the_high_bits_of_y_reach_the_pins`), so bits 6 and 7 of `y` are observed.

- `ppm::decode` no longer computes `width * height * 3` unchecked: the product uses checked
  arithmetic and each side is capped at `MAX_SIDE` (65,535), so a hostile header such as
  `P6 18446744073709551615 18446744073709551615 255` is `PpmError::Header`, not a debug panic, and
  `P6 4294967296 4294967296 255` is no longer read as an empty image.

- `cli`: `--out` and `--vcd` naming the same path (also two spellings of one file, resolved before
  the render) is refused with exit code 2. Outputs are written through a temporary file in the
  same directory (`create_new`, so a planted name is skipped) and renamed over the final path, so
  a symlink planted at the final path is replaced and not followed; overwriting an existing output
  still works.
- `cli`: an output path that cannot name a file (an existing directory, a trailing separator,
  `..`, `.`) is refused with exit code 2 before the render. Before, it failed at the rename after
  the full render and left a hidden temporary file each time.
- The binary reads its arguments with `args_os`: an argument that is not UTF-8 is a usage error
  (exit 2), not a panic. A rewrite through the temporary file and rename leaves the output with
  the default file mode, not the old file's mode.
- `--vcd` with `--frame 0` now traces from reset, like the PPM's frame 0 (`group_trace` takes
  `from_reset`; before, it traced a seeked, pre-rolled frame 0). Its timestamps count from the
  first clock after reset.
- `chip::render` (seek path) checks that the recovered frame start equals `SEEK_LEAD` and returns
  `RenderError::SeekAlignment` otherwise (`chip::recover_seeked`).
- BUILD and BUILD_windows run every ignored test in release (`-- --ignored`, no name filter); the
  whole-frame suite also has `full_frame_planted_faults_on_the_real_pins_are_refused`.
- README, `required_capabilities.json` and GPU00 section 9 now say plainly that `fs:write "*"`
  does not confine writes (the spec's earlier "limits the program to writing under its output
  directory" was wrong). The `proc:signal` label for `process::exit` stays: the analyzer's own
  rule maps `std::process::exit` to it and its catalogue has no better label.

### Divergences from the spec

- The spec's section 9 names `code/programs/rust/ingotg1-render`. The crate is in
  `code/packages/rust/` (a library with a binary) so that it is a workspace member.
- Frames `n >= 1` are reached with `TopGpu::seek`, checked against a natural run from reset.
