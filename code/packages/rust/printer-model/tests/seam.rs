//! The seam: PM-P8, the in-doubt latch of `ScriptedDevice`, the job fake's
//! fault matrix, and hostile MIME strings.

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::verdict::Verdict;
use mono_clock::Wait;
use print_raster::{collect, Raster, RasterError, RasterLimits, RasterSpec};
use printer_model::compact::{printer, printer_word, Observed};
use printer_model::testing::{Call, JobFault, Script, ScriptedDevice, ScriptedJob};
use printer_model::*;

fn page() -> Raster {
    let mut p = Raster::new(RasterSpec::mono(9, 3, 300), RasterLimits::DEFAULT).unwrap();
    p.fill_rect(1, 1, 3, 1, print_raster::Pixel::Mono(true))
        .unwrap();
    p
}

fn job() -> ScriptedJob {
    ScriptedJob::new(JobTag::new("t").unwrap(), vec![page()])
}

fn device() -> ScriptedDevice {
    let identity = DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: BoundedText::cut("1"),
    });
    let capabilities = PrinterCapabilities {
        inputs: vec![InputForm::Document(DocumentFormat::Pdf)],
        media: MediaSupport::default(),
        features: FeatureSet {
            cut: CutSupport::None,
            duplex: false,
            native_copies: 1,
            colors: vec![],
            qualities: vec![],
            cancel_while_printing: false,
        },
        status_model: StatusModel {
            unsolicited: false,
            poll_idle: true,
            poll_busy: false,
            completion: Completion::None,
            page_flow: PageFlow::Stream,
        },
    };
    ScriptedDevice::new(identity, capabilities)
}

fn pm_p8(mime: fn(&DocumentFormat) -> String) -> Verdict {
    let options = PbtOptions {
        num_tests: 500,
        max_retries: 100,
        max_shrink_steps: 50,
        is_ci: true,
    };
    check_property(
        0x0D10_0008,
        &options,
        |rng| {
            Ok(match rng.bounded(8) {
                0 => DocumentFormat::Pdf,
                1 => DocumentFormat::PostScript,
                2 => DocumentFormat::PwgRaster,
                3 => DocumentFormat::Urf,
                4 => DocumentFormat::Pcl,
                5 => DocumentFormat::Zpl,
                6 => DocumentFormat::EscPos,
                _ => DocumentFormat::Other(BoundedText::cut(&format!("x/{}", rng.bounded(99)))),
            })
        },
        move |f| DocumentFormat::from_mime(&mime(f)).as_ref() == Some(f),
        |v, _| (v, 0),
    )
}

#[test]
fn pm_p8_mime_round_trips() {
    assert_eq!(pm_p8(|f| f.mime().to_string()), Verdict::Pass);
    // Mutant: two variants share a string.
    assert_ne!(
        pm_p8(|f| match f {
            DocumentFormat::Urf => "image/pwg-raster".into(),
            other => other.mime().to_string(),
        }),
        Verdict::Pass
    );
    assert_eq!(DocumentFormat::from_mime(""), None);
    assert_eq!(DocumentFormat::from_mime(&"a".repeat(200)), None);
}

#[test]
fn the_scripted_device_keeps_the_in_doubt_latch() {
    let mut d = device();
    d.script(Script::Run(vec![(
        Step::Finished(JobOutcome::InDoubt(Doubt::Deadline)),
        vec![DeviceSignal::Resumed],
    )]));
    d.script(Script::Run(vec![]));
    let mut j = job();
    let ticket = JobTicket::default();
    d.start(&mut j, &ticket, Wait::NoWait).unwrap();
    assert_eq!(d.cancel(), Ok(CancelOutcome::TooLate));
    assert!(matches!(d.step(&mut j, Wait::NoWait), Step::Finished(_)));
    let mut seen = 0;
    d.drain_events(&mut |_| seen += 1);
    assert_eq!(seen, 1);
    assert!(d.needs_acknowledgement());
    let refused = d.start(&mut j, &ticket, Wait::NoWait).unwrap_err();
    assert_eq!(refused.kind, FailureKind::PreviousJobInDoubt);
    d.acknowledge_in_doubt();
    d.start(&mut j, &ticket, Wait::NoWait).unwrap();
    // A job with no more script never finishes, without panicking.
    for _ in 0..10 {
        assert_eq!(d.step(&mut j, Wait::NoWait), Step::Working);
    }
    assert!(d.calls().contains(&Call::Acknowledge));
}

