// Generated from required_capabilities.json. Do not edit.
// Package: rust/mono-clock
// Declared capabilities:
//   - time:read:*
//   - time:sleep:*

#![deny(unsafe_code)]

/// Package capability authority token.
///
/// Exposes only the capabilities explicitly authorized in required_capabilities.json.
#[derive(Debug)]
pub struct PackageCapabilities {
    pub(crate) cap_time_read_0: TimeReadAllCap,
    pub(crate) cap_time_sleep_1: TimeSleepAllCap,
}

/// Authority witness for `time:read:*`.
#[derive(Debug, Clone, Copy)]
pub struct TimeReadAllCap;

/// Authority witness for `time:sleep:*`.
#[derive(Debug, Clone, Copy)]
pub struct TimeSleepAllCap;

