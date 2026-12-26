//! Seeded simulation: random jobs, link faults and printer faults together.

mod common;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use common::*;
use device_link::fake::{LinkEffect, LinkOp};
use mono_clock::{SimClock, Wait};
use printer_model::*;

const CASES: u64 = 2_000;

/// The raster lines a 62 mm printer must receive for a page: column `x` of the
/// page is stream bit `707 - x` (PRN04), written here without the encoder.
/// `mirrored` is false only for the negative control.
fn expected_lines(page: &print_raster::Raster, mirrored: bool) -> Vec<Vec<u8>> {
    let spec = page.spec();
    (0..spec.height.max(150))
        .map(|y| {
            let mut line = vec![0u8; 90];
            for x in 0..spec.width {
                if page.get(x, y) == Some(print_raster::Pixel::Mono(true)) {
                    let bit = if mirrored { 707 - x } else { 12 + x };
                    line[(bit / 8) as usize] |= 0x80 >> (bit % 8);
                }
            }
            line
        })
        .collect()
}

/// SIM-6: the pages on paper are the job's pages, in order, once per copy.
fn paper_is_the_job(paper: &[Vec<Vec<u8>>], pages: u32, copies: u16, mirrored: bool) -> bool {
    let wanted = job_pages(pages);
    paper.len() == wanted.len() * usize::from(copies)
        && paper
            .iter()
            .zip(wanted.iter().cycle())
            .all(|(got, page)| *got == expected_lines(page, mirrored))
}

/// The same pages [`job`] builds.
fn job_pages(pages: u32) -> Vec<print_raster::Raster> {
    (0..pages).map(|i| page(i as u8 + 3, 696, 200)).collect()
}

fn link_plan(rng: &mut SplitMix64) -> Plan {
    let table = vec![
        (LinkOp::Write, LinkEffect::Timeout),
        (LinkOp::Write, LinkEffect::Partial { accept: 700 }),
        (LinkOp::Write, LinkEffect::Disconnect { after: 900 }),
        (LinkOp::Read, LinkEffect::ZeroLength),
        (LinkOp::Read, LinkEffect::Short { max: 3 }),
        (LinkOp::Read, LinkEffect::Disconnect { after: 8 }),
        (LinkOp::Read, LinkEffect::Busy),
    ];
    let rate = [0, 10, 60, 300][rng.bounded(4) as usize];
    Plan::random(rng.next_u64(), rate, table, 4)
}

fn printer_plan(rng: &mut SplitMix64) -> PrinterPlan {
    let table: Vec<(PrinterOp, PrinterEffect)> = [
        PrinterEffect::Silent,
        PrinterEffect::Garbage,
        PrinterEffect::Error(COVER_OPEN),
        PrinterEffect::Cooling,
        PrinterEffect::DropCompleted,
        PrinterEffect::DuplicateCompleted,
        PrinterEffect::DropReady,
        PrinterEffect::TurnedOff,
        PrinterEffect::PowerOff,
    ]
    .into_iter()
    .flat_map(|e| [(PrinterOp::Page, e), (PrinterOp::Query, e)])
    .collect();
    let rate = [0, 0, 100, 400][rng.bounded(4) as usize];
    PrinterPlan::random(rng.next_u64(), rate, table, 3)
}

#[test]
fn device_simulation() {
    let mut printed_cases = 0;
    let mut doubt_cases = 0;
    let mut calm_cases = 0;
    let mut checked_pages = 0;
    for seed in 0..CASES {
        let mut rng = SplitMix64::new(0x0D10_0051 ^ seed);
        let clock = SimClock::new();
        let link = link_plan(&mut rng);
        let faults = printer_plan(&mut rng);
        let clean = link.pending() == 0;
        let mut printer = ScriptedQl::new(&clock, link);
        printer.faults = faults;
        let mut s = session(printer, &clock);
        for _ in 0..1 + rng.bounded(2) {
            let pages = 1 + rng.bounded(3) as u32;
            let copies = 1 + rng.bounded(3) as u16;
            let printed_before = s.link().printed;
            let wire_before = s.link().link.written().len();
            let latched = s.needs_acknowledgement();
            let paper_before = s.link().paper.len();
            let got = run(&mut s, &mut job(pages), &ticket(copies));
            let made = s.link().printed - printed_before;
            let wanted = pages * u32::from(copies);
            assert!(made <= wanted, "SIM-3 seed {seed}");
            if latched {
                // SIM-5
                assert!(got.is_err(), "seed {seed}");
                assert_eq!(s.link().link.written().len(), wire_before, "seed {seed}");
            }
            match got.clone() {
                Ok(Some(JobOutcome::Printed)) => {
                    printed_cases += 1;
                    let paper = &s.link().paper[paper_before..];
                    assert!(
                        paper_is_the_job(paper, pages, copies, true),
                        "SIM-6 seed {seed}"
                    );
                    // Negative control: an unmirrored printer would be caught.
                    assert!(
                        !paper_is_the_job(paper, pages, copies, false),
                        "SIM-6 control seed {seed}"
                    );
                    checked_pages += paper.len();
                }
                Ok(Some(JobOutcome::Failed(ref f))) => {
                    assert!(made <= wanted, "seed {seed}");
                    assert!(made >= f.pages_completed, "SIM-4 seed {seed}");
                    assert!(f.pages_completed < wanted, "SIM-4 seed {seed}");
                }
                Ok(Some(JobOutcome::InDoubt(_))) => doubt_cases += 1,
                Err(_) => assert_eq!(made, 0, "seed {seed}"),
                Ok(Some(JobOutcome::Sent)) => panic!("Sent on a readable link, seed {seed}"),
                Ok(None) => panic!("SIM-2: did not finish, seed {seed}"),
            }
            // SIM-7, for a run with no fault at all.
            let calm = clean
                && s.link().faults.trace().iter().all(|t| !t.injected)
                && s.link().link.faults().trace().iter().all(|t| !t.injected);
            if calm && !latched {
                assert_eq!(got, Ok(Some(JobOutcome::Printed)), "SIM-7 seed {seed}");
                assert!(!s.needs_acknowledgement(), "SIM-7 seed {seed}");
                calm_cases += 1;
            }
            assert_eq!(s.step(&mut job(1), Wait::NoWait), Step::Idle);
        }
    }
    assert!(
        printed_cases > 200 && doubt_cases > 100 && calm_cases > 100 && checked_pages > 500,
        "{printed_cases} {doubt_cases} {calm_cases} {checked_pages}"
    );
}
