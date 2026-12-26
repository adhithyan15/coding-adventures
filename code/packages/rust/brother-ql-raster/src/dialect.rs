//! `StreamDialect` for the QL-800, and the validator gate.

use alloc::vec;
use alloc::vec::Vec;

use brother_ql_lang::{Expectations as LangExpectations, Loaded, ModelLimits, QlValidator};
use command_stream::validate::{JobSummary, JobValidator, ValidationError};
use print_media::{standard::continuous_roll, Hmm, Media, Orientation, ResolvedMedia, Sides};
use print_raster::{PixelLayout, RasterSpec, Resolution};
use printer_dialect::{
    DialectError, Expectations, FrameError, Framed, JobHeader, JobPhase, ModelMatch, Report,
    StreamDialect, ValidatorFactory, Verdict,
};
use printer_model::{
    ColorMode, Completion, CutChoice, CutSupport, DeviceIdentity, FeatureSet, InputForm, JobTicket,
    MediaSupport, PageFlow, PrinterCapabilities, Quality, RasterAccept, Reason, ReasonKind,
    Severity, StatusModel,
};

use crate::encoder::{padded, Layout, QlEncoder, INVALIDATE};
use crate::status::{to_printer_status, Notification, Phase, QlStatus, StatusKind};
use crate::{parse_status, DPI, LINE_BYTES, MODEL_QL800, STATUS_BYTES, WIDTHS};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Compression {
    #[default]
    None,
    /// Not supported by the QL-800.
    PackBits,
}

/// The dialect. Holds the model it was given and the small state a reply
/// stream needs.
#[derive(Clone, Debug)]
pub struct Ql800 {
    model: ModelLimits,
    /// The feed margin that [`capabilities`](StreamDialect::capabilities)
    /// publishes with each medium. A job uses the margin of the medium it is
    /// given ([`ResolvedMedia::offset_y_px`]), never this field.
    pub feed_margin_dots: u16,
    pub compression: Compression,
    cooling: bool,
    asked: bool,
}

/// Lines to hundredths of a millimetre at 300 dpi.
fn length(lines: u32) -> Hmm {
    Hmm(lines.saturating_mul(Hmm::PER_INCH) / u32::from(DPI))
}

/// A roll of this width with the model's lengths, if this encoder and the
/// model agree on where its pins lie.
fn roll(width_mm: u8, model: &ModelLimits) -> Option<(Media, u16, u16)> {
    let &(_, _, print_pins, right_pins) = WIDTHS.iter().find(|w| w.0 == width_mm)?;
    let tape = model.tape(width_mm)?;
    // One raster line here is 90 bytes, after a preamble of 400: a model with
    // another head, or that wants another preamble, is not this printer.
    let preamble = u32::try_from(INVALIDATE)
        .is_ok_and(|n| (model.min_invalidate..=model.max_invalidate).contains(&n));
    let agrees = preamble
        && model.is_consistent()
        && usize::from(model.line_bytes) == LINE_BYTES
        && (tape.print_pins, tape.right_pins) == (print_pins, right_pins);
    agrees.then(|| {
        let media = continuous_roll(
            Hmm(u32::from(width_mm) * 100),
            length(model.min_lines),
            length(model.max_lines),
        );
        (media, print_pins, right_pins)
    })
}

/// A continuous roll of this width, in the lengths of `model`; `None` if the
/// model, or this encoder, does not take it.
pub fn media_continuous(width_mm: u8, model: &ModelLimits) -> Option<Media> {
    roll(width_mm, model).map(|r| r.0)
}

/// The status request: flush, reset, ask.
const STATUS_REQUEST_LEN: usize = 405;

impl Ql800 {
    /// A dialect for a printer of this model, publishing its least feed
    /// margin. A model this encoder cannot serve publishes no medium and
    /// accepts no job.
    pub fn new(model: ModelLimits) -> Self {
        Ql800 {
            model,
            feed_margin_dots: model.min_margin,
            compression: Compression::None,
            cooling: false,
            asked: false,
        }
    }

