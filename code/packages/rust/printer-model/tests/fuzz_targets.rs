//! E4: the decoders of untrusted bytes. 200,000 cases each in release (the
//! specification asks for 10,000 at least), a tenth in debug.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use printer_model::compact::Frame;
use printer_model::media::{standard, MediaRequest};
use printer_model::{DeviceKey, DocumentFormat, JobTag, JobTicket, LabelId};

coding_adventures_test_bootstrap::install_counting_allocator!();

const CASES: usize = if cfg!(debug_assertions) {
    20_000
} else {
    200_000
};
const MAX_BYTES_PER_CASE: u64 = 64 * 1024;

fn campaign(
    name: &str,
    seed: u64,
    max_input_len: usize,
    seeds: &[Vec<u8>],
    target: impl Fn(&[u8], &mut dyn FnMut(usize)),
) {
    let options = FuzzOptions {
        max_iterations: CASES,
        seed,
        max_input_len,
        base_energy: 10,
    };
    let report = fuzz_target(seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                target(input, &mut |e| coverage.record_edge(e))
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec![name.into()],
            },
            Ok(()) if stats.is_none_or(|s| s.bytes_allocated > MAX_BYTES_PER_CASE) => {
                FuzzOutcome::Oom
            }
            Ok(()) => FuzzOutcome::Pass,
        }
    });
    assert_eq!(report.iterations, CASES);
    assert!(
        report.is_clean(),
        "{name}: crashes={} timeouts={} ooms={}",
        report.crashes.len(),
        report.timeouts,
        report.ooms
    );
}

#[test]
fn ticket_decode() {
    let mut plain = Vec::new();
    JobTicket::default().encode(&mut plain);
    let mut exact = Vec::new();
    let mut t = JobTicket {
        media: MediaRequest::Exact(standard::iso_a4()),
        ..JobTicket::default()
    };
    t.vendor.insert("k", b"v").unwrap();
    t.encode(&mut exact);
    campaign(
        "ticket",
        0x9207_00E1,
        128,
        &[plain, exact],
        |input, edge| match JobTicket::decode(input) {
            Ok(t) => {
                assert!(t.validate().is_ok());
                let mut again = Vec::new();
                t.encode(&mut again);
                assert_eq!(again, input, "not canonical");
                edge(1);
            }
            Err(_) => edge(2 + input.get(1).map_or(0, |&b| usize::from(b.min(4)))),
        },
    );
}

#[test]
fn label_parse() {
    let seeds = [b"J0000000000000".to_vec(), b"JFZZZZZZZZZZZZ".to_vec()];
    campaign("label", 0x9207_00E2, 20, &seeds, |input, edge| {
        let text = String::from_utf8_lossy(input);
        match LabelId::parse(&text) {
            Ok(id) => {
                assert_eq!(id.to_text().as_str(), text);
                edge(1);
            }
            Err(e) => edge(2 + e as usize),
        }
    });
}

#[test]
fn frame_decode() {
    let seeds = [
        vec![1, 0, 0, 0, 0, 0],
        vec![0x81, 3, 0, 0, 0, 1, 7, 3, 0, 0, 0, 4],
        vec![1, 0, 0, 0, 0, 2, 1, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0],
    ];
    campaign(
        "frame",
        0x9207_00E3,
        64,
        &seeds,
        |input, edge| match Frame::decode(input) {
            Ok(frame) => {
                let mut again = Vec::new();
                frame.encode(&mut again);
                assert_eq!(again.len(), input.len());
                assert_eq!(Frame::decode(&again), Ok(frame));
                edge(1);
            }
            Err(e) => edge(2 + e as usize),
        },
    );
}

/// The seam's text constructors, which take strings from a device or a store:
/// a MIME type, a job tag, a device key.
#[test]
fn seam_text() {
    let seeds: [Vec<u8>; 4] = [
        b"application/pdf".to_vec(),
        b"image/urf".to_vec(),
        b"job-1".to_vec(),
        vec![b'x'; 49],
    ];
    campaign("seam", 0x9207_00E4, 160, &seeds, |input, edge| {
        let _ = DeviceKey::new(input).map(|k| {
            assert_eq!(k.as_bytes(), input);
            edge(1);
        });
        let Ok(text) = std::str::from_utf8(input) else {
            return edge(2);
        };
        if let Some(format) = DocumentFormat::from_mime(text) {
            assert_eq!(format.mime(), text);
            assert_eq!(DocumentFormat::from_mime(format.mime()), Some(format));
            edge(3);
        }
        if let Ok(tag) = JobTag::new(text) {
            assert_eq!(tag.as_str(), text);
            edge(4);
        }
    });
}