#[test]
fn the_scripted_device_answers_and_refuses() {
    let mut d = device();
    assert_eq!(d.status(Wait::NoWait), Err(DeviceError::Timeout));
    d.answer_status(Ok(PrinterStatus::default()));
    d.answer_reconcile(Err(DeviceError::Disconnected));
    assert!(d.status(Wait::NoWait).is_ok());
    let tag = JobTag::new("t").unwrap();
    assert_eq!(
        d.reconcile(&tag, Wait::NoWait),
        Err(DeviceError::Disconnected)
    );
    assert_eq!(d.reconcile(&tag, Wait::NoWait), Ok(Reconcile::Unknown));
    assert_eq!(d.cancel(), Ok(CancelOutcome::NoJob));
    let mut j = job();
    assert_eq!(d.step(&mut j, Wait::NoWait), Step::Idle);
    let refusal = StartError::before_effect(FailureKind::WrongMedia, None);
    d.script(Script::Refuse(refusal.clone()));
    let ticket = JobTicket::default();
    assert_eq!(d.start(&mut j, &ticket, Wait::NoWait), Err(refusal));
    assert_eq!(
        d.start(&mut j, &ticket, Wait::NoWait).unwrap_err().kind,
        FailureKind::Unreachable
    );
}

fn read(j: &mut ScriptedJob) -> Result<Raster, Option<RasterError>> {
    match j.open_page(0) {
        Ok(PageData::Rows(mut rows)) => collect(rows.as_mut(), RasterLimits::DEFAULT).map_err(Some),
        _ => Err(None),
    }
}

/// Every job-source fault: typed, and the next opening is whole again.
#[test]
fn job_fault_matrix() {
    let cases = [
        (JobFault::OpenFails, None),
        (
            JobFault::RowFails { row: 1 },
            Some(RasterError::Producer("scripted failure")),
        ),
        (
            JobFault::EndsEarly { row: 1 },
            Some(RasterError::EndedEarly { rows: 1 }),
        ),
    ];
    for (fault, want) in cases {
        let mut j = job();
        j.fail_opening(0, fault);
        assert_eq!(read(&mut j), Err(want), "{fault:?}");
        assert_eq!(read(&mut j), Ok(page()), "{fault:?}");
    }
    let mut j = job();
    j.fail_opening(0, JobFault::SpecChanges);
    assert_eq!(read(&mut j).unwrap().spec().height, 2);
    assert_eq!(read(&mut j), Ok(page()));
    assert!(matches!(j.open_page(9), Err(JobSourceError::NoSuchPage)));
    assert_eq!(j.pending(), 0);
}

#[test]
fn loaded_media_resolves_only_when_known() {
    let media = print_media::standard::continuous_roll(
        print_media::Hmm(6200),
        print_media::Hmm(1270),
        print_media::Hmm(100_000),
    );
    let resolved = print_media::ResolvedMedia {
        media: media.clone(),
        dpi_x: 300,
        dpi_y: 300,
        printable_width_px: 696,
        printable_height_px: None,
        min_length_px: 150,
        max_length_px: 11_811,
        offset_x_px: 18,
        offset_y_px: 35,
    };
    let mut support = MediaSupport {
        resolved: vec![resolved],
        ..MediaSupport::default()
    };
    assert!(support
        .resolve(&print_media::MediaRequest::Loaded)
        .is_empty());
    support.loaded = Some(media);
    assert_eq!(support.resolve(&print_media::MediaRequest::Loaded).len(), 1);
}

