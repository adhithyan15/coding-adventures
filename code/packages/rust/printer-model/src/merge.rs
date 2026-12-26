//! Layering what is known about one printer (PM-P5), and asking whether it
//! takes a medium (PM-P15).
//!
//! Three sources describe a device, from least to most current:
//!
//! ```text
//!   fixed        the driver's table for the model: the most it can ever do
//!   discovered   what was learned when the device was found
//!   live         what the device says now
//! ```
//!
//! | Field | Rule |
//! |---|---|
//! | input forms | narrowed; a report never adds one |
//! | supported media, resolved media | narrowed; a report never adds one |
//! | features | narrowed (the weaker of the two) |
//! | loaded medium | the latest source that says anything, "nothing" included, wins |
//! | custom range | dropped by a report that lists its supported media |
//! | status model | the fixed table's |
//!
//! "Narrowed" is the fail-closed direction: a report that is wrong or hostile
//! can make the stack refuse a job, never make it send bytes the model's table
//! says the device cannot take.

use alloc::vec::Vec;

use print_media::{Colorants, Media, MediaLength, MediaShape};

use crate::{CutSupport, FeatureSet, InputForm, PrinterCapabilities, RasterAccept};

/// What a source says is loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loaded {
    /// The device says it is empty.
    Nothing,
    /// This medium. One that breaks a media rule reads as "unknown".
    Medium(Media),
}

/// What one later source says. `None` means it says nothing about that.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilityReport {
    /// The only input forms it accepts.
    pub inputs: Option<Vec<InputForm>>,
    /// The only media it takes.
    pub supported: Option<Vec<Media>>,
    /// What is in it. `Some(Loaded::Nothing)` is a statement; `None` is
    /// silence.
    pub loaded: Option<Loaded>,
    /// The most it can do.
    pub features: Option<FeatureSet>,
}

/// The fixed table, narrowed by what was discovered and then by what the
/// device says now.
pub fn merge(
    fixed: &PrinterCapabilities,
    discovered: Option<&CapabilityReport>,
    live: Option<&CapabilityReport>,
) -> PrinterCapabilities {
    let mut out = fixed.clone();
    for report in [discovered, live].into_iter().flatten() {
        apply(&mut out, report);
    }
    out
}

fn apply(out: &mut PrinterCapabilities, report: &CapabilityReport) {
    if let Some(inputs) = &report.inputs {
        out.inputs = out
            .inputs
            .iter()
            .filter_map(|held| narrow_form(held, inputs))
            .collect();
        if flawed!(report_adds_inputs) {
            out.inputs.extend(inputs.iter().cloned());
        }
    }
    if let Some(supported) = &report.supported {
        let media = &mut out.media;
        media.supported.retain(|m| supported.contains(m));
        let kept = &media.supported;
        media.resolved.retain(|r| kept.contains(&r.media));
        // "These are the media I take" leaves no room for other sizes.
        media.custom = None;
    }
    if let Some(loaded) = &report.loaded {
        // The latest word wins, even when it is unusable: keeping an older,
        // well-formed medium would print on a guess.
        if !(flawed!(fixed_loaded_wins) && out.media.loaded.is_some()) {
            out.media.loaded = match loaded {
                Loaded::Medium(m) if m.validate().is_ok() => Some(m.clone()),
                _ => None,
            };
        }
    }
    if let Some(features) = &report.features {
        narrow_features(&mut out.features, features);
    }
}

/// The part of `held` that the report also allows, if any.
fn narrow_form(held: &InputForm, report: &[InputForm]) -> Option<InputForm> {
    match held {
        InputForm::Raster(base) => report.iter().find_map(|other| match other {
            InputForm::Raster(other) => narrow_raster(base, other).map(InputForm::Raster),
            _ => None,
        }),
        other => report.contains(other).then(|| other.clone()),
    }
}

/// Both must allow each layout, resolution and size. An empty result is no
/// raster input at all.
fn narrow_raster(a: &RasterAccept, b: &RasterAccept) -> Option<RasterAccept> {
    let mut out = a.clone();
    out.layouts.retain(|l| b.layouts.contains(l));
    out.resolutions.retain(|r| b.resolutions.contains(r));
    out.max_width_px = a.max_width_px.min(b.max_width_px);
    out.max_length_px = match (a.max_length_px, b.max_length_px) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (one, other) => one.or(other),
    };
    let usable = !out.layouts.is_empty()
        && !out.resolutions.is_empty()
        && out.max_width_px > 0
        && out.max_length_px != Some(0);
    usable.then_some(out)
}

fn narrow_features(held: &mut FeatureSet, report: &FeatureSet) {
    held.cut = narrow_cut(held.cut, report.cut);
    held.duplex &= report.duplex;
    // 1 is "no copies of its own", the least there is.
    held.native_copies = held.native_copies.min(report.native_copies).max(1);
    held.colors.retain(|c| report.colors.contains(c));
    held.qualities.retain(|q| report.qualities.contains(q));
    held.cancel_while_printing &= report.cancel_while_printing;
}

fn narrow_cut(a: CutSupport, b: CutSupport) -> CutSupport {
    // Two yes/no questions: can it cut each page, can it cut at the end?
    let each = |c| matches!(c, CutSupport::EveryPage | CutSupport::Both);
    let end = |c| matches!(c, CutSupport::EndOfJob | CutSupport::Both);
    match (each(a) && each(b), end(a) && end(b)) {
        (true, true) => CutSupport::Both,
        (true, false) => CutSupport::EveryPage,
        (false, true) => CutSupport::EndOfJob,
        (false, false) => CutSupport::None,
    }
}

impl PrinterCapabilities {
    /// Does the device take this medium at all (not: is it loaded)?
    ///
    /// The medium must pass [`Media::validate`] and then either be one of the
    /// supported media (margins and name aside) or be a rectangle inside the
    /// custom range, in a colour some supported medium has, or black.
    pub fn can_print_media(&self, media: &Media) -> bool {
        if media.validate().is_err() && !flawed!(skip_validation) {
            return false;
        }
        let same = |held: &Media| {
            held.width == media.width
                && held.length == media.length
                && held.form == media.form
                && held.shape == media.shape
                && held.colorants == media.colorants
        };
        if self.media.supported.iter().any(same) {
            return true;
        }
        let Some(range) = self.media.custom else {
            return false;
        };
        let colour = media.colorants == Colorants::Black
            || (self.media.supported.iter()).any(|m| m.colorants == media.colorants);
        let width = (range.min_width..=range.max_width).contains(&media.width);
        let lengths = range.min_length..=range.max_length;
        let length = match media.length {
            MediaLength::Fixed(length) => lengths.contains(&length),
            MediaLength::Continuous { min, max } => {
                lengths.contains(&min) && lengths.contains(&max)
            }
        };
        colour && width && length && media.shape == MediaShape::Rectangle
    }
}
