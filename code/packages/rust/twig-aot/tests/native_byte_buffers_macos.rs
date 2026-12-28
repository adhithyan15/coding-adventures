//! Native byte-buffer boundaries on Apple Silicon, separate from the broader
//! macOS smoke suite. Linux and Windows run the shared cases in their suites.

#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

#[path = "common/byte_buffers.rs"]
mod byte_buffers;