    /// The medium of this width, with `margin_dots` of feed before the first
    /// line; `None` if the width or the margin is not the model's.
    fn resolved(&self, width_mm: u8, margin_dots: u32) -> Option<ResolvedMedia> {
        let (media, print_pins, _) = roll(width_mm, &self.model)?;
        let margins = u32::from(self.model.min_margin)..=u32::from(self.model.max_margin);
        margins.contains(&margin_dots).then_some(ResolvedMedia {
            media,
            dpi_x: DPI,
            dpi_y: DPI,
            printable_width_px: u32::from(print_pins),
            printable_height_px: None,
            min_length_px: self.model.min_lines,
            max_length_px: self.model.max_lines,
            offset_x_px: 0,
            offset_y_px: margin_dots,
        })
    }

    fn check_ticket(&self, ticket: &JobTicket) -> Result<(), DialectError> {
        if ticket.copies == 0 || ticket.copies > printer_model::MAX_COPIES {
            return Err(DialectError::BadCopies);
        }
        let plain = ticket.orientation == Orientation::Portrait
            && ticket.sides == Sides::One
            && matches!(ticket.color, ColorMode::Auto | ColorMode::Monochrome)
            && ticket.quality != Quality::Draft
            && ticket.finishing.cut != CutChoice::EndOfJob
            && !ticket.finishing.staple
            && !ticket.finishing.punch
            && ticket.vendor.iter().next().is_none()
            && self.compression == Compression::None;
        if plain {
            Ok(())
        } else {
            Err(DialectError::UnsupportedOption)
        }
    }

    /// The layout for `media`, which must be exactly one this model resolves
    /// to: its width names the pins and its offset is the feed margin. An
    /// unknown medium or margin is refused, never replaced by a default.
    fn layout(&self, media: &ResolvedMedia, ticket: &JobTicket) -> Result<Layout, DialectError> {
        let margin = match flawed!(media_margin_ignored) {
            true => u32::from(self.feed_margin_dots),
            false => media.offset_y_px,
        };
        let asked = ResolvedMedia {
            offset_y_px: margin,
            ..media.clone()
        };
        let width_mm = WIDTHS
            .iter()
            .map(|w| w.0)
            .find(|&w| self.resolved(w, margin).as_ref() == Some(&asked));
        let (Some(width_mm), Ok(margin_dots)) = (width_mm, u16::try_from(margin)) else {
            return Err(DialectError::UnsupportedMedia);
        };
        let (_, print_pins, right_pins) =
            roll(width_mm, &self.model).ok_or(DialectError::UnsupportedMedia)?;
        Ok(Layout {
            width_mm,
            right_pins,
            print_pins,
            margin_dots,
            min_lines: self.model.min_lines,
            cut: ticket.finishing.cut == CutChoice::EachPage,
            high_quality: ticket.quality == Quality::High,
        })
    }

    fn check_page(
        &self,
        page: u32,
        spec: &RasterSpec,
        print_pins: u16,
    ) -> Result<(), DialectError> {
        if spec.layout != PixelLayout::Mono1 {
            return Err(DialectError::UnsupportedInput);
        }
        if (spec.resolution.x_dpi, spec.resolution.y_dpi) != (DPI, DPI) {
            return Err(DialectError::WrongResolution { page });
        }
        if spec.width == 0 || spec.height == 0 {
            return Err(DialectError::EmptyPage);
        }
        if spec.width > u32::from(print_pins) {
            return Err(DialectError::TooWide {
                page,
                max: u32::from(print_pins),
            });
        }
        if spec.height > self.model.max_lines {
            return Err(DialectError::TooLong {
                page,
                max: self.model.max_lines,
            });
        }
        Ok(())
    }
}

impl StreamDialect for Ql800 {
    type Frame = QlStatus;
    type Encoder = QlEncoder;

