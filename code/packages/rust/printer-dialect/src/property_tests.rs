//! DI-P1 to DI-P9 of PRN03, shown on the toy language. Each must hold for the
//! code as built and fail for the one switch that brings back the bug.

extern crate std;

use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use command_stream::validate::JobValidator;
use print_raster::{Raster, RasterLimits, RasterSpec};
use printer_model::testing::{JobFault, ScriptedJob};
use printer_model::{
    BoundedText, DeviceAddress, DeviceIdentity, DeviceJob, JobSourceError, JobTag, JobTicket,
    PageData,
};

use crate::flaws::{with_flaws, Flaws};
use crate::testing::drain_encoder;
use crate::testing::toy::*;
use crate::*;

const SEED: u64 = 0x0D10_0009;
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

fn job(height: u32) -> ScriptedJob {
    let page = Raster::new(
        RasterSpec::mono(TOY_WIDTH_PX, height, TOY_DPI),
        RasterLimits::DEFAULT,
    )
    .unwrap();
    ScriptedJob::new(JobTag::new("t").unwrap(), vec![page.clone(), page])
}

/// An encoder for two pages that declare `height` rows.
fn encoder(height: u32, copies: u16) -> ToyEncoder {
    let id = DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: BoundedText::cut("2-1"),
    });
    let mut d = ToyDialect::default();
    let media = d.capabilities(&id).media.resolved.remove(0);
    let tag = JobTag::new("t").unwrap();
    let specs = [RasterSpec::mono(TOY_WIDTH_PX, height, TOY_DPI); 2];
    let header = JobHeader {
        tag: &tag,
        page_count: 2,
        page_specs: &specs,
    };
    let ticket = JobTicket {
        copies,
        ..JobTicket::default()
    };
    d.begin_job(&header, &media, &ticket).unwrap()
}

fn sizes(rng: &mut SplitMix64) -> Vec<usize> {
    (0..1 + rng.bounded(4))
        .map(|_| MIN_CHUNK + rng.bounded(1_500) as usize)
        .collect()
}

fn replies(rng: &mut SplitMix64) -> (usize, Vec<[u8; TOY_REPLY_BYTES]>) {
    let chunk = 1 + rng.bounded(20) as usize;
    let all = (0..1 + rng.bounded(5))
        .map(|_| toy_reply(TOY_MODEL, rng.bounded(10) as u8, 0, TOY_WIDTH_MM))
        .collect();
    (chunk, all)
}

#[test]
fn di_p1_job_bytes_do_not_depend_on_buffer_sizes() {
    #[allow(clippy::ptr_arg)]
    fn prop(sizes: &Vec<usize>) -> bool {
        let one = drain_encoder(&mut encoder(40, 1), &mut job(40), &[MIN_CHUNK << 8]);
        let cut = drain_encoder(&mut encoder(40, 1), &mut job(40), sizes);
        cut.is_some() && (one == cut || one.is_none())
    }
    holds_and_kills(
        sizes,
        prop,
        Flaws {
            row_restarts_per_call: true,
            ..Flaws::default()
        },
    );
}

#[test]
fn di_p2_any_chunking_yields_the_same_frames() {
    fn prop(input: &(usize, Vec<[u8; TOY_REPLY_BYTES]>)) -> bool {
        let (chunk, sent) = input;
        let mut d = ToyDialect::default();
        let (mut held, mut got) = (Vec::new(), Vec::new());
        for piece in sent.concat().chunks(*chunk.max(&1)) {
            held.extend_from_slice(piece);
            loop {
                let framed = d.frame_status(&held);
                if let Some(Ok(frame)) = framed.frame {
                    got.push(frame);
                }
                if framed.consumed == 0 {
                    break;
                }
                held.drain(..framed.consumed);
            }
        }
        got == *sent
    }
    holds_and_kills(
        replies,
        prop,
        Flaws {
            whole_frame_per_read: true,
            ..Flaws::default()
        },
    );
}

#[test]
fn di_p3_framing_stays_in_bounds_and_errors_consume() {
    #[allow(clippy::ptr_arg)]
    fn prop(bytes: &Vec<u8>) -> bool {
        let framed = ToyDialect::default().frame_status(bytes);
        framed.consumed <= bytes.len()
            && (!matches!(framed.frame, Some(Err(_))) || framed.consumed >= 1)
    }
    holds_and_kills(
        |rng| {
            (0..rng.bounded(20))
                .map(|_| rng.next_u64() as u8)
                .collect::<Vec<u8>>()
        },
        prop,
        Flaws {
            garbage_consumes_nothing: true,
            ..Flaws::default()
        },
    );
}

#[test]
fn di_p4_boundaries_fall_between_commands_and_mark_every_page() {
    fn prop(input: &(Vec<usize>, u16)) -> bool {
        let (sizes, copies) = input;
        let mut e = encoder(30, *copies);
        let mut j = job(30);
        let (mut all, mut ends) = (Vec::new(), Vec::new());
        for call in 0..1_000 {
            let mut out = vec![0; sizes[call % sizes.len()].max(MIN_CHUNK)];
            match e.next(&mut j, &mut out) {
                Ok(Emit::Bytes { len, boundary }) => {
                    all.extend_from_slice(&out[..len]);
                    ends.push((all.len(), boundary));
                }
                Ok(Emit::Done) => break,
                Err(_) => return false,
            }
        }
        let Some(commands) = toy_command_ends(&all) else {
            return false;
        };
        let pages = ends
            .iter()
            .filter(|(_, b)| matches!(b, Boundary::PageEnd { .. }))
            .count();
        pages == 2 * usize::from(*copies)
            && ends
                .iter()
                .all(|(at, b)| *b == Boundary::MidCommand || commands.contains(at))
    }
    holds_and_kills(
        |rng| (sizes(rng), 1 + rng.bounded(3) as u16),
        prop,
        Flaws {
            page_end_marked_command: true,
            ..Flaws::default()
        },
    );
}