/// Every way a job can end, in the order the model names them.
fn outcomes() -> Vec<JobOutcome> {
    let progress = device_link::Progress::Exact(0);
    let link = device_link::LinkError::Disconnected;
    let doubts = [
        Doubt::Write {
            error: link,
            progress,
        },
        Doubt::Read(link),
        Doubt::NoCompletion,
        Doubt::BadStatus,
        Doubt::TurnedOff,
        Doubt::Deadline,
        Doubt::HeldByDevice,
        Doubt::JobSource,
        Doubt::Encoder,
    ];
    let kinds = [
        FailureKind::PreviousJobInDoubt,
        FailureKind::DeadlinePassed,
        FailureKind::Rejected(DialectRejection::EmptyPage),
        FailureKind::Unreachable,
        FailureKind::NotReady,
        FailureKind::WrongMedia,
        FailureKind::WrongModel,
        FailureKind::WrongMode(DeviceMode::MassStorage),
        FailureKind::JobSource,
        FailureKind::ReportedByDevice,
        FailureKind::Cancelled,
    ];
    let mut all = vec![JobOutcome::Printed, JobOutcome::Sent];
    all.extend(doubts.map(JobOutcome::InDoubt));
    all.extend(kinds.map(|k| JobOutcome::Failed(Failure::before_effect(k, None))));
    all
}

/// Starts and finishes one job that prints.
fn prints(d: &mut ScriptedDevice, j: &mut ScriptedJob) {
    d.script(Script::Run(vec![(
        Step::Finished(JobOutcome::Printed),
        vec![],
    )]));
    d.start(j, &JobTicket::default(), Wait::NoWait).unwrap();
    assert_eq!(d.step(j, Wait::NoWait), Step::Finished(JobOutcome::Printed));
}

/// Inject each outcome, see it once, and recover: only an in-doubt one needs
/// a person first.
#[test]
fn device_outcome_fault_matrix() {
    for outcome in outcomes() {
        let mut d = device();
        let mut j = job();
        let ticket = JobTicket::default();
        d.script(Script::Run(vec![(Step::Finished(outcome.clone()), vec![])]));
        d.start(&mut j, &ticket, Wait::NoWait).unwrap();
        assert_eq!(
            d.step(&mut j, Wait::NoWait),
            Step::Finished(outcome.clone())
        );
        assert_eq!(d.step(&mut j, Wait::NoWait), Step::Idle, "reported once");
        let doubt = matches!(outcome, JobOutcome::InDoubt(_));
        assert_eq!(d.needs_acknowledgement(), doubt, "{outcome:?}");
        if doubt {
            let refused = d.start(&mut j, &ticket, Wait::NoWait).unwrap_err();
            assert_eq!(refused.kind, FailureKind::PreviousJobInDoubt);
            assert!(!refused.effect_started);
            d.acknowledge_in_doubt();
        }
        prints(&mut d, &mut j);
    }
}

#[test]
fn a_refused_start_and_every_query_error_recover() {
    let errors = [
        DeviceError::Busy,
        DeviceError::Disconnected,
        DeviceError::Timeout,
        DeviceError::Protocol,
        DeviceError::Unsupported,
        DeviceError::Os(5),
    ];
    let tag = JobTag::new("t").unwrap();
    for error in errors {
        let mut d = device();
        d.answer_status(Err(error));
        d.answer_status(Ok(PrinterStatus::default()));
        d.answer_reconcile(Err(error));
        d.answer_reconcile(Ok(Reconcile::StillRunning));
        d.answer_cancel(Err(error));
        d.answer_cancel(Ok(CancelOutcome::Cancelled));
        assert_eq!(d.status(Wait::NoWait), Err(error));
        assert_eq!(d.status(Wait::NoWait), Ok(PrinterStatus::default()));
        assert_eq!(d.reconcile(&tag, Wait::NoWait), Err(error));
        assert_eq!(d.reconcile(&tag, Wait::NoWait), Ok(Reconcile::StillRunning));
        assert_eq!(d.cancel(), Err(error));
        d.script(Script::Run(vec![]));
        let mut j = job();
        d.start(&mut j, &JobTicket::default(), Wait::NoWait)
            .unwrap();
        assert_eq!(d.cancel(), Ok(CancelOutcome::Cancelled));
        assert_eq!(d.step(&mut j, Wait::NoWait), Step::Idle);
        prints(&mut d, &mut j);
    }
}

