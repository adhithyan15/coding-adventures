//! # Microtonal Ornament Curves: *Meend*, *Gamaka*, *Andolan*, *Kan-Swar* (`IND01`)
//!
//! Generates sample-accurate / tick-accurate continuous pitch-bend (in cents
//! relative to a base pitch) and expression curves (`CC74` slide/timbre and
//! channel pressure) with strict finite-float (`CWE-20`) and bounded-point
//! (`CWE-400`) guarantees.

use std::f64::consts::PI;

use crate::error::MusicTheoryError;

/// Maximum number of points generated in any ornament curve (`CWE-400`).
pub const MAX_CURVE_POINTS: usize = 65_536;

/// Maximum duration in seconds for a single ornament curve (`CWE-400`).
pub const MAX_ORNAMENT_DURATION_SECONDS: f64 = 60.0;

/// Maximum allowed pitch excursion in cents (`±4800` cents = `±4` octaves).
pub const MAX_ORNAMENT_CENTS: f64 = 4800.0;

/// Maximum modulation rate in Hertz for *Gamaka* and *Andolan*.
pub const MAX_MODULATION_RATE_HZ: f64 = 50.0;

/// A single continuous sample on an ornament pitch/expression trajectory.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurvePoint {
    /// Elapsed time from the start of the ornament in seconds.
    pub time_seconds: f64,
    /// Continuous pitch deviation in cents relative to the base note.
    pub pitch_cents: f64,
    /// MPE Slide / Timbre (`CC74`) value in `0..=127`.
    pub timbre_cc74: u8,
    /// MPE Channel Pressure (aftertouch) value in `0..=127`.
    pub pressure: u8,
}

/// Interpolation shape for *Meend* glides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MeendKind {
    /// Constant-rate linear glide in cents.
    Linear,
    /// Smooth raised-cosine (`0.5 * (1 - cos(pi * t))`) glide with zero endpoint slope.
    SmoothCosine,
    /// Exponential-like eased glide (`t^2` weighted) approaching target asymptotically.
    EasedQuadratic,
}

fn validate_curve_common(
    duration_seconds: f64,
    sample_count: usize,
) -> Result<(), MusicTheoryError> {
    if !duration_seconds.is_finite()
        || duration_seconds <= 0.0
        || duration_seconds > MAX_ORNAMENT_DURATION_SECONDS
    {
        return Err(MusicTheoryError::invalid_input(format!(
            "duration_seconds must be finite and in (0, {MAX_ORNAMENT_DURATION_SECONDS}], got {duration_seconds}"
        )));
    }
    if sample_count == 0 {
        return Err(MusicTheoryError::invalid_input(
            "sample_count must be >= 1",
        ));
    }
    if sample_count > MAX_CURVE_POINTS {
        return Err(MusicTheoryError::capacity_exceeded(format!(
            "sample_count {sample_count} exceeds MAX_CURVE_POINTS ({MAX_CURVE_POINTS})"
        )));
    }
    Ok(())
}

fn validate_cents(name: &str, cents: f64) -> Result<f64, MusicTheoryError> {
    if !cents.is_finite() || cents.abs() > MAX_ORNAMENT_CENTS {
        return Err(MusicTheoryError::invalid_input(format!(
            "{name} must be finite and within [-{MAX_ORNAMENT_CENTS}, {MAX_ORNAMENT_CENTS}], got {cents}"
        )));
    }
    Ok(cents)
}

fn normalized_phase(index: usize, sample_count: usize) -> f64 {
    if sample_count <= 1 {
        0.0
    } else {
        (index as f64) / ((sample_count - 1) as f64)
    }
}

fn unit_to_midi7(v: f64) -> u8 {
    let clamped = v.clamp(0.0, 1.0);
    (clamped * 127.0).round() as u8
}

/// Generate a continuous *Meend* (portamento glide) curve from `start_cents` to `end_cents`.
pub fn generate_meend_curve(
    start_cents: f64,
    end_cents: f64,
    duration_seconds: f64,
    sample_count: usize,
    kind: MeendKind,
) -> Result<Vec<CurvePoint>, MusicTheoryError> {
    validate_cents("start_cents", start_cents)?;
    validate_cents("end_cents", end_cents)?;
    validate_curve_common(duration_seconds, sample_count)?;

    let mut out = Vec::with_capacity(sample_count);
    for i in 0..sample_count {
        let u = normalized_phase(i, sample_count);
        let alpha = match kind {
            MeendKind::Linear => u,
            MeendKind::SmoothCosine => 0.5 * (1.0 - (PI * u).cos()),
            MeendKind::EasedQuadratic => u * u,
        };
        let pitch_cents = (start_cents + (end_cents - start_cents) * alpha)
            .clamp(-MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS);
        let timbre_cc74 = unit_to_midi7(0.25 + 0.5 * alpha);
        let pressure = unit_to_midi7(0.5 + 0.35 * (PI * u).sin());
        out.push(CurvePoint {
            time_seconds: u * duration_seconds,
            pitch_cents,
            timbre_cc74,
            pressure,
        });
    }
    Ok(out)
}

