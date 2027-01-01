# ingotg1-render

The frame renderer of **Ingot-G1**, the four-lane beam-racing GPU of
[`GPU00-ingot-g1.md`](../../../specs/GPU00-ingot-g1.md) (slice **G1-11**, epic #21023). It runs
the whole chip netlist, [`ingotg1-netlist`](../ingotg1-netlist)'s `build_top(4, 8)` through its
`TopGpu` harness, for one 640x480 VGA frame. It then **recovers the picture from the pins**, the
way a monitor would see it, compares that picture with the closed-form golden colours of
[`ingotg1-isa`](../ingotg1-isa), and writes it as a PPM file. It can also write a VCD waveform of
one group and of the hsync pulse, through [`vcd-writer`](../vcd-writer).

```text
   frame number n
        |
        v
   chip::render --> TopGpu (netlist simulator)   n = 0: reset     n >= 1: seek to the pre-roll
        |                 |
        |                 v   uo_out sampled on every clock (420,000 or 420,030 clocks)
        v
   recover::recover_frame   vsync, then every clock of all 525 lines (sync, blanking, active window)
        |
        +--> reference::compare   pixel by pixel with ingotg1_isa::reference::closed_form
        +--> ppm::encode          P6 file, 8-bit channels = level x 85
        +--> vcd::group_trace     group 20 and the hsync pulse of line 0
```

It is a library (the pure parts: timing, colour, recovery, PPM, the comparison, and the VCD text)
and one binary, `ingotg1-render`, the only code in the crate that writes a file.

## Usage

```bash
cargo run --release -p ingotg1-render -- --shader S3 --frame 1 --out frame.ppm --check
cargo run --release -p ingotg1-render -- --shader T2 --frame 0 --out first.ppm --vcd group.vcd
```

| option | meaning |
|---|---|
| `--shader NAME` | one of `S1`..`S6`, `T1`, `T2` (spec 8), run on the chip |
| `--frame N` | default `0`. `0` is the first frame after reset, with the start-up exception. `N >= 1` is reached by seek and shows the frame counter `N mod 256` (so `256` shows `0`, the wrap) |
| `--out FILE` | the PPM (P6) file to write; required |
| `--vcd FILE` | optionally, the VCD of group 20 and the hsync pulse of line 0 of the same frame as `--frame` (for `--frame 0`, traced from reset like the PPM, so the waveform shows the start-up exception; for `N >= 1`, from the seek point). Must not be the same path as `--out` |
| `--check` | compare with the closed form, print the counts, and exit `1` on any mismatch |

Exit codes: `0` success, `1` a `--check` mismatch (the files are still written), `2` a usage or
I/O error. A missing output directory, an output path that is a directory or ends in a separator,
the same path for `--out` and `--vcd`, or an argument that is not UTF-8 is refused before the
render starts. Each file is written to a temporary file in its own directory (`.NAME.tmpN`)
and renamed over the final path, so overwriting an existing output works, and a symlink planted at
the final path is replaced and not followed. The rename gives the output the default file mode,
not that of the file it replaces.

## The timing, and where each pixel comes from

The chip has one clock, the pixel clock (spec 4.1). One line is 800 clocks, one frame 525 lines,
so 420,000 clocks. The renderer reads the **pins** only:

| what | where in the clock | how the renderer checks it |
|---|---|---|
| vsync pulse | lines 490 and 491, 1,600 clocks | the first `vsync_n` low must run 1,600 clocks; on every other clock of all 525 lines `vsync_n` must be high (`VsyncMisplaced`) |
| line 0 of the frame | 490 x 800 clocks before the vsync pulse | `find_frame_start` |
| hsync pulse | offsets 656..752 of **every one of the 525 lines** | the first `hsync_n` low is at 656 and runs 96 clocks; any other low clock is `HsyncGlitch` |
| active pixel `p` | offset `p` (0..640) of lines 0..480 | the colour pins at that clock |
| blanking | offsets 640..800 of every line, and all of lines 480..525 | the colour pins are 0 on every such clock (`BlankingColour`) |

So the sync checks and "blanking must be black" cover every clock of the 525 x 800 frame, not
only the visible lines. The planted-fault tests (`tests/test_recover.rs`, and
`full_frame_planted_faults_on_the_real_pins_are_refused` on the real chip's pins) plant colour on
line 500, hsync removed on lines 480..525, a two-clock hsync glitch at offset 780, and a second
vsync pulse at line 510; each is refused by name.

Every pin is a registered output, so the colour and the sync pins share the same one-clock delay
and their relative timing is the canonical VGA timing.

### Reaching a frame

Frame 0 is the natural run from reset (`TopGpu::release`, then 420,000 clocks). Frame `n >= 1`
uses `TopGpu::seek` to write the counters to the pre-roll: `h = 770`, `v = 524`, and the frame
counter to `(n - 1) mod 256`. The counter ticks at `(783, 524)`, so the frame after the seek point
shows `n mod 256`, and the 30 clocks before line 0 compute group 0 of that line. `seek` is a test
shortcut of the harness; the crate's
`full_frame_seek_matches_the_natural_run` test checks it against the natural run.

## The colour mapping

Six colour bits `C = RRGGBB` (0..63) travel on the Tiny VGA pins in a fixed interleaved order,
with the two sync pins between them (spec 5):

| `uo_out` bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|
| pin | R1 | G1 | B1 | vsync_n | R0 | G0 | B0 | hsync_n |
| colour bit | c5 | c3 | c1 | | c4 | c2 | c0 | |

Each two-bit channel level `k` becomes `k x 85` (`0, 85, 170, 255`). A colour is then
`(C >> 4, (C >> 2) & 3, C & 3)` in levels, the same mapping the closed form uses, so a pixel means
the same thing in the PPM, in the comparison and in the reference. The order is the netlist's own
`UO_COLOUR_BIT`, not a copy.

## Pixel-exact acceptance

The reference image of frame `f` is `closed_form(g, x, y, f)` with `x = column >> 2` and
`y = row >> 1`, for each golden `g`. The comparison counts every one of the 640 x 480 pixels.
The only exclusion is the start-up exception of spec 4.6: for frame 0 from reset, the 32 colour
clocks at the start of line 0 are excluded and counted, and sync is never excluded.

The acceptance runs the real netlist, with the eight shaders in eight simulator lanes of one run:

| frames | how reached | test |
|---|---|---|
| 0, 1 | one natural run from reset | `full_frame_natural_run_frames_0_and_1_match_the_closed_form` |
| 1 (by seek) | the seek shortcut | `full_frame_seek_matches_the_natural_run`, identical to the natural frame 1 |
| 255, 256 (`f = 0`) | seek; `256` tests the wrap from 255 | `full_frame_seeked_frames_255_and_256_match_the_closed_form` |
| 1, a `y >> 2` scratch shader | seek | `full_frame_the_high_bits_of_y_reach_the_pins`: no golden observes bits 6 and 7 of `y` (`y` goes to 239), so this shader (`RDS r0,Y ; SHR ; SHR ; OUT ; END`) shows them on the pins |

The CLI is also run end to end on disk (`full_frame_cli_writes_checked_ppm_and_vcd_files`).

Line-level tests in `tests/test_chip.rs` run in the debug profile too: the goldens on seeked lines
(0, 1, 3, 100, 240, 478, 479), the start-up exception, the frame-counter wrap, and a one-byte
change of a shader that the comparison must see, and sample rows (126..479) of the `y >> 2`
scratch shader that show bits 6 and 7 of `y`. A seeked capture must put line 0 exactly 30 clocks
after the seek point (`RenderError::SeekAlignment` otherwise).

## Evidence words

`tested` is the word for every check here. The frames listed above are run on the simulator and
compared pixel by pixel; the pin recovery is checked on synthetic streams with known answers,
and each timing error has a test that breaks it. Nothing is `exhaustive` or `checked` in the
spec's sense, and nothing here claims the chip is correct for frames or inputs not listed.

## Layout

| file | what it holds |
|---|---|
| `src/timing.rs` | the VGA clocks, the start-up exception count, the seek point |
| `src/colour.rs` | the pin order and the channel levels |
| `src/recover.rs` | `Frame`, `find_frame_start`, `recover_line` (all 800 clocks of one line), `recover_frame` (all 525 lines) and the `RecoverError` faults |
| `src/chip.rs` | `chip`, `gpu`, `capture`, `seek_before_frame`, `render`, `render_consecutive`, the register reads |
| `src/reference.rs` | `expected` (the closed form per frame), `compare` |
| `src/ppm.rs` | the P6 encoder and decoder |
| `src/vcd.rs` | `group_trace`: the VCD of the two windows |
| `src/cli.rs` | the command line (`run`), the only writer of files |
| `src/capabilities.rs` | generated from `required_capabilities.json`; do not edit |
| `src/main.rs` | the binary: a call to `cli::run` |
| `tests/test_recover.rs` | pin recovery on synthetic streams, with one fault per check |
| `tests/test_chip.rs` | the real chip, line by line, in debug |
| `tests/test_frames.rs` | whole frames (`#[ignore]`, `full_frame_*`, run in release by BUILD) |
| `tests/test_vcd.rs`, `tests/test_cli.rs` | the waveform and the file handling |

## Capabilities

`required_capabilities.json` declares five effects, all from the binary and its command line:
`fs:write` (the two output paths given on the command line, written through a temporary file and a rename; the target is `*` because the caller chooses the paths, and the declaration does **not** confine writes to a directory: the confinement is the code's, not the declaration's), `fs:list` (the
existence check of each output directory, and the resolution of the two output directories to
refuse one file named twice), `env:read` (the arguments), `stdout:write` (and stderr)
and `proc:signal` (the exit status; the analyzer's catalogue has no `exit` action, and it classifies `std::process::exit` as `proc:signal`). The library part is pure. The committed
`effect_certificate.json` is re-verified by BUILD. The label in that certificate is the analyzer's
own schema word; this crate claims only what its tests check.

## Build

BUILD runs `fmt`, `clippy -D warnings`, `doc -D warnings`, the debug tests, every `#[ignore]`d whole-frame
test in release (`cargo test --release -- --ignored`), the capability analyzer,
and the coverage gate (95% of `src/`, measured in release with `--include-ignored`). BUILD_windows
runs the same checks without the coverage gate.

## Status and the spec

Implemented: G1-11, as the spec's section 10 describes it. Divergences from the spec text, recorded
in the commit that changes it:

* The spec's section 9 places the renderer under `code/programs/rust/`. It lives in
  `code/packages/rust/` as a library with a binary, so that it is a workspace member next to its
  netlist and ISA crates.
* The spec's section 9 first said the capability declaration limits the program to writing under
  its output directory. It does not: `fs:write "*"` does not confine writes (see Capabilities).
* The spec's section 9 describes frames by driving the netlist from reset. Frames `n >= 1` here
  use `TopGpu::seek` to reach the frame, checked against the natural run on the same chip.
