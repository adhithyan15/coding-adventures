//! The seam: PM-P8, the in-doubt latch of `ScriptedDevice`, the job fake's
//! fault matrix, and hostile MIME strings.

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::verdict::Verdict;
use mono_clock::Wait;
use print_raster::{collect, Raster, RasterError, RasterLimits, RasterSpec};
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
