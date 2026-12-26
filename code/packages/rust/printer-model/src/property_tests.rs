//! PM-P1 to PM-P4, PM-P7 of PRN02 and PM-P9 to PM-P13 (DIO09). Each must hold
//! for the code as built and fail for the one switch that brings back the bug.

extern crate std;

use std::format;
use std::string::String;
use std::vec::Vec;

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use print_media::{
    standard, Colorants, Hmm, Media, MediaForm, MediaLength, MediaName, MediaRequest, MediaShape,
    Orientation, RectHmm, ResolvedMedia, Sides,
};
use print_raster::{PixelLayout, Resolution};

use crate::compact::{self, printer, printer_word, Entry, Frame, Observed};
use crate::flaws::{with_flaws, Flaws};
use crate::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

const SEED: u64 = 0x9207_0001;
const CASES: usize = if cfg!(debug_assertions) {
    1_000
} else {
    10_000
};

fn check<T, P>(gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    let options = PbtOptions {
        num_tests: CASES,
        max_retries: 100,
        max_shrink_steps: 100,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

/// The property holds for the code as built, and is falsified once the one
/// named defect is switched on.
fn holds_and_kills<T>(gen: fn(&mut SplitMix64) -> T, prop: fn(&T) -> bool, defect: Flaws)
where
    T: std::fmt::Debug + Clone + 'static + std::panic::RefUnwindSafe,
{
    let sound = check(gen, prop);
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    let killed = with_flaws(defect, || check(gen, prop));
    assert!(!matches!(killed, Verdict::Pass), "{defect:?} survived");
}

fn pick<T: Copy>(rng: &mut SplitMix64, from: &[T]) -> T {
    from[rng.bounded(from.len() as u64) as usize]
}

/// One medium of each form, shape and colorant.
fn media_kind(kind: u64) -> Media {
    let mut m = standard::iso_a6();
    match kind {
        0 => {}
        1 => {
            m = standard::continuous_roll(Hmm(6_200), Hmm(10), Hmm(50_000));
            m.colorants = Colorants::BlackRed;
        }
        2 => {
            m.form = MediaForm::DieCutRoll { gap: Hmm(300) };
            m.shape = MediaShape::RoundedRectangle { radius: Hmm(200) };
            m.colorants = Colorants::Gray;
        }
        3 => {
            m.form = MediaForm::MarkedRoll;
            m.shape = MediaShape::Ellipse;
            m.colorants = Colorants::Cmy;
        }
        4 => {
            m.form = MediaForm::FanFold;
            m.shape = MediaShape::Outline {
                safe: RectHmm {
                    x: Hmm(1),
                    y: Hmm(2),
                    width: Hmm(3),
                    height: Hmm(4),
                },
            };
            m.colorants = Colorants::Cmyk;
        }
        _ => m.colorants = Colorants::Rgb,
    }
    m
}

fn ticket(rng: &mut SplitMix64) -> JobTicket {
    let media = match rng.bounded(4) {
        0 => MediaRequest::Loaded,
        1 => MediaRequest::Named(MediaName::new("a_b.c-1").unwrap()),
        2 => MediaRequest::Size {
            width: Hmm(rng.next_u64() as u32),
            length: (rng.bounded(2) == 0).then(|| Hmm(rng.next_u64() as u32)),
        },
        _ => {
            let mut m = media_kind(rng.bounded(6));
            m.margins.left = Hmm(rng.bounded(100) as u32);
            MediaRequest::Exact(m)
        }
    };
    let mut vendor = VendorOptions::default();
    for i in 0..rng.bounded(4) {
        let value: Vec<u8> = (0..rng.bounded(5)).map(|_| rng.next_u64() as u8).collect();
        vendor.insert(&format!("k{i}"), &value).unwrap();
    }
    JobTicket {
        media,
        orientation: pick(
            rng,
            &[
                Orientation::Portrait,
                Orientation::Landscape,
                Orientation::ReversePortrait,
                Orientation::ReverseLandscape,
            ],
        ),
        sides: pick(rng, &[Sides::One, Sides::TwoLongEdge, Sides::TwoShortEdge]),
        copies: 1 + rng.bounded(999) as u16,
        color: pick(
            rng,
            &[
                ColorMode::Auto,
                ColorMode::Monochrome,
                ColorMode::BlackRed,
                ColorMode::Color,
            ],
        ),
        quality: pick(rng, &[Quality::Draft, Quality::Standard, Quality::High]),
        finishing: Finishing {
            cut: pick(
                rng,
                &[CutChoice::EachPage, CutChoice::EndOfJob, CutChoice::None],
            ),
            staple: rng.bounded(2) == 0,
            punch: rng.bounded(2) == 0,
        },
        vendor,
    }
}

#[test]
fn pm_p1_a_ticket_survives_encoding() {
    holds_and_kills(
        ticket,
        |t| {
            let mut bytes = Vec::new();
            t.encode(&mut bytes);
            JobTicket::decode(&bytes).as_ref() == Ok(t)
        },
        Flaws {
            swap_sides_orientation: true,
            ..Flaws::default()
        },
    );
}

#[test]
fn pm_p2_decoding_allocates_little_whatever_the_input() {
    // A valid prefix and then any option count and any tail.
    fn gen(rng: &mut SplitMix64) -> Vec<u8> {
        let mut bytes = Vec::new();
        if rng.bounded(4) > 0 {
            JobTicket::default().encode(&mut bytes);
            bytes.pop();
        }
        for _ in 0..rng.bounded(64) {
            bytes.push(rng.next_u64() as u8);
        }
        bytes
    }
    // The largest ticket there is: every option full, the longest name.
    let largest = largest_ticket();
    let (decoded, stats) = measure(|| JobTicket::decode(&largest));
    assert!(decoded.is_ok());
    let allocated = stats.expect("counted").bytes_allocated;
    assert!(
        allocated <= 4 * 1024,
        "{} B of {} B",
        allocated,
        largest.len()
    );
    holds_and_kills(
        gen,
        |bytes| {
            let (_, stats) = measure(|| {
                let _ = JobTicket::decode(bytes);
            });
            stats.is_some_and(|a| a.bytes_allocated <= 4 * 1024)
        },
        Flaws {
            trust_length: true,
            ..Flaws::default()
        },
    );
}

fn largest_ticket() -> Vec<u8> {
    let mut media = standard::iso_a4();
    media.name = (1..=256)
        .rev()
        .find_map(|n| MediaName::new(&"a".repeat(n)).ok());
    let mut ticket = JobTicket {
        media: MediaRequest::Exact(media),
        ..JobTicket::default()
    };
    for i in 0..MAX_VENDOR_OPTIONS {
        ticket
            .vendor
            .insert(&format!("{i:032}"), &[1; MAX_VENDOR_VALUE])
            .unwrap();
    }
    let mut bytes = Vec::new();
    ticket.encode(&mut bytes);
    bytes
}

fn reason(rng: &mut SplitMix64) -> Reason {
    Reason {
        kind: pick(rng, &ReasonKind::ALL),
        severity: pick(rng, &[Severity::Report, Severity::Warning, Severity::Error]),
    }
}

fn reasons(rng: &mut SplitMix64) -> Vec<Reason> {
    (0..rng.bounded(30)).map(|_| reason(rng)).collect()
}

#[test]
fn pm_p3_the_worst_severity_wins_and_overflow_is_reported() {
    holds_and_kills(
        reasons,
        |input| {
            let mut list = ReasonList::new();
            for &r in input {
                list.insert(r);
            }
            let worst = |kind| {
                input
                    .iter()
                    .filter(|r| r.kind == kind)
                    .map(|r| r.severity)
                    .max()
            };
            let distinct = ReasonKind::ALL
                .iter()
                .filter(|&&k| worst(k).is_some())
                .count();
            let sorted = list.as_slice().windows(2).all(|w| w[0].kind < w[1].kind);
            sorted
                && list.overflowed() == (distinct > MAX_REASONS)
                && list.as_slice().len() == distinct.min(MAX_REASONS)
                && (list.overflowed()
                    || list
                        .as_slice()
                        .iter()
                        .all(|r| Some(r.severity) == worst(r.kind)))
        },
        Flaws {
            last_severity_wins: true,
            ..Flaws::default()
        },
    );
}

fn status(rng: &mut SplitMix64) -> PrinterStatus {
    let mut s = PrinterStatus {
        state: pick(
            rng,
            &[
                DeviceState::Idle,
                DeviceState::Idle,
                DeviceState::Processing,
                DeviceState::Stopped,
                DeviceState::Unknown,
            ],
        ),
        loaded_media: (rng.bounded(3) == 0).then(standard::iso_a4),
        vendor: VendorStatus::new("t", &[rng.bounded(2) as u8]),
        ..PrinterStatus::default()
    };
    for _ in 0..pick(rng, &[0, 0, 1, 2, 5]) {
        s.reasons.insert(reason(rng));
    }
    // More kinds than a list holds, so that overflow comes and goes.
    if rng.bounded(5) == 0 {
        for kind in ReasonKind::ALL {
            s.reasons.insert(Reason {
                kind,
                severity: Severity::Report,
            });
        }
    }
    s
}

#[test]
fn pm_p4_replaying_differences_rebuilds_the_status() {
    fn gen(rng: &mut SplitMix64) -> Vec<PrinterStatus> {
        (0..2 + rng.bounded(6)).map(|_| status(rng)).collect()
    }
    #[allow(clippy::ptr_arg)] // the case type of `holds_and_kills`
    fn prop(sequence: &Vec<PrinterStatus>) -> bool {
        let mut seen = sequence[0].clone();
        sequence.windows(2).all(|pair| {
            let changes = diff_status(&pair[0], &pair[1]);
            let quiet = pair[0] != pair[1] || changes.is_empty();
            for change in changes {
                seen.apply(&change);
            }
            quiet && seen == pair[1]
        })
    }
    for defect in [
        Flaws {
            no_cleared: true,
            ..Flaws::default()
        },
        Flaws {
            no_overflow_change: true,
            ..Flaws::default()
        },
    ] {
        holds_and_kills(gen, prop, defect);
    }
}

#[test]
fn pm_p7_label_text_is_one_to_one() {
    // An identifier and one changed character.
    fn gen(rng: &mut SplitMix64) -> (u64, usize, u8) {
        let id = if rng.bounded(4) == 0 {
            rng.bounded(100)
        } else {
            rng.next_u64()
        };
        (id, rng.bounded(14) as usize, rng.bounded(128) as u8)
    }
    holds_and_kills(
        gen,
        |&(id, at, with)| {
            let text = LabelId(id).to_text();
            let mut changed = text.as_str().as_bytes().to_vec();
            let same = changed[at] == with;
            changed[at] = with;
            let changed = String::from_utf8(changed).unwrap();
            LabelId::parse(text.as_str()) == Ok(LabelId(id))
                && (same || LabelId::parse(&changed) != Ok(LabelId(id)))
        },
        Flaws {
            lowercase_alias: true,
            ..Flaws::default()
        },
    );
}

fn entries(rng: &mut SplitMix64, n: u64) -> Vec<Entry> {
    (0..n)
        .map(|i| Entry {
            slot: (i * 31) as u8,
            word: pick(rng, &[0, 1, 3, 1 << 7, 1 << 18]),
            age: rng.bounded(3) as u8,
        })
        .collect()
}

/// A run of full frames whose slot set sometimes changes.
fn frames(rng: &mut SplitMix64) -> Vec<Frame> {
    let mut n = rng.bounded(4);
    (0..2 + rng.bounded(6))
        .map(|_| {
            if rng.bounded(5) == 0 {
                n = rng.bounded(9);
            }
            let system = pick(rng, &[0, compact::system::HEALTHY, 3]);
            Frame::full(system, &entries(rng, n)).unwrap()
        })
        .collect()
}

#[test]
fn pm_p9_full_plus_changes_reproduces_the_senders_words() {
    holds_and_kills(
        frames,
        |sequence| {
            let mut receiver = sequence[0].clone();
            sequence.windows(2).all(|pair| {
                if let Some(frame) = pair[1].changes_since(&pair[0]) {
                    let mut bytes = Vec::new();
                    frame.encode(&mut bytes);
                    receiver.apply(&Frame::decode(&bytes).unwrap());
                }
                let words = |f: &Frame| {
                    let mut w: Vec<_> = f.printers().iter().map(|e| (e.slot, e.word)).collect();
                    w.sort_unstable();
                    (f.system(), w)
                };
                words(&receiver) == words(&pair[1])
            })
        },
        Flaws {
            apply_drops_system: true,
            ..Flaws::default()
        },
    );
}

#[test]
fn pm_p10_a_delta_lists_exactly_the_changed_words() {
    holds_and_kills(
        |rng| {
            let n = rng.bounded(9);
            let a = Frame::full(0, &entries(rng, n)).unwrap();
            let b = Frame::full(0, &entries(rng, n)).unwrap();
            (a, b)
        },
        |(a, b)| {
            let changed: Vec<u8> = b
                .printers()
                .iter()
                .zip(a.printers())
                .filter(|(n, o)| n.word != o.word)
                .map(|(n, _)| n.slot)
                .collect();
            let listed = b.changes_since(a).map_or(Vec::new(), |d| {
                d.printers().iter().map(|e| e.slot).collect()
            });
            listed == changed
        },
        Flaws {
            delta_by_age: true,
            ..Flaws::default()
        },
    );
}

type Facts = ([bool; 5], Option<PrinterStatus>);

fn facts(rng: &mut SplitMix64) -> Facts {
    let mut flags = [false; 5];
    flags[0] = rng.bounded(5) > 0;
    for f in &mut flags[1..] {
        *f = rng.bounded(6) == 0;
    }
    (flags, (rng.bounded(8) > 0).then(|| status(rng)))
}

fn observed(f: &Facts) -> Observed<'_> {
    let [connected, job_at_printer, stale, unknown_model, wrong_mode] = f.0;
    Observed {
        connected,
        job_at_printer,
        stale,
        unknown_model,
        wrong_mode,
        status: f.1.as_ref(),
    }
}

#[test]
fn pm_p11_ready_is_never_beside_a_fault_stale_or_printing() {
    holds_and_kills(
        facts,
        |f| {
            let word = printer_word(&observed(f));
            let blocked = printer::FAULTS | printer::STALE | printer::PRINTING;
            word & printer::READY == 0
                || (word & printer::CONNECTED != 0
                    && word & blocked == 0
                    && f.1.as_ref().is_some_and(PrinterStatus::is_ready))
        },
        Flaws {
            ready_when_stale: true,
            ..Flaws::default()
        },
    );
}

#[test]
fn pm_p12_an_error_is_never_dropped_from_the_word() {
    fn prop(f: &Facts) -> bool {
        let word = printer_word(&observed(f));
        let wrong =
            f.1.as_ref()
                .is_some_and(|status| status.has_error() || status.state == DeviceState::Stopped);
        !wrong || word & printer::FAULTS != 0
    }
    for defect in [
        Flaws {
            drop_unmapped: true,
            ..Flaws::default()
        },
        Flaws {
            stopped_is_silent: true,
            ..Flaws::default()
        },
    ] {
        holds_and_kills(facts, prop, defect);
    }
}

#[test]
fn pm_p13_reserved_bits_are_ignored_on_input() {
    holds_and_kills(
        |rng| (rng.next_u64() as u32, rng.next_u64() as u32),
        |&(system, word)| {
            let mut bytes = std::vec![1u8];
            bytes.extend_from_slice(&system.to_le_bytes());
            bytes.extend_from_slice(&[1, 9]);
            bytes.extend_from_slice(&word.to_le_bytes());
            bytes.push(0);
            let f = Frame::decode(&bytes).unwrap();
            f.system() == system & compact::system::KNOWN
                && f.printers()[0].word == word & printer::KNOWN
        },
        Flaws {
            decode_keeps_reserved: true,
            ..Flaws::default()
        },
    );
}

// ---------------------------------------------------------------------------
// Capabilities: layering, resolving, and "does it take this medium".

fn some<T: Copy>(rng: &mut SplitMix64, from: &[T]) -> Vec<T> {
    from.iter()
        .copied()
        .filter(|_| rng.bounded(2) == 0)
        .collect()
}

fn input_form(rng: &mut SplitMix64) -> InputForm {
    match rng.bounded(3) {
        0 => InputForm::Raster(RasterAccept {
            layouts: some(rng, &[PixelLayout::Mono1, PixelLayout::Gray8]),
            resolutions: some(
                rng,
                &[
                    Resolution {
                        x_dpi: 300,
                        y_dpi: 300,
                    },
                    Resolution {
                        x_dpi: 300,
                        y_dpi: 600,
                    },
                ],
            ),
            max_width_px: pick(rng, &[0, 696, 720]),
            max_length_px: pick(rng, &[None, Some(100), Some(1_000)]),
        }),
        1 => InputForm::Document(pick_format(rng)),
        _ => InputForm::Native(NativeFeatures),
    }
}

fn pick_format(rng: &mut SplitMix64) -> DocumentFormat {
    match rng.bounded(3) {
        0 => DocumentFormat::Pdf,
        1 => DocumentFormat::Zpl,
        _ => DocumentFormat::EscPos,
    }
}

fn features(rng: &mut SplitMix64) -> FeatureSet {
    FeatureSet {
        cut: pick(
            rng,
            &[
                CutSupport::None,
                CutSupport::EveryPage,
                CutSupport::EndOfJob,
                CutSupport::Both,
            ],
        ),
        duplex: rng.bounded(2) == 0,
        native_copies: rng.bounded(4) as u16,
        colors: some(rng, &[ColorMode::Monochrome, ColorMode::BlackRed]),
        qualities: some(rng, &[Quality::Draft, Quality::High]),
        cancel_while_printing: rng.bounded(2) == 0,
    }
}

/// A medium, sometimes one that breaks a rule.
fn any_media(rng: &mut SplitMix64) -> Media {
    let mut m = media_kind(rng.bounded(6));
    if rng.bounded(5) == 0 {
        m.width = Hmm(0);
    }
    m
}

fn medias(rng: &mut SplitMix64) -> Vec<Media> {
    (0..rng.bounded(4))
        .map(|_| media_kind(rng.bounded(6)))
        .collect()
}

fn report(rng: &mut SplitMix64) -> Option<CapabilityReport> {
    (rng.bounded(4) > 0).then(|| CapabilityReport {
        inputs: (rng.bounded(2) == 0)
            .then(|| (0..rng.bounded(4)).map(|_| input_form(rng)).collect()),
        supported: (rng.bounded(2) == 0).then(|| medias(rng)),
        loaded: (rng.bounded(2) == 0).then(|| match rng.bounded(4) {
            0 => Loaded::Nothing,
            _ => Loaded::Medium(any_media(rng)),
        }),
        features: (rng.bounded(2) == 0).then(|| features(rng)),
    })
}

fn capabilities(rng: &mut SplitMix64) -> PrinterCapabilities {
    let mut out = PrinterCapabilities {
        inputs: (0..rng.bounded(4)).map(|_| input_form(rng)).collect(),
        media: MediaSupport {
            supported: medias(rng),
            loaded: (rng.bounded(2) == 0).then(|| media_kind(rng.bounded(6))),
            custom: None,
            resolved: Vec::new(),
        },
        features: features(rng),
        status_model: StatusModel {
            unsolicited: false,
            poll_idle: true,
            poll_busy: false,
            completion: Completion::Reported,
            page_flow: PageFlow::Stream,
        },
    };
    out.media.resolved = medias(rng)
        .into_iter()
        .map(|m| resolved_of(m, true))
        .collect();
    out
}

/// Is `narrow` something `held` already allowed?
fn within(narrow: &InputForm, held: &InputForm) -> bool {
    match (narrow, held) {
        (InputForm::Raster(n), InputForm::Raster(h)) => {
            n.layouts.iter().all(|l| h.layouts.contains(l))
                && n.resolutions.iter().all(|r| h.resolutions.contains(r))
                && n.max_width_px <= h.max_width_px
                && h.max_length_px
                    .is_none_or(|max| n.max_length_px.is_some_and(|m| m <= max))
        }
        _ => narrow == held,
    }
}

type Layers = (
    PrinterCapabilities,
    Option<CapabilityReport>,
    Option<CapabilityReport>,
);

fn layers(rng: &mut SplitMix64) -> Layers {
    (capabilities(rng), report(rng), report(rng))
}

/// Is the result something this report allows?
fn within_report(out: &PrinterCapabilities, report: &CapabilityReport) -> bool {
    let inputs = report.inputs.as_ref().is_none_or(|allowed| {
        out.inputs
            .iter()
            .all(|n| allowed.iter().any(|h| within(n, h)))
    });
    let media = report.supported.as_ref().is_none_or(|allowed| {
        out.media.supported.iter().all(|m| allowed.contains(m))
            && out
                .media
                .resolved
                .iter()
                .all(|r| allowed.contains(&r.media))
            && out.media.custom.is_none()
    });
    let features = report.features.as_ref().is_none_or(|said| {
        let f = &out.features;
        f.duplex <= said.duplex
            && f.cancel_while_printing <= said.cancel_while_printing
            && f.colors.iter().all(|c| said.colors.contains(c))
            && f.qualities.iter().all(|q| said.qualities.contains(q))
            && f.native_copies <= said.native_copies.max(1)
            && (f.cut == CutSupport::None || f.cut == said.cut || said.cut == CutSupport::Both)
    });
    inputs && media && features
}

fn never_adds((fixed, discovered, live): &Layers) -> bool {
    let out = merge(fixed, discovered.as_ref(), live.as_ref());
    let reports = [discovered, live];
    // The fixed table, read as a report, bounds the result as well.
    let table = CapabilityReport {
        inputs: Some(fixed.inputs.clone()),
        supported: None,
        loaded: None,
        features: Some(fixed.features.clone()),
    };
    let media = out
        .media
        .supported
        .iter()
        .all(|m| fixed.media.supported.contains(m))
        && out
            .media
            .resolved
            .iter()
            .all(|r| fixed.media.resolved.contains(r));
    media
        && within_report(&out, &table)
        && reports
            .into_iter()
            .flatten()
            .all(|r| within_report(&out, r))
}

fn latest_loaded_wins((fixed, discovered, live): &Layers) -> bool {
    let said = [discovered, live]
        .into_iter()
        .flatten()
        .filter_map(|r| r.loaded.as_ref())
        .next_back();
    let want = match said {
        Some(Loaded::Medium(m)) => m.validate().is_ok().then(|| m.clone()),
        Some(Loaded::Nothing) => None,
        None => fixed.media.loaded.clone(),
    };
    merge(fixed, discovered.as_ref(), live.as_ref())
        .media
        .loaded
        == want
}

#[test]
fn pm_p5_merge_never_adds_and_loaded_follows_the_latest_source() {
    holds_and_kills(
        layers,
        never_adds,
        Flaws {
            report_adds_inputs: true,
            ..Flaws::default()
        },
    );
    holds_and_kills(
        layers,
        latest_loaded_wins,
        Flaws {
            fixed_loaded_wins: true,
            ..Flaws::default()
        },
    );
}

fn resolved_of(media: Media, fits: bool) -> ResolvedMedia {
    let fixed = match media.length {
        MediaLength::Fixed(length) => Some(length),
        MediaLength::Continuous { .. } => None,
    };
    let (min, max) = match media.length {
        MediaLength::Fixed(length) => (length, length),
        MediaLength::Continuous { min, max } => (min, max),
    };
    let px = |h: Hmm| h.to_px(300).unwrap_or(0);
    ResolvedMedia {
        dpi_x: 300,
        dpi_y: 300,
        // Too wide by far when it must not fit.
        printable_width_px: if fits { 1 } else { u32::MAX },
        printable_height_px: fixed.map(|_| 1),
        min_length_px: px(min).max(1),
        max_length_px: px(max),
        offset_x_px: 0,
        offset_y_px: 0,
        media,
    }
}

/// What is loaded, and a table with good and impossible entries.
type Table = (Option<Media>, Vec<(u64, bool)>);

fn table(rng: &mut SplitMix64) -> Table {
    // Kinds 0 and 2 have the same size and different forms; 1 is a roll of
    // the width of none of them, so make one below.
    let loaded = (rng.bounded(4) > 0).then(|| roll_or_piece(rng.bounded(2)));
    let entries = (0..rng.bounded(5))
        .map(|_| (rng.bounded(2), rng.bounded(3) > 0))
        .collect();
    (loaded, entries)
}

/// A die-cut piece and a continuous roll of the same width.
fn roll_or_piece(kind: u64) -> Media {
    let piece = media_kind(2);
    match kind {
        0 => piece,
        _ => standard::continuous_roll(piece.width, Hmm(1_000), Hmm(50_000)),
    }
}

#[test]
fn pm_p14_resolve_returns_only_valid_entries_for_the_loaded_medium() {
    fn prop((loaded, entries): &Table) -> bool {
        let support = MediaSupport {
            loaded: loaded.clone(),
            resolved: entries
                .iter()
                .map(|&(kind, fits)| resolved_of(roll_or_piece(kind), fits))
                .collect(),
            ..MediaSupport::default()
        };
        support.resolve(&MediaRequest::Loaded).iter().all(|r| {
            r.validate().is_ok()
                && loaded.as_ref().is_some_and(|m| {
                    matches!(m.length, MediaLength::Fixed(_))
                        == matches!(r.media.length, MediaLength::Fixed(_))
                })
        })
    }
    holds_and_kills(
        table,
        prop,
        Flaws {
            loaded_by_width_only: true,
            ..Flaws::default()
        },
    );
    holds_and_kills(
        table,
        prop,
        Flaws {
            skip_validation: true,
            ..Flaws::default()
        },
    );
}

#[test]
fn pm_p15_only_a_valid_supported_or_in_range_medium_is_printable() {
    fn gen(rng: &mut SplitMix64) -> (Vec<Media>, bool, Media) {
        (medias(rng), rng.bounded(2) == 0, any_media(rng))
    }
    fn prop((supported, custom, media): &(Vec<Media>, bool, Media)) -> bool {
        let mut caps = capabilities(&mut SplitMix64::new(1));
        caps.media.supported = supported.clone();
        caps.media.custom = custom.then_some(CustomRange {
            min_width: Hmm(0),
            max_width: Hmm(u32::MAX),
            min_length: Hmm(0),
            max_length: Hmm(u32::MAX),
        });
        let yes = caps.can_print_media(media);
        let listed = supported.iter().any(|m| {
            (m.width, m.length, m.form, m.shape, m.colorants)
                == (
                    media.width,
                    media.length,
                    media.form,
                    media.shape,
                    media.colorants,
                )
        });
        (!yes || media.validate().is_ok())
            && (!listed || media.validate().is_err() || yes)
            && (!yes || listed || *custom)
    }
    holds_and_kills(
        gen,
        prop,
        Flaws {
            skip_validation: true,
            ..Flaws::default()
        },
    );
}
