//! What a printer can do.

use alloc::vec::Vec;

use device_identity::BoundedText;
use print_media::{Hmm, Media, MediaRequest, ResolvedMedia};
use print_raster::{PixelLayout, Resolution};

use crate::{ColorMode, Quality};

/// A page description language a device accepts as it is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DocumentFormat {
    Pdf,
    PostScript,
    PwgRaster,
    Urf,
    Pcl,
    Zpl,
    EscPos,
    /// Some other MIME type.
    Other(BoundedText),
}

const MIME: [(DocumentFormat, &str); 7] = [
    (DocumentFormat::Pdf, "application/pdf"),
    (DocumentFormat::PostScript, "application/postscript"),
    (DocumentFormat::PwgRaster, "image/pwg-raster"),
    (DocumentFormat::Urf, "image/urf"),
    (DocumentFormat::Pcl, "application/vnd.hp-pcl"),
    (DocumentFormat::Zpl, "application/vnd.zebra.zpl"),
    (DocumentFormat::EscPos, "application/vnd.escpos"),
];

impl DocumentFormat {
    /// One stable string per variant (stored with queued jobs).
    pub fn mime(&self) -> &str {
        match self {
            DocumentFormat::Other(text) => text.as_str(),
            known => MIME.iter().find(|(f, _)| f == known).map_or("", |(_, m)| m),
        }
    }

    /// `from_mime(f.mime()) == Some(f)`; `None` for text too long to keep.
    pub fn from_mime(mime: &str) -> Option<Self> {
        match MIME.iter().find(|(_, m)| *m == mime) {
            Some((f, _)) => Some(f.clone()),
            None => BoundedText::new(mime)
                .ok()
                .filter(|t| !t.as_str().is_empty())
                .map(DocumentFormat::Other),
        }
    }
}

/// Rows of dots a device accepts.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RasterAccept {
    pub layouts: Vec<PixelLayout>,
    /// Device preference order.
    pub resolutions: Vec<Resolution>,
    pub max_width_px: u32,
    /// `None`: unbounded (a continuous roll).
    pub max_length_px: Option<u32>,
}

/// Device fonts, barcodes and label objects: specified only.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct NativeFeatures;

/// What can be sent, in the driver's preference order.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum InputForm {
    Raster(RasterAccept),
    /// Sent as it is.
    Document(DocumentFormat),
    Native(NativeFeatures),
}

/// Continuous or user-defined sizes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CustomRange {
    pub min_width: Hmm,
    pub max_width: Hmm,
    pub min_length: Hmm,
    pub max_length: Hmm,
}

/// Which media the device takes and what it says is loaded.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct MediaSupport {
    pub supported: Vec<Media>,
    /// `None`: not reported.
    pub loaded: Option<Media>,
    pub custom: Option<CustomRange>,
    /// One per (medium, resolution): printable dots and offsets.
    pub resolved: Vec<ResolvedMedia>,
}

impl MediaSupport {
    /// The resolved media that satisfy a request, in the driver's order.
    /// `Loaded` means the loaded medium, and nothing when that is unknown.
    pub fn resolve(&self, request: &MediaRequest) -> Vec<ResolvedMedia> {
        self.resolved
            .iter()
            .filter(|r| match request {
                MediaRequest::Loaded => self
                    .loaded
                    .as_ref()
                    .is_some_and(|loaded| loaded.width == r.media.width),
                other => other.matches(&r.media),
            })
            .cloned()
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CutSupport {
    #[default]
    None,
    EveryPage,
    EndOfJob,
    Both,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FeatureSet {
    pub cut: CutSupport,
    pub duplex: bool,
    /// 1: the stack must repeat pages itself.
    pub native_copies: u16,
    pub colors: Vec<ColorMode>,
    pub qualities: Vec<Quality>,
    pub cancel_while_printing: bool,
}

/// Whether and how a device says it has finished.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Completion {
    /// It reports completion.
    Reported,
    /// Only idleness can be seen: not proof.
    InferredFromIdle,
    None,
}

/// May the next page be sent before this one completes?
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageFlow {
    AwaitEachPage,
    Stream,
}

/// What may be asked of a device, and when.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StatusModel {
    pub unsolicited: bool,
    pub poll_idle: bool,
    pub poll_busy: bool,
    pub completion: Completion,
    pub page_flow: PageFlow,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PrinterCapabilities {
    pub inputs: Vec<InputForm>,
    pub media: MediaSupport,
    pub features: FeatureSet,
    pub status_model: StatusModel,
}
