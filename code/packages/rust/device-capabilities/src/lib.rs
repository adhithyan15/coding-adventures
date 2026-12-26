//! What a client device can do, as plain data a caller can query.
//!
//! A host (phone, tablet, desktop, browser) gathers facts with whatever
//! platform API it has and fills in one [`DeviceFacts`]. Code above this crate
//! asks questions of that value and never digs into the operating system:
//!
//! ```text
//!   cameras, USB, Bluetooth ─┐
//!   authenticator, network  ─┼─► DeviceFacts ─► grade() / best_camera()
//!   form factor             ─┘
//! ```
//!
//! This crate reports typed facts only. Deciding what to offer a person, and
//! wording it, belongs to the caller. Nothing here does I/O.
//!
//! # Grading a camera
//!
//! Focus distance is given in *diopters*, one divided by the distance in
//! metres. 10 diopters is 10 cm; 2 diopters is 50 cm; so **a bigger number
//! means the camera can focus closer**. 0 means the lens does not move.
//!
//! | grade   | looks like                                   | can read a small code? |
//! |---------|----------------------------------------------|------------------------|
//! | broken  | NaN, negative or huge distance, 0-pixel size | treated as no camera   |
//! | fixed   | no autofocus, or under 5 diopters (20 cm+)   | no                     |
//! | unknown | the host could not tell                      | maybe                  |
//! | sharp   | autofocus and at least 5 diopters            | yes                    |
//!
//! The order of that table matters: a doubt never becomes a yes.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

use alloc::vec::Vec;

/// The least close-focus power that can read a small printed code.
pub const MIN_CLOSE_FOCUS_DIOPTERS: f32 = 5.0;

/// Anything above this (1 mm) is not a real lens, so the fact is nonsense.
pub const MAX_PLAUSIBLE_DIOPTERS: f32 = 1000.0;

/// Which way a camera points. The order here is the order of preference.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Facing {
    Rear,
    External,
    Front,
    #[default]
    Unknown,
}

/// What a host learned about one camera. `None` means "could not tell",
/// which is different from "no".
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Camera {
    pub facing: Facing,
    pub has_autofocus: Option<bool>,
    /// Closest focus in diopters; `Some(0.0)` is a fixed lens.
    pub min_focus_diopters: Option<f32>,
    /// Width and height of the frames the code reader gets.
    pub analysis_resolution: Option<(u32, u32)>,
    pub torch: bool,
}

/// Is a piece of hardware there?
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Presence {
    Present,
    Absent,
    /// The host has no way to ask (a browser and Bluetooth, say).
    #[default]
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FormFactor {
    #[default]
    Phone,
    Tablet,
    Desktop,
}

/// Everything a host gathers. The default claims no hardware and no network.
/// `form_factor` has no "unknown" and reads [`FormFactor::Phone`] until a
/// host says otherwise.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct DeviceFacts {
    pub cameras: Vec<Camera>,
    pub usb_host: Presence,
    pub bluetooth_le: Presence,
    /// A fingerprint, face or passkey check built into the device.
    pub platform_authenticator: bool,
    pub form_factor: FormFactor,
    pub network_reachable: bool,
}

/// How well a camera can read a small code. Lower is better.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Grade {
    Sharp,
    Unknown,
    Fixed,
}

/// `None` for a camera whose facts are nonsense: it is not counted at all.
pub fn grade(camera: &Camera) -> Option<Grade> {
    if matches!(camera.analysis_resolution, Some((0, _) | (_, 0))) {
        return None;
    }
    let close_enough = match camera.min_focus_diopters {
        // NaN is in no range, so it lands here with negatives and infinity.
        Some(d) if !(0.0..=MAX_PLAUSIBLE_DIOPTERS).contains(&d) => return None,
        Some(d) => Some(d >= MIN_CLOSE_FOCUS_DIOPTERS),
        None => None,
    };
    Some(match (camera.has_autofocus, close_enough) {
        (Some(false), _) | (_, Some(false)) => Grade::Fixed,
        (Some(true), Some(true)) => Grade::Sharp,
        _ => Grade::Unknown,
    })
}

/// The camera to use: best grade, then facing, then most pixels, then torch.
/// Returns its place in the list, so a host can open that very camera.
pub fn best_camera(cameras: &[Camera]) -> Option<(usize, Grade)> {
    cameras
        .iter()
        .enumerate()
        .filter_map(|(at, c)| grade(c).map(|g| (at, g, c)))
        // `min_by_key` keeps the first of equals.
        .min_by_key(|&(_, g, c)| {
            let pixels = c
                .analysis_resolution
                .map_or(0, |(w, h)| u64::from(w) * u64::from(h));
            (g, c.facing, u64::MAX - pixels, !c.torch)
        })
        .map(|(at, g, _)| (at, g))
}