/// A page source that fails under a running device: before the first page it
/// is a failure with no effect, after it the job is in doubt.
#[test]
fn a_page_that_will_not_open_fails_or_leaves_doubt() {
    let done = |page| DeviceSignal::PageDone { page, copy: 0 };
    let ticket = JobTicket::default();
    for (opens_before, want) in [
        (
            0,
            JobOutcome::Failed(Failure::before_effect(FailureKind::JobSource, None)),
        ),
        (1, JobOutcome::InDoubt(Doubt::JobSource)),
    ] {
        let mut d = device();
        let mut j = ScriptedJob::new(JobTag::new("t").unwrap(), vec![page(), page()]);
        j.fail_opening(opens_before, JobFault::OpenFails);
        d.script(Script::Run(vec![
            (Step::Working, vec![done(0)]),
            (Step::Finished(JobOutcome::Printed), vec![done(1)]),
        ]));
        d.start(&mut j, &ticket, Wait::NoWait).unwrap();
        let mut last = d.step(&mut j, Wait::NoWait);
        if last == Step::Working {
            last = d.step(&mut j, Wait::NoWait);
        }
        assert_eq!(last, Step::Finished(want));
        assert!(d.calls().contains(&Call::PageOpened {
            page: opens_before,
            ok: false
        }));
        let mut signals = 0;
        d.drain_events(&mut |_| signals += 1);
        assert_eq!(signals, opens_before, "no page is reported done twice");
        d.acknowledge_in_doubt();
        prints(&mut d, &mut j);
    }
}

/// DIO09: every reason the fake can report sets a bit of the word, a query
/// that fails leaves the printer stale, and a good status clears both.
#[test]
fn injected_status_reaches_the_word_and_clears() {
    let word = |status: Option<&PrinterStatus>| {
        printer_word(&Observed {
            connected: true,
            status,
            ..Observed::default()
        })
    };
    let good = PrinterStatus {
        state: DeviceState::Idle,
        ..PrinterStatus::default()
    };
    let mut d = device();
    for kind in ReasonKind::ALL {
        let mut bad = good.clone();
        bad.reasons.insert(Reason {
            kind,
            severity: Severity::Error,
        });
        d.answer_status(Ok(bad));
        d.answer_status(Err(DeviceError::Timeout));
        d.answer_status(Ok(good.clone()));
        let faulted = word(d.status(Wait::NoWait).ok().as_ref());
        assert_ne!(faulted & printer::FAULTS, 0, "{kind:?}");
        assert_eq!(faulted & printer::READY, 0, "{kind:?}");
        let silent = word(d.status(Wait::NoWait).ok().as_ref());
        assert_eq!(silent, printer::CONNECTED | printer::STALE);
        let again = word(d.status(Wait::NoWait).ok().as_ref());
        assert_eq!(again, printer::CONNECTED | printer::READY);
    }
}

/// A link error keeps its meaning when a driver reports it as a device error.
#[test]
fn link_errors_map_to_device_errors() {
    use device_link::LinkError as L;
    for (link, device) in [
        (L::Busy, DeviceError::Busy),
        (L::Timeout, DeviceError::Timeout),
        (L::Disconnected, DeviceError::Disconnected),
        (L::Closed, DeviceError::Disconnected),
        (L::Os(7), DeviceError::Os(7)),
        (L::Unsupported, DeviceError::Unsupported),
        (L::AccessDenied, DeviceError::Unsupported),
        (L::Protocol, DeviceError::Protocol),
        (L::TooLarge, DeviceError::Protocol),
    ] {
        assert_eq!(DeviceError::from(link), device, "{link:?}");
    }
}

fn two_pages() -> ScriptedJob {
    ScriptedJob::new(JobTag::new("t").unwrap(), vec![page(), page()])
}

