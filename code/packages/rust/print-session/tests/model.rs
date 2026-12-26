//! Differential test: the session against a reference model of what it should
//! say, over the toy printer (PRN05, "Differential model").
//!
//! The model is a few dozen lines written from the specification's tables. It shares
//! no code and no state with the engine: it looks only at what the printer is
//! scripted to do.

mod toy_printer;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use device_link::{Direction, LinkError};
use mono_clock::SimClock;
use printer_dialect::testing::toy::{COVER_OPEN, MEDIA_JAM, MEDIA_OUT};
use printer_model::*;
use toy_printer::*;

#[derive(Debug, PartialEq, Eq)]
enum Expected {
    Refused(FailureKind),
    Printed,
    Sent,
    Failed { pages_completed: u32 },
    Doubt(Doubt),
}

#[derive(Clone, Debug)]
struct Case {
    completion: Completion,
    query: Query,
    /// One per output page (pages times copies).
    script: Vec<Page>,
    pages: u32,
    copies: u16,
}

/// What should be said, and how many pages should be on paper.
fn reference(case: &Case) -> (Expected, u32) {
    let refused = |k| (Expected::Refused(k), 0);
    match case.query {
        Query::Ok => {}
        Query::Silent | Query::Garbage | Query::PowerOff => {
            return refused(FailureKind::Unreachable)
        }
        Query::Errors(_) => return refused(FailureKind::NotReady),
        Query::OtherModel => return refused(FailureKind::WrongModel),
        Query::OtherWidth => return refused(FailureKind::WrongMedia),
    }
    let reports = case.completion == Completion::Reported;
    let total = case.script.len() as u32;
    let mut paper = 0;
    for (i, &page) in (0..).zip(&case.script) {
        let last = i + 1 == total;
        let done = if reports { i } else { 0 };
        let stop = match page {
            Page::Errors(_) => Some(Expected::Failed {
                pages_completed: done,
            }),
            Page::Hold => Some(Expected::Doubt(Doubt::HeldByDevice)),
            Page::Lost => Some(Expected::Doubt(Doubt::TurnedOff)),
            // Noticed even after the last page: the engine reads once more
            // before it believes the job is out.
            Page::Unplug => Some(Expected::Doubt(Doubt::Read(LinkError::Disconnected))),
            _ => None,
        };
        if let Some(stop) = stop {
            return (stop, paper);
        }
        paper += 1;
        if !reports {
            continue;
        }
        match page {
            Page::Silent => return (Expected::Doubt(Doubt::NoCompletion), paper),
            Page::Garbage => return (Expected::Doubt(Doubt::BadStatus), paper),
            Page::Duplicate => return (Expected::Doubt(Doubt::BadStatus), paper),
            Page::DropReady if !last => return (Expected::Doubt(Doubt::NoCompletion), paper),
            _ => {}
        }
    }
    if reports {
        (Expected::Printed, paper)
    } else {
        (Expected::Sent, paper)
    }
}

/// Runs the case on the real session and returns it in the model's words.
fn observed(case: &Case) -> (Expected, u32, Toy, SimClock) {
    let clock = SimClock::new();
    let mut printer = ToyPrinter::new(&clock, Direction::Bidirectional, case.completion);
    printer.queries.push_back(case.query);
    printer.pages.extend(case.script.iter().copied());
    let mut s = session(printer, &clock);
    let got = match run(&mut s, case.pages, case.copies) {
        Err(e) => {
            assert!(!e.effect_started, "{case:?}");
            Expected::Refused(e.kind)
        }
        Ok(Some(JobOutcome::Printed)) => Expected::Printed,
        Ok(Some(JobOutcome::Sent)) => Expected::Sent,
        Ok(Some(JobOutcome::Failed(f))) => Expected::Failed {
            pages_completed: f.pages_completed,
        },
        Ok(Some(JobOutcome::InDoubt(d))) => Expected::Doubt(d),
        Ok(None) => panic!("did not finish: {case:?}"),
    };
    let paper = s.link().printed();
    (got, paper, s, clock)
}

const PAGES: [Page; 13] = [
    Page::Ok,
    Page::Silent,
    Page::Garbage,
    Page::Cooling,
    Page::Duplicate,
    Page::DropReady,
    Page::Errors(COVER_OPEN),
    Page::Errors(MEDIA_OUT),
    Page::Errors(MEDIA_JAM),
    Page::Hold,
    Page::Lost,
    Page::Unplug,
    Page::Ok,
];

