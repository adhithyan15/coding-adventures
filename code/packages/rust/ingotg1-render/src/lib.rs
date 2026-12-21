//! # ingotg1-render: the Ingot-G1 frame renderer (GPU00 slice G1-11)
//!
//! This crate runs the whole Ingot-G1 chip, the netlist of
//! [`ingotg1_netlist::build_top`], for one 640x480 VGA frame, and recovers the picture from the
//! **pins**, the way a monitor would see it. It then checks that picture against the closed-form
//! golden colours of spec section 8, pixel by pixel, and writes it as a PPM file. It can also
//! write a VCD waveform of one group and of the hsync pulse.
//!
//! ```text
//!   frame number n
//!        |
//!        v
//!   chip::render --> TopGpu (netlist simulator)   reset (n = 0) or seek to the pre-roll (n >= 1)
//!        |                 |
//!        |                 v  420,030 clocks: uo_out sampled every clock          (chip)
//!        v
//!   recover::recover_frame: vsync, then each hsync at its porch offset, then the active window
//!        |                                                                        (recover)
//!        +--> reference::compare with ingotg1_isa::reference::closed_form         (reference)
//!        +--> ppm::encode  (P6 file)                                              (ppm)
//!        +--> vcd::group_trace  (waveform of group 20 and of the hsync pulse)     (vcd)
//! ```
//!
//! ## Module map
//!
//! | module | what it holds |
//! |---|---|
//! | [`timing`] | the VGA clocks of one frame (spec 4.1), the start-up exception (4.6), the seek point |
//! | [`colour`] | the Tiny VGA pin order and the 8-bit channels (`level x 85`) |
//! | [`recover`] | the pin-to-image recovery, the `Frame` type, and each error it can report |
//! | [`chip`] | building the chip, capturing its pins, and the two ways to reach a frame |
//! | [mod@reference] | the reference image (the closed form) and the pixel-exact comparison |
//! | [`ppm`] | the P6 picture file, written and read |
//! | [`vcd`] | the VCD waveform of one group and of the hsync pulse |
//! | [`cli`] | the command line, the only writer of files (see `required_capabilities.json`) |
//!
//! ## Evidence
//!
//! The words are the evidence words of spec section 7 (`tested < bounded < exhaustive <
//! checked`). The pixel-exact comparison runs the **real netlist** on the listed frames for each
//! golden shader, so it is **tested** on those frames and on no others. The recovery and the
//! colour mapping have their own **tests** on synthetic pin streams with known answers, and each
//! timing check has a test that feeds it a pin stream that breaks it. Nothing here claims that
//! the chip is correct for every frame or every input.
//!
//! ## Honest scope
//!
//! * The reference colours are the closed forms of `ingotg1_isa::reference` (hand-written
//!   integer code), so the comparison is with an oracle that is independent of the netlist.
//! * Frames `n >= 1` are reached with `TopGpu::seek`, a test shortcut of the netlist harness.
//!   The `full_frame_seek_matches_the_natural_run` test checks that a seeked frame is identical
//!   to the same frame of a natural run from reset.
//! * The start-up exception (spec 4.6) is excluded from frame 0 only, and only its 32 colour
//!   clocks; sync is always compared.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json` (see that file:
/// the binary's five declared effects). Needed by the effect certificate. Its fields are the
/// witness tokens the certificate names; nothing reads them, by design, so the lint is allowed here.
// `rustfmt::skip` stays: the capability generator emits a trailing blank line, rustfmt would
// remove it, and this file is under the effect certificate's digest, so a formatted copy would
// no longer match what `--emit-cert` and `--verify-cert` read. (Follow-up: make the generator's
// output rustfmt-clean, then drop the attribute.)
#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;
pub mod chip;
pub mod cli;
pub mod colour;
pub mod ppm;
pub mod recover;
pub mod reference;
pub mod timing;
pub mod vcd;