/// A cancel after the job has started moving cannot make it vanish: the
/// consumer is told, is latched, and cannot reprint by accident.
#[test]
fn a_cancel_after_a_step_has_an_outcome_and_latches() {
    let done = DeviceSignal::PageDone { page: 0, copy: 0 };
    for (signals, pages_completed) in [(vec![done], 1), (vec![], 0)] {
        let mut d = device();
        let mut j = two_pages();
        let ticket = JobTicket::default();
        d.script(Script::Run(vec![(Step::Working, signals)]));
        d.start(&mut j, &ticket, Wait::NoWait).unwrap();
        d.step(&mut j, Wait::NoWait);
        d.answer_cancel(Ok(CancelOutcome::Cancelled));
        assert_eq!(d.cancel(), Ok(CancelOutcome::Cancelled));
        assert!(d.needs_acknowledgement());
        let refused = d.start(&mut j, &ticket, Wait::NoWait).unwrap_err();
        assert_eq!(refused.kind, FailureKind::PreviousJobInDoubt);
        assert_eq!(
            d.step(&mut j, Wait::NoWait),
            Step::Finished(JobOutcome::Failed(Failure {
                kind: FailureKind::Cancelled,
                effect_started: true,
                pages_completed,
                status: None,
            }))
        );
        assert!(d.needs_acknowledgement(), "reporting does not acknowledge");
        d.acknowledge_in_doubt();
        prints(&mut d, &mut j);
    }
}

/// Once a step has run, or a page was done, a page that will not open leaves
/// the job in doubt, and pages already reported done stay reported.
#[test]
fn a_page_failure_after_any_step_or_page_is_in_doubt() {
    let done = |page| DeviceSignal::PageDone { page, copy: 0 };
    for (first, fail_after, done_seen) in [
        (vec![(Step::Working, vec![DeviceSignal::Resumed])], 0, 1),
        (vec![], 1, 1),
    ] {
        let mut d = device();
        let mut j = two_pages();
        j.fail_opening(fail_after, JobFault::OpenFails);
        let mut steps = first;
        let signals = if fail_after == 0 {
            vec![done(0)]
        } else {
            vec![done(0), done(1)]
        };
        steps.push((Step::Working, signals));
        let calls = steps.len();
        d.script(Script::Run(steps));
        d.start(&mut j, &JobTicket::default(), Wait::NoWait)
            .unwrap();
        let mut last = Step::Idle;
        for _ in 0..calls {
            last = d.step(&mut j, Wait::NoWait);
        }
        assert_eq!(last, Step::Finished(JobOutcome::InDoubt(Doubt::JobSource)));
        let mut seen = 0;
        d.drain_events(&mut |_| seen += 1);
        assert_eq!(seen, done_seen);
        assert!(d.needs_acknowledgement());
    }
}

/// Learning through `reconcile` that a job is in doubt latches the device too.
#[test]
fn a_reconciled_doubt_latches() {
    let mut d = device();
    d.answer_reconcile(Ok(Reconcile::Finished(JobOutcome::InDoubt(
        Doubt::Deadline,
    ))));
    let tag = JobTag::new("t").unwrap();
    d.reconcile(&tag, Wait::NoWait).unwrap();
    assert!(d.needs_acknowledgement());
    d.acknowledge_in_doubt();
    prints(&mut d, &mut job());
}

/// Acknowledging before the cancel's outcome has been delivered does not count:
/// the outcome latches the device when it arrives.
#[test]
fn an_early_acknowledge_cannot_clear_a_cancels_latch() {
    let mut d = device();
    let mut j = job();
    let ticket = JobTicket::default();
    d.script(Script::Run(vec![(Step::Working, vec![])]));
    d.start(&mut j, &ticket, Wait::NoWait).unwrap();
    d.step(&mut j, Wait::NoWait);
    d.answer_cancel(Ok(CancelOutcome::Cancelled));
    d.cancel().unwrap();
    d.acknowledge_in_doubt();
    let early = d.start(&mut j, &ticket, Wait::NoWait).unwrap_err();
    assert_eq!(early.kind, FailureKind::NotReady, "not yet delivered");
    assert!(matches!(
        d.step(&mut j, Wait::NoWait),
        Step::Finished(JobOutcome::Failed(_))
    ));
    assert!(d.needs_acknowledgement());
    let refused = d.start(&mut j, &ticket, Wait::NoWait).unwrap_err();
    assert_eq!(refused.kind, FailureKind::PreviousJobInDoubt);
    d.acknowledge_in_doubt();
    prints(&mut d, &mut j);
}