const QUERIES: [Query; 7] = [
    Query::Ok,
    Query::Silent,
    Query::Garbage,
    Query::Errors(COVER_OPEN),
    Query::OtherModel,
    Query::OtherWidth,
    Query::PowerOff,
];

fn compare(case: &Case, wrong: impl Fn(Expected) -> Expected) -> bool {
    let (want, paper) = reference(case);
    let (got, printed, mut s, clock) = observed(case);
    if (wrong(want), paper) != (got, printed) {
        return false;
    }
    // A printed byte stream is never repeated, and a job that left the paper
    // in an unknown state needs a person.
    let needs = s.needs_acknowledgement();
    let wire = s.link().link.written().len();
    let (got, ..) = observed(case);
    let sent_something = matches!(got, Expected::Failed { .. } | Expected::Doubt(_));
    assert_eq!(needs, sent_something, "{case:?}");
    if needs {
        assert!(run(&mut s, 1, 1).is_err(), "{case:?}");
        assert_eq!(s.link().link.written().len(), wire, "{case:?}");
    }
    // Recovery: a new link prints the same job.
    let mut again = fresh(&clock, Completion::Reported);
    assert_eq!(
        run(&mut again, case.pages, case.copies),
        Ok(Some(JobOutcome::Printed)),
        "{case:?}"
    );
    true
}

/// Every behaviour at every position of a three-page job, under every
/// completion model, and every query behaviour.
fn exhaustive() -> Vec<Case> {
    let mut cases = Vec::new();
    for completion in [
        Completion::Reported,
        Completion::InferredFromIdle,
        Completion::None,
    ] {
        for query in QUERIES {
            cases.push(Case {
                completion,
                query,
                script: vec![Page::Ok; 2],
                pages: 2,
                copies: 1,
            });
        }
        for page in PAGES {
            for at in 0..3 {
                let mut script = vec![Page::Ok; 3];
                script[at] = page;
                cases.push(Case {
                    completion,
                    query: Query::Ok,
                    script,
                    pages: 3,
                    copies: 1,
                });
            }
        }
    }
    cases
}

fn random(seed: u64) -> Case {
    let mut rng = SplitMix64::new(0x0D10_0055 ^ seed);
    let pages = 1 + rng.bounded(3) as u32;
    let copies = 1 + rng.bounded(2) as u16;
    let completion = [Completion::Reported, Completion::None][rng.bounded(2) as usize];
    let script = (0..pages * u32::from(copies))
        .map(|_| {
            if rng.bounded(3) == 0 {
                PAGES[rng.bounded(PAGES.len() as u64) as usize]
            } else {
                Page::Ok
            }
        })
        .collect();
    let query = if rng.bounded(10) == 0 {
        QUERIES[rng.bounded(QUERIES.len() as u64) as usize]
    } else {
        Query::Ok
    };
    Case {
        completion,
        query,
        script,
        pages,
        copies,
    }
}

#[test]
fn the_session_agrees_with_the_reference_model() {
    let cases = exhaustive().into_iter().chain((0..1_500).map(random));
    let mut kinds = [0u32; 5];
    for case in cases {
        assert!(compare(&case, |e| e), "{case:?}: {:?}", observed(&case).0);
        let kind = match reference(&case).0 {
            Expected::Refused(_) => 0,
            Expected::Printed => 1,
            Expected::Sent => 2,
            Expected::Failed { .. } => 3,
            Expected::Doubt(_) => 4,
        };
        kinds[kind] += 1;
    }
    // Every kind of ending was compared many times.
    assert!(kinds.iter().all(|&n| n > 30), "{kinds:?}");
}

/// Negative controls: a model that believed something else must disagree.
#[test]
fn a_wrong_model_is_noticed() {
    let mutants: [fn(Expected) -> Expected; 3] = [
        // Accepted bytes are proof of printing.
        |e| match e {
            Expected::Sent => Expected::Printed,
            e => e,
        },
        // A held job is a failed one.
        |e| match e {
            Expected::Doubt(Doubt::HeldByDevice) => Expected::Failed { pages_completed: 0 },
            e => e,
        },
        // A lost completion is a success.
        |e| match e {
            Expected::Doubt(Doubt::NoCompletion) => Expected::Printed,
            e => e,
        },
    ];
    for mutant in mutants {
        assert!(exhaustive().iter().any(|c| !compare(c, mutant)));
    }
}