/// Generate a *Gamaka* (*Kampita*) periodic pitch oscillation around `center_cents`.
pub fn generate_gamaka_curve(
    center_cents: f64,
    depth_cents: f64,
    rate_hz: f64,
    duration_seconds: f64,
    sample_count: usize,
) -> Result<Vec<CurvePoint>, MusicTheoryError> {
    validate_cents("center_cents", center_cents)?;
    if !depth_cents.is_finite() || !(0.0..=1200.0).contains(&depth_cents) {
        return Err(MusicTheoryError::invalid_input(format!(
            "depth_cents must be finite and in [0, 1200], got {depth_cents}"
        )));
    }
    if !rate_hz.is_finite() || !(0.0..=MAX_MODULATION_RATE_HZ).contains(&rate_hz) {
        return Err(MusicTheoryError::invalid_input(format!(
            "rate_hz must be finite and in [0, {MAX_MODULATION_RATE_HZ}], got {rate_hz}"
        )));
    }
    validate_curve_common(duration_seconds, sample_count)?;

    let mut out = Vec::with_capacity(sample_count);
    for i in 0..sample_count {
        let u = normalized_phase(i, sample_count);
        let t = u * duration_seconds;
        let env = (PI * u).sin();
        let lfo = (2.0 * PI * rate_hz * t).sin();
        let pitch_cents = (center_cents + depth_cents * env * lfo)
            .clamp(-MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS);
        let timbre_cc74 = unit_to_midi7(0.5 + 0.35 * lfo);
        let pressure = unit_to_midi7(0.45 + 0.45 * env);
        out.push(CurvePoint {
            time_seconds: t,
            pitch_cents,
            timbre_cc74,
            pressure,
        });
    }
    Ok(out)
}

/// Generate an *Andolan* (slow, gentle microtonal vibrato) curve around `center_cents`.
pub fn generate_andolan_curve(
    center_cents: f64,
    depth_cents: f64,
    rate_hz: f64,
    duration_seconds: f64,
    sample_count: usize,
) -> Result<Vec<CurvePoint>, MusicTheoryError> {
    validate_cents("center_cents", center_cents)?;
    if !depth_cents.is_finite() || !(0.0..=200.0).contains(&depth_cents) {
        return Err(MusicTheoryError::invalid_input(format!(
            "andolan depth_cents must be finite and in [0, 200], got {depth_cents}"
        )));
    }
    if !rate_hz.is_finite() || !(0.0..=10.0).contains(&rate_hz) {
        return Err(MusicTheoryError::invalid_input(format!(
            "andolan rate_hz must be finite and in [0, 10], got {rate_hz}"
        )));
    }
    validate_curve_common(duration_seconds, sample_count)?;

    let mut out = Vec::with_capacity(sample_count);
    for i in 0..sample_count {
        let u = normalized_phase(i, sample_count);
        let t = u * duration_seconds;
        // Andolan gently leans toward the adjacent shruti using a half-rectified/smooth wave.
        let wave = 0.5 * (1.0 - (2.0 * PI * rate_hz * t).cos());
        let pitch_cents = (center_cents + depth_cents * wave)
            .clamp(-MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS);
        let timbre_cc74 = unit_to_midi7(0.4 + 0.3 * wave);
        let pressure = unit_to_midi7(0.55 + 0.25 * wave);
        out.push(CurvePoint {
            time_seconds: t,
            pitch_cents,
            timbre_cc74,
            pressure,
        });
    }
    Ok(out)
}

/// Generate a *Kan-Swar* (grace-note deflection) curve settling onto `main_cents`.
pub fn generate_kan_swar_curve(
    grace_cents: f64,
    main_cents: f64,
    grace_fraction: f64,
    duration_seconds: f64,
    sample_count: usize,
) -> Result<Vec<CurvePoint>, MusicTheoryError> {
    validate_cents("grace_cents", grace_cents)?;
    validate_cents("main_cents", main_cents)?;
    if !grace_fraction.is_finite() || !(0.01..=0.5).contains(&grace_fraction) {
        return Err(MusicTheoryError::invalid_input(format!(
            "grace_fraction must be finite and in [0.01, 0.5], got {grace_fraction}"
        )));
    }
    validate_curve_common(duration_seconds, sample_count)?;

    let mut out = Vec::with_capacity(sample_count);
    for i in 0..sample_count {
        let u = normalized_phase(i, sample_count);
        let pitch_cents = if u < grace_fraction {
            let local = u / grace_fraction;
            let blend = 0.5 * (1.0 - (PI * local).cos());
            (grace_cents + (main_cents - grace_cents) * blend)
                .clamp(-MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS)
        } else {
            main_cents.clamp(-MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS)
        };
        let pressure = if u < grace_fraction { 96 } else { 72 };
        let timbre_cc74 = if u < grace_fraction { 90 } else { 64 };
        out.push(CurvePoint {
            time_seconds: u * duration_seconds,
            pitch_cents,
            timbre_cc74,
            pressure,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meend_and_kan_swar_hit_exact_endpoints() {
        let meend = generate_meend_curve(0.0, 203.91, 0.5, 64, MeendKind::SmoothCosine).unwrap();
        assert_eq!(meend.len(), 64);
        assert!((meend[0].pitch_cents - 0.0).abs() < 1e-12);
        assert!((meend[63].pitch_cents - 203.91).abs() < 1e-9);

        let kan = generate_kan_swar_curve(386.31, 203.91, 0.2, 0.4, 32).unwrap();
        assert!((kan[0].pitch_cents - 386.31).abs() < 1e-9);
        assert!((kan[31].pitch_cents - 203.91).abs() < 1e-9);
    }
}
