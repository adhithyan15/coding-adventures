use super::{Batch, Submissions, MAX_PASSES, MAX_RETIRED_ALLOCATIONS, MAX_RETIRED_BYTES};
use std::{cell::RefCell, rc::Rc};

type Journal = Rc<RefCell<Vec<Vec<u32>>>>;

struct Recorder {
    passes: Vec<u32>,
    journal: Journal,
    bad_completion: bool,
}

impl Batch for Recorder {
    type Error = &'static str;

    fn finish(self) -> Result<(), Self::Error> {
        self.journal.borrow_mut().push(self.passes);
        if self.bad_completion {
            Err("failed completion")
        } else {
            Ok(())
        }
    }
}

fn begin(journal: &Journal) -> Recorder {
    Recorder {
        passes: Vec::new(),
        journal: journal.clone(),
        bad_completion: false,
    }
}

fn record(submissions: &mut Submissions<Recorder>, journal: &Journal, pass: u32) {
    submissions
        .encode(
            || Ok(begin(journal)),
            |batch| {
                batch.passes.push(pass);
                Ok(())
            },
        )
        .unwrap();
}

#[test]
fn partitions_long_runs_without_reordering() {
    for count in [
        MAX_PASSES - 1,
        MAX_PASSES,
        MAX_PASSES + 1,
        2 * MAX_PASSES,
        2 * MAX_PASSES + 1,
    ] {
        let journal = Journal::default();
        let mut submissions = Submissions::default();
        for pass in 0..count as u32 {
            record(&mut submissions, &journal, pass);
        }
        submissions.finish().unwrap();
        let journal = journal.borrow();
        let expected: Vec<_> = (0..count as u32).collect();
        assert_eq!(
            journal.as_slice(),
            expected.chunks(MAX_PASSES).collect::<Vec<_>>()
        );
    }
}

#[test]
fn caps_retired_bytes_and_does_not_fence_allocations_below_limit() {
    let journal = Journal::default();
    let mut submissions = Submissions::default();
    submissions.retire(usize::MAX).unwrap();
    record(&mut submissions, &journal, 1);
    submissions.retire(MAX_RETIRED_BYTES - 1).unwrap();
    record(&mut submissions, &journal, 2);
    submissions.retire(1).unwrap();
    assert!(journal.borrow().is_empty());

    submissions.retire(1).unwrap();
    assert_eq!(journal.borrow().as_slice(), &[vec![1, 2]]);
    record(&mut submissions, &journal, 3);
    submissions.finish().unwrap();
    assert_eq!(journal.borrow().as_slice(), &[vec![1, 2], vec![3]]);
}

#[test]
fn bounds_retired_allocation_count_even_with_zero_requested_bytes() {
    let journal = Journal::default();
    let mut submissions = Submissions::default();
    record(&mut submissions, &journal, 1);
    for _ in 0..MAX_RETIRED_ALLOCATIONS {
        submissions.retire(0).unwrap();
    }
    assert!(journal.borrow().is_empty());
    submissions.retire(0).unwrap();
    assert_eq!(journal.borrow().as_slice(), &[vec![1]]);
}

#[test]
fn drops_uncommitted_work_on_encode_failure_and_can_retry() {
    let journal = Journal::default();
    let mut submissions = Submissions::default();
    assert_eq!(
        submissions.encode(|| Err("begin failed"), |_| Ok(())),
        Err("begin failed")
    );
    record(&mut submissions, &journal, 1);
    assert_eq!(
        submissions.encode(
            || Ok(begin(&journal)),
            |batch| {
                batch.passes.push(2);
                Err("encode failed")
            }
        ),
        Err("encode failed")
    );
    submissions.finish().unwrap();
    assert!(journal.borrow().is_empty());

    record(&mut submissions, &journal, 3);
    submissions.finish().unwrap();
    assert_eq!(journal.borrow().as_slice(), &[vec![3]]);
}

#[test]
fn forwards_a_failed_completion_without_replay_and_can_retry() {
    let journal = Journal::default();
    let mut submissions = Submissions::default();
    submissions
        .encode(
            || Ok(begin(&journal)),
            |batch| {
                batch.passes.push(1);
                batch.bad_completion = true;
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(submissions.finish(), Err("failed completion"));
    submissions.finish().unwrap();
    assert_eq!(journal.borrow().as_slice(), &[vec![1]]);

    record(&mut submissions, &journal, 2);
    submissions.finish().unwrap();
    assert_eq!(journal.borrow().as_slice(), &[vec![1], vec![2]]);
}
