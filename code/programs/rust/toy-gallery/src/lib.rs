//! # toy-gallery
//!
//! A tiny photo gallery whose real job is to catch image-codec bugs (IC19).
//!
//! ```text
//!  toy-gallery ingest   upload ─▶ sniff ─▶ size guard ─▶ decode ─▶ thumbnail ─▶ PNG
//!  toy-gallery check    corpus ─▶ codecs vs independent references ─▶ report
//! ```
//!
//! This library holds the flows. Everything it touches from the outside (the
//! file system, the clock, external programs) arrives through a parameter:
//! [`app::GalleryStore`], [`app::Clock`], [`cli::Host`]. The only code that
//! names `std::fs` or `std::process` is [`host`], which `main.rs` plugs in.

pub mod app;
pub mod cli;
pub mod codecs;
pub mod host;
pub mod probe;
pub mod sweep;