#[test]
fn di_p5_no_query_in_a_phase_the_model_forbids() {
    fn prop(input: &(bool, bool, bool)) -> bool {
        let (idle, busy, in_job) = *input;
        let mut model = ToyDialect::REPORTED;
        model.poll_idle = idle;
        model.poll_busy = busy;
        let mut d = ToyDialect::new(model);
        let id = DeviceIdentity::new(DeviceAddress::Usb {
            bus_path: BoundedText::cut("2-1"),
        });
        let phase = if in_job {
            JobPhase::Sending { page: 0 }
        } else {
            JobPhase::Idle
        };
        let asked = d.status_request(&id, phase, &mut [0; MIN_CHUNK]).is_some();
        let again = d.status_request(&id, phase, &mut [0; MIN_CHUNK]).is_some();
        asked == (if in_job { busy } else { idle }) && !again
    }
    holds_and_kills(
        |rng| {
            let bits = rng.next_u64();
            (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0)
        },
        prop,
        Flaws {
            asks_in_any_phase: true,
            ..Flaws::default()
        },
    );
}

#[test]
fn di_p6_a_failed_encoder_never_writes_again() {
    fn prop(input: &(u32, usize)) -> bool {
        let (page, size) = *input;
        let mut e = encoder(20, 1);
        let mut bad = job(20);
        bad.fail_opening(page, JobFault::OpenFails);
        let mut out = vec![0; size];
        for _ in 0..1_000 {
            match e.next(&mut bad, &mut out) {
                Ok(Emit::Bytes { .. }) => {}
                Ok(Emit::Done) => return false,
                Err(first) => return e.next(&mut job(20), &mut out) == Err(first),
            }
        }
        false
    }
    holds_and_kills(
        |rng| {
            (
                rng.bounded(2) as u32,
                MIN_CHUNK + rng.bounded(1_000) as usize,
            )
        },
        prop,
        Flaws {
            failure_forgotten: true,
            ..Flaws::default()
        },
    );
}

#[test]
fn di_p7_a_page_with_other_than_the_accepted_rows_never_becomes_a_job() {
    fn prop(input: &(u32, u32)) -> bool {
        let (declared, given) = *input;
        /// Says `declared` rows and gives `given`.
        struct Lying(ScriptedJob, u32, u32);
        struct Rows(RasterSpec, u32);
        impl print_raster::RowSource for Rows {
            fn spec(&self) -> RasterSpec {
                self.0
            }
            fn next_row(&mut self, _: &mut [u8]) -> Result<bool, print_raster::RasterError> {
                let more = self.1 > 0;
                self.1 = self.1.saturating_sub(1);
                Ok(more)
            }
        }
        impl DeviceJob for Lying {
            fn tag(&self) -> &JobTag {
                self.0.tag()
            }
            fn page_count(&self) -> u32 {
                2
            }
            fn open_page(&mut self, _: u32) -> Result<PageData, JobSourceError> {
                let spec = RasterSpec::mono(TOY_WIDTH_PX, self.1, TOY_DPI);
                Ok(PageData::Rows(std::boxed::Box::new(Rows(spec, self.2))))
            }
        }
        let mut lying = Lying(job(declared), declared, given);
        let bytes = drain_encoder(&mut encoder(declared, 1), &mut lying, &[MIN_CHUNK]);
        bytes.is_some() == (declared == given)
    }
    holds_and_kills(
        |rng| (1 + rng.bounded(5) as u32, 1 + rng.bounded(5) as u32),
        prop,
        Flaws {
            leftover_rows_ignored: true,
            ..Flaws::default()
        },
    );
}

#[test]
fn di_p8_the_gate_accepts_only_the_expected_pages_and_lines() {
    fn prop(input: &(u32, u64)) -> bool {
        let (pages, lines) = *input;
        let bytes = drain_encoder(&mut encoder(2, 1), &mut job(2), &[MIN_CHUNK]).unwrap();
        let expect = Expectations {
            pages,
            raster_lines: Some(lines),
            loaded_width_mm: None,
        };
        let mut v = ToyGate.for_job(&expect).unwrap();
        let ok = v.push(&bytes).is_ok() && v.finish().is_ok();
        ok == (pages == 2 && lines == 4)
    }
    holds_and_kills(
        |rng| (1 + rng.bounded(3) as u32, 3 + rng.bounded(3)),
        prop,
        Flaws {
            expected_lines_ignored: true,
            ..Flaws::default()
        },
    );
}

#[test]
fn di_p9_an_error_the_dialect_does_not_know_is_still_an_error() {
    fn prop(input: &(u8, u8)) -> bool {
        let (code, errors) = *input;
        let reply = toy_reply(TOY_MODEL, code, errors, TOY_WIDTH_MM);
        let report = ToyDialect::default().interpret(&reply, JobPhase::Idle);
        errors & 0xF0 == 0
            || matches!(
                report.verdict,
                crate::Verdict::Error | crate::Verdict::Hold | crate::Verdict::Lost
            )
    }
    holds_and_kills(
        |rng| (rng.bounded(10) as u8, rng.next_u64() as u8),
        prop,
        Flaws {
            unknown_errors_ignored: true,
            ..Flaws::default()
        },
    );
}