    fn name(&self) -> &'static str {
        "brother-ql"
    }

    /// The QL says "printing" before each "completed", so one without the
    /// other is an earlier job's.
    fn completion_needs_busy(&self) -> bool {
        true
    }

    fn capabilities(&self, _id: &DeviceIdentity) -> PrinterCapabilities {
        let resolved: Vec<ResolvedMedia> = WIDTHS
            .iter()
            .filter_map(|w| self.resolved(w.0, u32::from(self.feed_margin_dots)))
            .collect();
        PrinterCapabilities {
            inputs: vec![InputForm::Raster(RasterAccept {
                layouts: vec![PixelLayout::Mono1],
                resolutions: vec![Resolution {
                    x_dpi: DPI,
                    y_dpi: DPI,
                }],
                max_width_px: resolved
                    .iter()
                    .map(|r| r.printable_width_px)
                    .max()
                    .unwrap_or(0),
                max_length_px: Some(self.model.max_lines),
            })],
            media: MediaSupport {
                supported: resolved.iter().map(|r| r.media.clone()).collect(),
                loaded: None,
                custom: None,
                resolved,
            },
            features: FeatureSet {
                cut: CutSupport::EveryPage,
                duplex: false,
                native_copies: 1,
                colors: vec![ColorMode::Monochrome],
                qualities: vec![Quality::Standard, Quality::High],
                cancel_while_printing: false,
            },
            status_model: self.status_model(_id),
        }
    }

    fn status_model(&self, _id: &DeviceIdentity) -> StatusModel {
        StatusModel {
            unsolicited: true,
            poll_idle: true,
            poll_busy: false,
            completion: Completion::Reported,
            page_flow: PageFlow::AwaitEachPage,
        }
    }

    fn connect_bytes(&self, _id: &DeviceIdentity) -> &[u8] {
        &[]
    }

    fn status_request(
        &mut self,
        _id: &DeviceIdentity,
        phase: JobPhase,
        out: &mut [u8],
    ) -> Option<usize> {
        // Never while printing: the printer forbids it.
        let quiet = matches!(phase, JobPhase::Idle | JobPhase::Preflight);
        if self.asked || !(quiet || flawed!(asks_in_any_phase)) {
            return None;
        }
        let request = out.get_mut(..STATUS_REQUEST_LEN)?;
        request.fill(0);
        request[400..].copy_from_slice(&[0x1B, 0x40, 0x1B, 0x69, 0x53]);
        self.asked = true;
        Some(STATUS_REQUEST_LEN)
    }

    fn reset_framing(&mut self) {
        self.asked = false;
    }

    fn frame_status(&mut self, bytes: &[u8]) -> Framed<QlStatus> {
        // A reply starts 80 20 42; anything else costs one byte.
        let plausible = bytes.iter().zip([0x80, 0x20, 0x42]).all(|(&a, b)| a == b);
        if !plausible {
            return Framed {
                consumed: 1,
                frame: Some(Err(FrameError::Unrecognised)),
            };
        }
        // A header inside the frame means the first reply was cut short: drop
        // it rather than let it swallow the next one. The header may only
        // have begun: its first one or two bytes end the frame. A real reply
        // ends in reserved zeros.
        if let Some(whole) = bytes.get(..STATUS_BYTES) {
            let inside = whole
                .windows(3)
                .enumerate()
                .skip(1)
                .find(|(_, w)| *w == [0x80, 0x20, 0x42])
                .map(|(at, _)| at);
            let begun = match whole {
                [.., 0x80, 0x20] => Some(STATUS_BYTES - 2),
                [.., 0x80] => Some(STATUS_BYTES - 1),
                _ => None,
            };
            if let Some(at) = inside.or(begun) {
                return Framed {
                    consumed: at,
                    frame: None,
                };
            }
        }
        match bytes.get(..STATUS_BYTES).map(parse_status) {
            None => Framed {
                consumed: match flawed!(whole_frame_per_read) {
                    true => bytes.len(),
                    false => 0,
                },
                frame: None,
            },
            Some(Ok(status)) => Framed {
                consumed: STATUS_BYTES,
                frame: Some(Ok(status)),
            },
            Some(Err(_)) => Framed {
                consumed: 1,
                frame: Some(Err(FrameError::Unrecognised)),
            },
        }
    }

    fn interpret(&mut self, frame: &QlStatus, _phase: JobPhase) -> Report {
        match frame.notification {
            Notification::CoolingStarted => self.cooling = true,
            Notification::CoolingFinished => self.cooling = false,
            _ => {}
        }
        // A printer turned off is no longer cooling when it comes back.
        if frame.kind == StatusKind::TurnedOff {
            self.cooling = false;
        }
        let mut status = to_printer_status(frame, &self.model);
        if self.cooling {
            status.reasons.insert(Reason {
                kind: ReasonKind::Cooling,
                severity: Severity::Warning,
            });
        }
        let verdict = if frame.errors.0 != 0 || frame.kind == StatusKind::Error {
            Verdict::Error
        } else {
            match (frame.kind, frame.phase, frame.notification) {
                (StatusKind::TurnedOff, ..) => Verdict::Lost,
                (StatusKind::Completed, ..) => Verdict::PageDone,
                (StatusKind::PhaseChange, Phase::Receiving, _) => Verdict::ReadyForNext,
                (StatusKind::PhaseChange, Phase::Printing, _) => Verdict::Busy,
                (StatusKind::Notification, _, Notification::CoolingStarted) => Verdict::Extend,
                _ => Verdict::Continue,
            }
        };
        // Every reply names its model; this dialect drives one.
        let model = if frame.model_code == MODEL_QL800 {
            ModelMatch::Expected
        } else {
            ModelMatch::Other
        };
        Report {
            status,
            verdict,
            model,
        }
    }

    fn begin_job(
        &mut self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Result<QlEncoder, DialectError> {
        // A new job starts without an old notice; a printer still cooling
        // says so again.
        self.cooling = false;
        self.check_ticket(ticket)?;
        let layout = self.layout(media, ticket)?;
        if header.page_count == 0 {
            return Err(DialectError::EmptyPage);
        }
        if header.page_specs.len() != header.page_count as usize {
            return Err(DialectError::UnsupportedInput);
        }
        // More pages than one job of this model may hold: refused now, not by
        // the second opinion after a dry run.
        let pages = header.page_count.saturating_mul(u32::from(ticket.copies));
        if pages > self.model.max_pages && !flawed!(page_cap_ignored) {
            return Err(DialectError::BadCopies);
        }
        for (page, spec) in (0..).zip(header.page_specs) {
            self.check_page(page, spec, layout.print_pins)?;
        }
        Ok(QlEncoder::new(
            layout,
            header.page_specs.to_vec(),
            ticket.copies,
        ))
    }

    fn expectations(
        &self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Expectations {
        let lines: u64 = header
            .page_specs
            .iter()
            .map(|s| u64::from(padded(s.height, self.model.min_lines)))
            .sum();
        Expectations {
            pages: header.page_count.saturating_mul(u32::from(ticket.copies)),
            raster_lines: Some(lines.saturating_mul(u64::from(ticket.copies))),
            // Only the device may say what is loaded.
            loaded_width_mm: match flawed!(width_claimed) {
                true => u8::try_from(media.media.width.0 / 100).ok(),
                false => None,
            },
        }
    }
}

/// The second opinion: `brother-ql-lang`'s strict validator, which shares no
/// code with the encoder, told the model by the application. It also counts
/// the job's raster lines against the expected ones.
#[derive(Clone, Copy, Debug)]
pub struct QlGate {
    pub model: ModelLimits,
}

/// One job under [`QlGate`].
pub struct QlCheck {
    inner: QlValidator,
    lines: Option<u64>,
    miscounted: Option<ValidationError>,
}

impl JobValidator for QlCheck {
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError> {
        match self.miscounted {
            Some(e) => Err(e),
            None => self.inner.push(bytes),
        }
    }

    fn finish(&mut self) -> Result<JobSummary, ValidationError> {
        if let Some(e) = self.miscounted {
            return Err(e);
        }
        let summary = self.inner.finish()?;
        let wrong = self.lines.is_some_and(|n| n != summary.raster_lines);
        if wrong && !flawed!(gate_ignores_lines) {
            let e = ValidationError {
                at: summary.bytes,
                command_index: 0,
                rule: brother_ql_lang::validator::V2,
                cause: None,
            };
            self.miscounted = Some(e);
            return Err(e);
        }
        Ok(summary)
    }

    fn reset(&mut self) {
        self.miscounted = None;
        self.inner.reset();
    }
}

impl ValidatorFactory for QlGate {
    type Validator = QlCheck;

    fn for_job(&self, expect: &Expectations) -> Result<QlCheck, ValidationError> {
        let inner = QlValidator::new(LangExpectations {
            model: self.model,
            // The session only knows a loaded width for continuous tape
            // (`to_printer_status` reports no other medium), so a width here
            // means continuous tape of that width.
            loaded: expect.loaded_width_mm.map(Loaded::continuous),
            pages: expect.pages,
        });
        Ok(QlCheck {
            inner,
            lines: expect.raster_lines,
            miscounted: None,
        })
    }
}
