//! A push button that bounces.
//!
//! A button is two pieces of metal. When they meet they bounce for a moment,
//! so the pin flickers before it settles. And when they are apart the pin is
//! connected to *nothing*: without a pull resistor it floats and reads noise.
//!
//! ```text
//!  wired to ground, pull-up:     released = High, pressed = Low
//!  wired to supply, pull-down:   released = Low,  pressed = High
//! ```
//!
//! The contacts are a pure function of time and seed, so polling twice at the
//! same instant gives the same answer and a test can be replayed.

use crate::signal::noise;

/// The most presses one button can be given.
pub const MAX_PRESSES: usize = 16;
/// How long one bounce flicker lasts.
const FLICKER_US: u64 = 50;

/// The scripted or seeded presses of one button.
#[derive(Debug, Clone, Copy)]
pub struct Button {
    seed: u64,
    /// Which side the other contact is wired to.
    pub(crate) to_ground: bool,
    bounce_us: u64,
    /// `(start, end)` of each press.
    presses: [(u64, u64); MAX_PRESSES],
    count: usize,
}

impl Button {
    /// A never-pressed button wired between the pin and ground.
    pub const fn to_ground(seed: u64) -> Self {
        Self {
            seed,
            to_ground: true,
            bounce_us: 0,
            presses: [(0, 0); MAX_PRESSES],
            count: 0,
        }
    }

    /// A never-pressed button wired between the pin and the supply.
    pub const fn to_supply(seed: u64) -> Self {
        let mut button = Self::to_ground(seed);
        button.to_ground = false;
        button
    }

    /// Bounce for this long after every press and release.
    pub const fn with_bounce_us(mut self, bounce_us: u64) -> Self {
        self.bounce_us = bounce_us;
        self
    }

    /// Press at `at_us` for `for_us`.
    ///
    /// # Panics
    ///
    /// With more than [`MAX_PRESSES`] presses.
    pub fn press(mut self, at_us: u64, for_us: u64) -> Self {
        assert!(self.count < MAX_PRESSES, "too many presses");
        self.presses[self.count] = (at_us, at_us.saturating_add(for_us));
        self.count += 1;
        self
    }

    /// Add `n` presses drawn from the seed: one in each window of `period_us`,
    /// held for a tenth to a third of the window. Times saturate at
    /// `u64::MAX` rather than wrapping.
    ///
    /// # Panics
    ///
    /// If this would give the button more than [`MAX_PRESSES`] presses.
    pub fn seeded_presses(mut self, n: usize, period_us: u64) -> Self {
        let period = period_us.max(10);
        for i in 0..n {
            let index = i as u64;
            let held =
                period / 10 + noise(self.seed, 1, index) % (period.saturating_mul(7) / 30).max(1);
            let start = index
                .saturating_mul(period)
                .saturating_add(noise(self.seed, 2, index) % (period - held));
            self = self.press(start, held);
        }
        self
    }

    /// The times of the presses, for a test to compare against.
    pub fn presses(&self) -> &[(u64, u64)] {
        &self.presses[..self.count]
    }

    /// Is the finger down (ignoring bounce)?
    pub fn is_pressed(&self, now_us: u64) -> bool {
        self.presses()
            .iter()
            .any(|&(start, end)| (start..end).contains(&now_us))
    }

    /// Are the metal contacts touching (including bounce)?
    pub fn contacts_closed(&self, now_us: u64) -> bool {
        for &(start, end) in self.presses() {
            for edge in [start, end] {
                if now_us >= edge && now_us - edge < self.bounce_us {
                    let flicker = (now_us - edge) / FLICKER_US;
                    return noise(self.seed, 3 ^ edge, flicker) & 1 == 1;
                }
            }
        }
        self.is_pressed(now_us)
    }
}
