use neural_framework::paged_state::{
    Backing, Error, GroupRequest, GroupedError, GroupedPagedState, PageAddress, PagedState,
    Profile, PublicationError, Request, Update,
};
use std::{cell::RefCell, collections::BTreeMap, io, rc::Rc};

#[derive(Clone, Default)]
struct Memory(Rc<RefCell<Records>>);

#[derive(Default)]
struct Records {
    manifest: Option<Vec<u8>>,
    pages: BTreeMap<(u16, u64), Vec<u8>>,
    page_reads: Vec<(u16, usize)>,
    stage_writes: usize,
    fault: Fault,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Fault {
    #[default]
    None,
    ReadPage,
    OversizedManifestCount,
    Stage,
    StagePage(u16),
    RefusePublication,
    LoseBeforePublication,
    LoseAfterPublication,
}

fn injected() -> io::Error {
    io::Error::other("injected fault")
}

fn key(address: PageAddress) -> (u16, u64) {
    (address.page(), address.bank())
}

impl Backing for Memory {
    fn read_manifest(&mut self, into: &mut [u8]) -> io::Result<Option<usize>> {
        let records = self.0.borrow();
        if records.fault == Fault::OversizedManifestCount {
            return Ok(Some(into.len() + 1));
        }
        records
            .manifest
            .as_ref()
            .map(|bytes| {
                if bytes.len() > into.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "manifest extent",
                    ));
                }
                into[..bytes.len()].copy_from_slice(bytes);
                Ok(bytes.len())
            })
            .transpose()
    }

    fn read_page(
        &mut self,
        address: PageAddress,
        file_len: usize,
        into: &mut [u8],
    ) -> io::Result<()> {
        let mut records = self.0.borrow_mut();
        records.page_reads.push((address.page(), into.len()));
        let bytes = &records.pages[&key(address)];
        if records.fault == Fault::ReadPage {
            into[..1].copy_from_slice(&bytes[..1]);
            return Err(injected());
        }
        if bytes.len() != file_len {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "page extent"));
        }
        into.copy_from_slice(&bytes[..into.len()]);
        Ok(())
    }

    fn stage_page(&mut self, address: PageAddress, bytes: &[u8]) -> io::Result<()> {
        let mut records = self.0.borrow_mut();
        records.stage_writes += 1;
        if records.fault == Fault::Stage || records.fault == Fault::StagePage(address.page()) {
            records
                .pages
                .insert(key(address), bytes[..bytes.len() / 2].to_vec());
            return Err(injected());
        }
        records.pages.insert(key(address), bytes.to_vec());
        Ok(())
    }

    fn publish_manifest(&mut self, bytes: &[u8]) -> Result<(), PublicationError> {
        let mut records = self.0.borrow_mut();
        match records.fault {
            Fault::RefusePublication => Err(PublicationError::Refused(injected())),
            Fault::LoseBeforePublication => Err(PublicationError::Uncertain(injected())),
            Fault::LoseAfterPublication => {
                records.manifest = Some(bytes.to_vec());
                Err(PublicationError::Uncertain(injected()))
            }
            _ => {
                records.manifest = Some(bytes.to_vec());
                Ok(())
            }
        }
    }
}

fn profile() -> Profile {
    Profile {
        pages: 3,
        width: 2,
        training_id: [1; 32],
        dataset_id: [2; 32],
    }
}

fn create(backing: Memory) -> PagedState<Memory> {
    PagedState::initialize(backing, profile(), |page, w, m| {
        w.copy_from_slice(&[f64::from(page) + 1.0, -0.0]);
        m.copy_from_slice(&[0.0, f64::from_bits(1)]);
        Ok(())
    })
    .unwrap()
}

fn request(sequence: u64, page: u16) -> Request {
    Request {
        sequence,
        page,
        fingerprint: [sequence as u8; 32],
    }
}

#[test]
fn selected_read_update_and_duplicate_are_bounded() {
    let backing = Memory::default();
    let mut model = create(backing.clone());
    assert_eq!(model.cursor().unwrap(), 0);
    assert_eq!(backing.0.borrow().stage_writes, 3);
    assert_eq!(
        model
            .with_weights(2, |w| w.iter().map(|x| x.to_bits()).collect::<Vec<_>>())
            .unwrap(),
        [3.0f64.to_bits(), (-0.0f64).to_bits()]
    );
    assert_eq!(backing.0.borrow().page_reads, [(2, 40)]);

    let job = request(1, 1);
    assert_eq!(
        model
            .update(job, |w, m| {
                assert_eq!(w, [2.0, 0.0]);
                assert_eq!(m[1].to_bits(), 1);
                m[0] = 0.5;
                w[0] -= m[0];
                Ok(())
            })
            .unwrap(),
        Update::Committed
    );
    assert_eq!(backing.0.borrow().page_reads, [(2, 40), (1, 56)]);
    drop(model);

    let mut model = PagedState::open(backing.clone(), profile()).unwrap();
    assert_eq!(
        model
            .update(job, |_, _| panic!("duplicate page callback"))
            .unwrap(),
        Update::AlreadyCommitted
    );
    assert!(matches!(
        model.update(request(1, 0), |_, _| unreachable!()),
        Err(Error::Sequence)
    ));
    assert!(matches!(
        model.update(request(3, 1), |_, _| unreachable!()),
        Err(Error::Sequence)
    ));
    assert_eq!(backing.0.borrow().stage_writes, 4);
    assert_eq!(backing.0.borrow().page_reads, [(2, 40), (1, 56)]);
    assert_eq!(model.with_weights(1, |w| w[0]).unwrap(), 1.5);
    assert_eq!(model.with_weights(0, |w| w[0]).unwrap(), 1.0);
}

#[test]
fn refusal_and_partial_stage_keep_prior_page_and_allow_exact_retry() {
    for fault in [Fault::ReadPage, Fault::Stage, Fault::RefusePublication] {
        let backing = Memory::default();
        let mut model = create(backing.clone());
        let job = request(1, 1);
        let prior = backing.0.borrow().manifest.clone();
        backing.0.borrow_mut().fault = fault;
        let error = model
            .update(job, |w, m| {
                assert_eq!(m[0], 0.0);
                w[0] = 9.0;
                m[0] = 1.0;
                Ok(())
            })
            .unwrap_err();
        match fault {
            Fault::RefusePublication => assert!(matches!(error, Error::PublicationRefused(_))),
            _ => assert!(matches!(error, Error::Backing(_))),
        }
        backing.0.borrow_mut().fault = Fault::None;
        assert_eq!(backing.0.borrow().manifest, prior);
        assert_eq!(model.cursor().unwrap(), 0);
        assert_eq!(model.with_weights(1, |w| w[0]).unwrap(), 2.0);
        assert_eq!(
            model
                .update(job, |w, m| {
                    assert_eq!(m[0], 0.0);
                    w[0] = 3.0;
                    m[0] = 2.0;
                    Ok(())
                })
                .unwrap(),
            Update::Committed
        );
        assert_eq!(model.with_weights(1, |w| w[0]).unwrap(), 3.0);
    }
}

#[test]
fn unresolved_publication_latches_until_reopen() {
    for fault in [Fault::LoseBeforePublication, Fault::LoseAfterPublication] {
        let backing = Memory::default();
        let mut model = create(backing.clone());
        backing.0.borrow_mut().fault = fault;
        let job = request(1, 1);
        let apply = |w: &mut [f64], m: &mut [f64]| {
            assert_eq!(m[0], 0.0);
            w[0] = 3.0;
            m[0] = 2.0;
            Ok(())
        };
        assert!(matches!(
            model.update(job, apply),
            Err(Error::PublicationUncertain(_))
        ));
        let reads = backing.0.borrow().page_reads.len();
        assert!(matches!(
            model.with_weights(1, |_| unreachable!()),
            Err(Error::NeedsReopen)
        ));
        assert!(matches!(
            model.update(job, |_, _| unreachable!()),
            Err(Error::NeedsReopen)
        ));
        assert!(matches!(model.cursor(), Err(Error::NeedsReopen)));
        assert_eq!(backing.0.borrow().page_reads.len(), reads);
        drop(model);

        backing.0.borrow_mut().fault = Fault::None;
        let mut reopened = PagedState::open(backing.clone(), profile()).unwrap();
        let expected = match fault {
            Fault::LoseBeforePublication => Update::Committed,
            _ => Update::AlreadyCommitted,
        };
        assert_eq!(reopened.update(job, apply).unwrap(), expected);
        assert_eq!(reopened.cursor().unwrap(), 1);
        assert_eq!(reopened.with_weights(1, |w| w[0]).unwrap(), 3.0);
        assert_eq!(
            reopened
                .update(request(2, 1), |w, m| {
                    assert_eq!(m[0], 2.0);
                    w[0] += m[0];
                    Ok(())
                })
                .unwrap(),
            Update::Committed
        );
        assert_eq!(reopened.with_weights(1, |w| w[0]).unwrap(), 5.0);
    }
}

#[test]
fn no_candidate_is_published_after_failed_or_nonfinite_callbacks() {
    let backing = Memory::default();
    let mut model = create(backing.clone());
    let job = request(1, 0);
    assert!(matches!(
        model.update(job, |w, m| {
            w[0] = 2.0;
            m[0] = 3.0;
            Err("late numeric refusal")
        }),
        Err(Error::Callback("late numeric refusal"))
    ));
    assert!(matches!(
        model.update(job, |_, m| {
            m[1] = f64::NAN;
            Ok(())
        }),
        Err(Error::NonFinite)
    ));
    assert_eq!(backing.0.borrow().stage_writes, 3);
    assert_eq!(model.cursor().unwrap(), 0);
    assert_eq!(model.with_weights(0, |w| w[0]).unwrap(), 1.0);
    assert!(matches!(
        model.with_weights(3, |_| unreachable!()),
        Err(Error::PageIndex)
    ));
}

#[test]
fn profile_metadata_and_page_integrity_are_checked_before_callback() {
    let backing = Memory::default();
    let mut wrong = profile();
    wrong.width = 0;
    assert!(matches!(
        PagedState::initialize(backing.clone(), wrong, |_, _, _| unreachable!()),
        Err(Error::InvalidProfile)
    ));
    assert!(matches!(
        PagedState::open(backing.clone(), profile()),
        Err(Error::MissingManifest)
    ));
    let mut model = create(backing.clone());
    assert!(matches!(
        PagedState::initialize(backing.clone(), profile(), |_, _, _| unreachable!()),
        Err(Error::AlreadyInitialized)
    ));
    let other_data = Profile {
        dataset_id: [3; 32],
        ..profile()
    };
    let other_training = Profile {
        training_id: [4; 32],
        ..profile()
    };
    for wrong in [
        other_data,
        other_training,
        Profile {
            pages: 2,
            ..profile()
        },
    ] {
        assert!(matches!(
            PagedState::open(backing.clone(), wrong),
            Err(Error::ProfileMismatch)
        ));
    }
    assert!(backing.0.borrow().page_reads.is_empty());

    let original = backing.0.borrow().pages[&(0, 0)].clone();
    backing.0.borrow_mut().pages.get_mut(&(0, 0)).unwrap()[55] ^= 1;
    assert_eq!(model.with_weights(0, |w| w[0]).unwrap(), 1.0);
    assert!(matches!(
        model.update(request(1, 0), |_, _| unreachable!()),
        Err(Error::InvalidPage)
    ));
    backing
        .0
        .borrow_mut()
        .pages
        .insert((0, 0), original.clone());
    backing.0.borrow_mut().pages.get_mut(&(0, 0)).unwrap()[38] ^= 1;
    assert!(matches!(
        model.with_weights(0, |_| unreachable!()),
        Err(Error::InvalidPage)
    ));
    backing.0.borrow_mut().pages.insert((0, 0), original);
    backing.0.borrow_mut().pages.get_mut(&(0, 0)).unwrap().pop();
    assert!(matches!(
        model.with_weights(0, |_| unreachable!()),
        Err(Error::Backing(_))
    ));
}

#[test]
fn malformed_manifest_controls_cover_checksum_and_invariants() {
    use coding_adventures_sha256::sha256;
    let backing = Memory::default();
    create(backing.clone());
    let original = backing.0.borrow().manifest.clone().unwrap();
    assert_eq!(original.len(), 370);
    let test_corruption = |candidate| {
        backing.0.borrow_mut().manifest = Some(candidate);
        assert!(matches!(
            PagedState::open(backing.clone(), profile()),
            Err(Error::InvalidManifest)
        ));
    };
    for index in [0, 8, 11, 15, 23, 89, 95, 121, 122, 200, 369] {
        let mut candidate = original.clone();
        candidate[index] ^= 1;
        test_corruption(candidate);
    }
    test_corruption(original[..369].to_vec());
    backing.0.borrow_mut().fault = Fault::OversizedManifestCount;
    assert!(matches!(
        PagedState::open(backing.clone(), profile()),
        Err(Error::InvalidManifest)
    ));
    backing.0.borrow_mut().fault = Fault::None;
    let resign = |mut candidate: Vec<u8>| {
        let end = candidate.len() - 32;
        let digest = sha256(&candidate[..end]);
        candidate[end..].copy_from_slice(&digest);
        test_corruption(candidate);
    };
    for index in [0, 8, 11, 15, 23, 89, 95, 122] {
        let mut candidate = original.clone();
        candidate[index] ^= 1;
        resign(candidate);
    }
    let mut short_table = original.clone();
    short_table[10..12].copy_from_slice(&2u16.to_le_bytes());
    resign(short_table);
    let mut overflow = original.clone();
    overflow[122..130].copy_from_slice(&u64::MAX.to_le_bytes());
    overflow[194..202].copy_from_slice(&1u64.to_le_bytes());
    resign(overflow);
    let mut last_page_without_update = original.clone();
    last_page_without_update[16..24].copy_from_slice(&1u64.to_le_bytes());
    last_page_without_update[88..90].copy_from_slice(&1u16.to_le_bytes());
    last_page_without_update[122..130].copy_from_slice(&1u64.to_le_bytes());
    resign(last_page_without_update);
    assert!(backing.0.borrow().page_reads.is_empty());
}

#[test]
fn generated_schedules_match_an_eager_momentum_reference_after_each_restart() {
    for schedule in 0..64u64 {
        let backing = Memory::default();
        let mut model = create(backing.clone());
        let mut reference = [[(0.0, 0.0); 2]; 3];
        for (page, row) in reference.iter_mut().enumerate() {
            *row = [(page as f64 + 1.0, 0.0), (-0.0, f64::from_bits(1))];
        }
        for sequence in 1..=16 {
            let page = ((schedule * 5 + sequence * (schedule + 3)) % 3) as u16;
            let gradient = (((schedule ^ sequence) % 8) as f64 - 4.0) * 0.125;
            let selected = &mut reference[usize::from(page)][0];
            let next_m = (selected.1 + gradient) * 0.5;
            *selected = (selected.0 - next_m, next_m);
            let job = request(sequence, page);
            model
                .update(job, |w, m| {
                    m[0] = 0.5 * m[0] + 0.5 * gradient;
                    w[0] -= m[0];
                    Ok(())
                })
                .unwrap();
            drop(model);
            model = PagedState::open(backing.clone(), profile()).unwrap();
            assert_eq!(model.cursor().unwrap(), sequence);
            assert_eq!(
                model.update(job, |_, _| unreachable!()).unwrap(),
                Update::AlreadyCommitted
            );
            for (index, row) in reference.iter().enumerate() {
                assert_eq!(
                    model
                        .with_weights(index as u16, |w| w[0].to_bits())
                        .unwrap(),
                    row[0].0.to_bits()
                );
            }
        }
        assert!(backing.0.borrow().pages.len() <= 6);
    }
}

#[test]
fn maximum_page_round_trips_with_untouched_float_payloads() {
    use neural_framework::paged_state::{MAX_PAGES, MAX_WIDTH};
    let backing = Memory::default();
    let maximum_page = Profile {
        width: MAX_WIDTH,
        pages: 1,
        ..profile()
    };
    let mut model =
        PagedState::initialize(backing.clone(), maximum_page, |_, weights, optimizer| {
            weights[0] = -0.0;
            weights[weights.len() - 1] = -f64::MAX;
            optimizer[optimizer.len() - 1] = f64::from_bits(1);
            Ok(())
        })
        .unwrap();
    model
        .update(request(1, 0), |w, m| {
            assert_eq!(m[m.len() - 1].to_bits(), 1);
            assert_eq!(w[0].to_bits(), (-0.0f64).to_bits());
            Ok(())
        })
        .unwrap();
    assert_eq!(
        model.with_weights(0, |w| w[w.len() - 1]).unwrap(),
        -f64::MAX
    );
    assert_eq!(
        backing.0.borrow().page_reads,
        [(0, 1_048_600), (0, 524_312)]
    );

    let max_count = Profile {
        width: 1,
        pages: MAX_PAGES,
        ..profile()
    };
    let smaller = Memory::default();
    PagedState::initialize(smaller.clone(), max_count, |_, _, _| Ok(())).unwrap();
    assert_eq!(smaller.0.borrow().manifest.as_ref().unwrap().len(), 18_586);
    assert_eq!(
        PagedState::open(smaller, max_count)
            .unwrap()
            .cursor()
            .unwrap(),
        0
    );
}

#[test]
fn integrity_is_separate_from_numeric_validation() {
    use coding_adventures_sha256::sha256;
    let backing = Memory::default();
    let model = create(backing.clone());
    drop(model);
    {
        let mut records = backing.0.borrow_mut();
        let page = records.pages.get_mut(&(0, 0)).unwrap();
        page[24..32].copy_from_slice(&f64::INFINITY.to_le_bytes());
        let prefix = sha256(&page[..40]);
        let full = sha256(page);
        let manifest = records.manifest.as_mut().unwrap();
        manifest[130..162].copy_from_slice(&prefix);
        manifest[162..194].copy_from_slice(&full);
        let end = manifest.len() - 32;
        let digest = sha256(&manifest[..end]);
        manifest[end..].copy_from_slice(&digest);
    }
    let mut model = PagedState::open(backing, profile()).unwrap();
    assert!(matches!(
        model.with_weights(0, |_| unreachable!()),
        Err(Error::NonFinite)
    ));
    assert_eq!(model.cursor().unwrap(), 0);
}

#[test]
fn typed_errors_expose_reference_and_io_failure_diagnostics() {
    use std::error::Error as _;
    for (error, phrase, caused_by_io) in [
        (Error::InvalidProfile, "profile dimensions", false),
        (Error::ProfileMismatch, "profile does not match", false),
        (
            Error::InvalidManifest,
            "invalid paged-state manifest",
            false,
        ),
        (Error::InvalidPage, "invalid paged-state page", false),
        (Error::PageIndex, "page index", false),
        (Error::Sequence, "sequence or identity", false),
        (Error::NonFinite, "nonfinite", false),
        (Error::AlreadyInitialized, "already initialized", false),
        (Error::MissingManifest, "manifest is absent", false),
        (Error::Callback("training fault"), "training fault", false),
        (Error::Backing(injected()), "I/O failed", true),
        (
            Error::PublicationRefused(injected()),
            "publication refused",
            true,
        ),
        (
            Error::PublicationUncertain(injected()),
            "publication uncertain",
            true,
        ),
        (Error::NeedsReopen, "requires reopen", false),
    ] {
        assert!(error.to_string().contains(phrase));
        assert_eq!(error.source().is_some(), caused_by_io);
    }
}

#[test]
fn grouped_updates_lend_previous_pages_until_the_complete_roster_commits() {
    let backing = Memory::default();
    let mut model = GroupedPagedState::initialize(backing.clone(), profile(), |page, w, state| {
        w[0] = f64::from(page) + 1.0;
        state[0] = 0.5;
        Ok(())
    })
    .unwrap();
    let job = GroupRequest {
        sequence: 1,
        fingerprint: [9; 32],
    };
    assert_eq!(
        model
            .update_all(job, |group| {
                for expected in 0..3 {
                    group.transform_next(|page, weights, optimizer| {
                        assert_eq!(page, expected);
                        weights[0] -= optimizer[0];
                        optimizer[0] += 0.5;
                        Ok(())
                    })?;
                    assert_eq!(group.with_previous_weights(0, |weights| weights[0])?, 1.0);
                    assert_eq!(group.with_previous_weights(2, |weights| weights[0])?, 3.0);
                }
                Ok(())
            })
            .unwrap(),
        Update::Committed
    );
    assert_eq!(model.cursor().unwrap(), 1);
    assert_eq!(model.with_weights(0, |w| w[0]).unwrap(), 0.5);
    assert_eq!(model.with_weights(2, |w| w[0]).unwrap(), 2.5);
    drop(model);
    let mut resumed = GroupedPagedState::open(backing.clone(), profile()).unwrap();
    backing.0.borrow_mut().page_reads.clear();
    assert_eq!(
        resumed.update_all(job, |_| unreachable!()).unwrap(),
        Update::AlreadyCommitted
    );
    assert!(backing.0.borrow().page_reads.is_empty());
}

fn create_group(backing: Memory) -> GroupedPagedState<Memory> {
    GroupedPagedState::initialize(backing, profile(), |page, weights, momentum| {
        weights[0] = f64::from(page) + 1.0;
        weights[1] = -0.0;
        momentum[0] = 0.5;
        Ok(())
    })
    .unwrap()
}

fn group_job(sequence: u64) -> GroupRequest {
    GroupRequest {
        sequence,
        fingerprint: [sequence as u8; 32],
    }
}

fn advance_group(
    group: &mut neural_framework::paged_state::Group<'_, Memory>,
) -> Result<(), GroupedError> {
    for _ in 0..3 {
        group.transform_next(|_, weights, momentum| {
            weights[0] -= momentum[0];
            momentum[0] += 0.5;
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_torn_inactive_bank_and_a_caught_stage_error_preserve_the_previous_group() {
    let backing = Memory::default();
    let mut model = create_group(backing.clone());
    let prior = backing.0.borrow().manifest.clone();
    backing.0.borrow_mut().fault = Fault::StagePage(1);
    let job = group_job(1);
    assert!(matches!(
        model.update_all(job, |group| {
            group.transform_next(|_, w, _| {
                w[0] = 75.0;
                Ok(())
            })?;
            assert_eq!(group.with_previous_weights(0, |w| w[0])?, 1.0);
            assert!(matches!(
                group.transform_next(|_, w, _| {
                    w[0] = 80.0;
                    Ok(())
                }),
                Err(GroupedError::State(Error::Backing(_)))
            ));
            assert!(matches!(
                group.with_previous_weights(2, |_| unreachable!()),
                Err(GroupedError::Aborted)
            ));
            Ok(())
        }),
        Err(GroupedError::Aborted)
    ));
    let mut records = backing.0.borrow_mut();
    assert_eq!(records.manifest, prior);
    assert_eq!(records.pages[&(1, 1)].len(), 28);
    // Correct length still does not make the orphan a receipt.
    records.pages.insert((1, 1), vec![0xa5; 56]);
    records.fault = Fault::None;
    records.page_reads.clear();
    drop(records);
    assert_eq!(model.cursor().unwrap(), 0);
    assert_eq!(
        model.update_all(job, advance_group).unwrap(),
        Update::Committed
    );
    assert_eq!(backing.0.borrow().page_reads, [(0, 56), (1, 56), (2, 56)]);
    assert_eq!(model.with_weights(0, |w| w[0]).unwrap(), 0.5);
    assert_eq!(model.with_weights(1, |w| w[0]).unwrap(), 1.5);
}

#[test]
fn incomplete_excess_and_final_callback_refusals_never_publish() {
    let backing = Memory::default();
    let mut model = create_group(backing.clone());
    let previous = backing.0.borrow().manifest.clone();
    let job = group_job(1);
    assert!(matches!(
        model.update_all(job, |group| { group.transform_next(|_, _, _| Ok(())) }),
        Err(GroupedError::Incomplete {
            expected: 3,
            staged: 1
        })
    ));

    assert!(matches!(
        model.update_all(job, |group| {
            advance_group(group)?;
            let excess = group.transform_next(|_, _, _| unreachable!()).unwrap_err();
            assert!(matches!(excess, GroupedError::RosterComplete));
            assert!(excess.to_string().contains("complete roster"));
            Ok(())
        }),
        Err(GroupedError::Aborted)
    ));

    assert!(matches!(
        model.update_all(job, |group| {
            advance_group(group)?;
            Err(Error::Callback("final validation refused").into())
        }),
        Err(GroupedError::State(Error::Callback(
            "final validation refused"
        )))
    ));

    assert_eq!(backing.0.borrow().manifest, previous);
    assert_eq!(model.cursor().unwrap(), 0);
    assert_eq!(
        model.update_all(job, advance_group).unwrap(),
        Update::Committed
    );
}

#[test]
fn numeric_failure_and_caught_callback_unwind_latch_the_group() {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    let backing = Memory::default();
    let mut model = create_group(backing.clone());
    let prior = backing.0.borrow().manifest.clone();
    let job = group_job(1);
    assert!(matches!(
        model.update_all(job, |group| {
            let error = group
                .transform_next(|_, _, m| {
                    m[1] = f64::INFINITY;
                    Ok(())
                })
                .unwrap_err();
            assert!(matches!(error, GroupedError::State(Error::NonFinite)));
            assert!(matches!(
                group.transform_next(|_, _, _| unreachable!()),
                Err(GroupedError::Aborted)
            ));
            Ok(())
        }),
        Err(GroupedError::Aborted)
    ));
    assert!(matches!(
        model.update_all(job, |group| {
            let caught = catch_unwind(AssertUnwindSafe(|| {
                group.transform_next(|_, _, _| panic!("caught stage callback"))
            }));
            assert!(caught.is_err());
            Ok(())
        }),
        Err(GroupedError::Aborted)
    ));
    assert!(matches!(
        model.update_all(job, |group| {
            advance_group(group)?;
            let caught = catch_unwind(AssertUnwindSafe(|| {
                group.with_previous_weights(0, |_| {
                    panic!("caught previous weights callback");
                })
            }));
            assert!(caught.is_err());
            Ok(())
        }),
        Err(GroupedError::Aborted)
    ));
    assert_eq!(backing.0.borrow().manifest, prior);
    assert_eq!(
        model.update_all(job, advance_group).unwrap(),
        Update::Committed
    );
}

#[test]
fn grouped_publication_refusal_and_both_uncertain_outcomes_have_exact_retry() {
    let job = group_job(1);
    for fault in [
        Fault::RefusePublication,
        Fault::LoseBeforePublication,
        Fault::LoseAfterPublication,
    ] {
        let backing = Memory::default();
        let mut model = create_group(backing.clone());
        let prior = backing.0.borrow().manifest.clone();
        backing.0.borrow_mut().fault = fault;
        let result = model.update_all(job, advance_group);
        if fault == Fault::RefusePublication {
            assert!(matches!(
                result,
                Err(GroupedError::State(Error::PublicationRefused(_)))
            ));
            assert_eq!(model.cursor().unwrap(), 0);
            assert_eq!(backing.0.borrow().manifest, prior);
            backing.0.borrow_mut().fault = Fault::None;
            assert_eq!(
                model.update_all(job, advance_group).unwrap(),
                Update::Committed
            );
        } else {
            assert!(matches!(
                result,
                Err(GroupedError::State(Error::PublicationUncertain(_)))
            ));
            let reads = backing.0.borrow().page_reads.len();
            assert!(matches!(
                model.cursor(),
                Err(GroupedError::State(Error::NeedsReopen))
            ));
            assert!(matches!(
                model.with_weights(0, |_| unreachable!()),
                Err(GroupedError::State(Error::NeedsReopen))
            ));
            assert!(matches!(
                model.update_all(job, |_| unreachable!()),
                Err(GroupedError::State(Error::NeedsReopen))
            ));
            assert_eq!(backing.0.borrow().page_reads.len(), reads);
            drop(model);

            backing.0.borrow_mut().fault = Fault::None;
            model = GroupedPagedState::open(backing.clone(), profile()).unwrap();
            if fault == Fault::LoseAfterPublication {
                assert_eq!(model.cursor().unwrap(), 1);
                assert_eq!(
                    model.update_all(job, |_| unreachable!()).unwrap(),
                    Update::AlreadyCommitted
                );
                assert_eq!(backing.0.borrow().page_reads.len(), reads);
            } else {
                assert_eq!(model.cursor().unwrap(), 0);
                assert_eq!(
                    model.update_all(job, advance_group).unwrap(),
                    Update::Committed
                );
            }
        }
        assert_eq!(model.cursor().unwrap(), 1);
        assert_eq!(model.with_weights(1, |w| w[0]).unwrap(), 1.5);
        backing.0.borrow_mut().page_reads.clear();
        for wrong in [
            group_job(0),
            group_job(3),
            GroupRequest {
                fingerprint: [8; 32],
                ..job
            },
        ] {
            assert!(matches!(
                model.update_all(wrong, |_| unreachable!()),
                Err(GroupedError::State(Error::Sequence))
            ));
        }
        assert!(backing.0.borrow().page_reads.is_empty());
    }
}

fn rehash_manifest(bytes: &mut [u8]) {
    let payload_bytes = bytes.len() - 32;
    let digest = coding_adventures_sha256::sha256(&bytes[..payload_bytes]);
    bytes[payload_bytes..].copy_from_slice(&digest);
}

#[test]
fn v1_and_v2_require_separate_modes_and_reuse_the_same_page_format() {
    fn fill(page: u16, w: &mut [f64], m: &mut [f64]) -> Result<(), &'static str> {
        w[0] = f64::from(page) + 1.0;
        w[1] = -0.0;
        m[1] = f64::from_bits(1);
        Ok(())
    }
    let single = Memory::default();
    let grouped = Memory::default();
    drop(PagedState::initialize(single.clone(), profile(), fill).unwrap());
    let mut model = GroupedPagedState::initialize(grouped.clone(), profile(), fill).unwrap();
    assert_eq!(single.0.borrow().pages, grouped.0.borrow().pages);
    let single_raw = single.0.borrow().manifest.clone().unwrap();
    let group_raw = grouped.0.borrow().manifest.clone().unwrap();
    assert_eq!(single_raw.len(), group_raw.len());
    assert_eq!(&single_raw[8..10], &[1, 0]);
    assert_eq!(&group_raw[8..10], &[2, 0]);
    assert_eq!(&single_raw[10..338], &group_raw[10..338]);
    assert!(matches!(
        GroupedPagedState::open(single, profile()),
        Err(GroupedError::State(Error::InvalidManifest))
    ));
    assert!(matches!(
        PagedState::open(grouped.clone(), profile()),
        Err(Error::InvalidManifest)
    ));
    model.update_all(group_job(1), advance_group).unwrap();
    let committed = grouped.0.borrow().manifest.clone().unwrap();
    assert_eq!(&committed[88..90], &65_534u16.to_le_bytes());
    for row in committed[122..338].as_chunks::<72>().0 {
        assert_eq!(&row[..8], &1u64.to_le_bytes());
    }
    drop(model);
    for offset in [8, 16, 88, 122, 194, 266] {
        let mut invalid = committed.clone();
        invalid[offset] ^= 1;
        rehash_manifest(&mut invalid);
        grouped.0.borrow_mut().manifest = Some(invalid);
        assert!(matches!(
            GroupedPagedState::open(grouped.clone(), profile()),
            Err(GroupedError::State(Error::InvalidManifest))
        ));
    }

    // The grouped revision invariant allows the maximum cursor even when
    // the sum of three revisions would overflow the V1 reporting range.
    let mut limit = committed;
    limit[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
    for offset in [122, 194, 266] {
        limit[offset..offset + 8].copy_from_slice(&u64::MAX.to_le_bytes());
    }
    rehash_manifest(&mut limit);
    grouped.0.borrow_mut().manifest = Some(limit);
    grouped.0.borrow_mut().page_reads.clear();
    let mut model = GroupedPagedState::open(grouped.clone(), profile()).unwrap();
    assert_eq!(model.cursor().unwrap(), u64::MAX);
    assert_eq!(
        model
            .update_all(
                GroupRequest {
                    sequence: u64::MAX,
                    fingerprint: [1; 32]
                },
                |_| unreachable!()
            )
            .unwrap(),
        Update::AlreadyCommitted
    );
    assert!(matches!(
        model.update_all(group_job(0), |_| unreachable!()),
        Err(GroupedError::State(Error::Sequence))
    ));
    assert!(grouped.0.borrow().page_reads.is_empty());
}

#[test]
fn generated_grouped_updates_match_an_eager_dyadic_reference() {
    for schedule in 0..64 {
        let backing = Memory::default();
        let mut model = create_group(backing.clone());
        let mut expected = [1.0_f64, 2.0, 3.0];
        let mut momentum = [0.5; 3];
        for sequence in 1..=8 {
            let job = group_job(sequence);
            let previous = expected;
            let slope = ((schedule * 7 + sequence * 3) % 9) as f64 / 8.0;
            for page in 0..3 {
                momentum[page] = (momentum[page] + slope * (page + 1) as f64) / 2.0;
                expected[page] -= momentum[page] / 4.0;
            }
            assert_eq!(
                model
                    .update_all(job, |group| {
                        for _ in 0..3 {
                            group.transform_next(|page, w, m| {
                                m[0] = m[0] * 0.5 + slope * (f64::from(page) + 1.0) * 0.5;
                                w[0] -= m[0] * 0.25;
                                Ok(())
                            })?;
                            assert_eq!(
                                group.with_previous_weights(0, |w| w[0].to_bits())?,
                                previous[0].to_bits()
                            );
                        }
                        Ok(())
                    })
                    .unwrap(),
                Update::Committed
            );
            drop(model);
            model = GroupedPagedState::open(backing.clone(), profile()).unwrap();
            assert_eq!(model.cursor().unwrap(), sequence);
            assert_eq!(
                model.update_all(job, |_| unreachable!()).unwrap(),
                Update::AlreadyCommitted
            );
            for (page, w) in expected.iter().enumerate() {
                assert_eq!(
                    model
                        .with_weights(page as u16, |values| values[0].to_bits())
                        .unwrap(),
                    w.to_bits()
                );
            }
        }
        assert_eq!(backing.0.borrow().pages.len(), 6);
    }
}

#[test]
fn grouped_diagnostics_expose_shape_and_backing_failures() {
    use std::error::Error as _;
    let error = GroupedError::Incomplete {
        expected: 2,
        staged: 1,
    };
    assert_eq!(error.to_string(), "group staged 1 of 2 pages");
    assert!(error.source().is_none());
    let error = GroupedError::Aborted;
    assert_eq!(error.to_string(), "group has aborted");
    let error = GroupedError::from(Error::Backing(injected()));
    assert!(error.to_string().contains("injected fault"));
    assert!(error.source().is_some());

    let backing = Memory::default();
    let mut model = create_group(backing.clone());
    assert!(matches!(
        model.update_all(group_job(1), |group| {
            assert!(matches!(
                group.with_previous_weights(3, |_| unreachable!()),
                Err(GroupedError::State(Error::PageIndex))
            ));
            Ok(())
        }),
        Err(GroupedError::Aborted)
    ));
    assert_eq!(model.cursor().unwrap(), 0);
}

#[test]
fn grouped_v2_requires_a_fresh_stage_for_every_page_after_refusal() {
    let selected_backing = Memory::default();
    let mut selected = create(selected_backing.clone());
    let writes = selected_backing.0.borrow().stage_writes;
    assert_eq!(
        selected
            .update(request(1, 0), |weights, _| {
                weights[0] -= 0.5;
                Ok(())
            })
            .unwrap(),
        Update::Committed
    );
    assert_eq!(selected_backing.0.borrow().stage_writes, writes + 1);
    assert_eq!(selected.cursor().unwrap(), 1);
    assert_eq!(selected.with_weights(0, |weights| weights[0]).unwrap(), 0.5);
    assert_eq!(selected.with_weights(1, |weights| weights[0]).unwrap(), 2.0);
    assert_eq!(selected.with_weights(2, |weights| weights[0]).unwrap(), 3.0);

    let grouped_backing = Memory::default();
    let mut grouped = create_group(grouped_backing.clone());
    let previous_manifest = grouped_backing.0.borrow().manifest.clone();
    let job = group_job(1);

    // Complete bytes in an inactive bank confer no credit on a later attempt.
    assert!(matches!(
        grouped.update_all(job, |group| {
            advance_group(group)?;
            Err(Error::Callback("defer publication").into())
        }),
        Err(GroupedError::State(Error::Callback("defer publication")))
    ));
    assert_eq!(grouped_backing.0.borrow().manifest, previous_manifest);
    assert!((0..3).all(|page| grouped_backing.0.borrow().pages.contains_key(&(page, 1))));
    drop(grouped);

    let mut grouped = GroupedPagedState::open(grouped_backing.clone(), profile()).unwrap();
    let writes = grouped_backing.0.borrow().stage_writes;
    assert!(matches!(
        grouped.update_all(job, |group| {
            group.transform_next(|page, weights, _| {
                assert_eq!(page, 0);
                weights[0] -= 0.5;
                Ok(())
            })?;
            for (page, expected) in [(1, 2.0), (2, 3.0)] {
                assert_eq!(
                    group.with_previous_weights(page, |weights| weights[0])?,
                    expected
                );
            }
            Ok(())
        }),
        Err(GroupedError::Incomplete {
            expected: 3,
            staged: 1,
        })
    ));
    assert_eq!(grouped_backing.0.borrow().stage_writes, writes + 1);
    assert_eq!(grouped_backing.0.borrow().manifest, previous_manifest);
    assert_eq!(grouped.cursor().unwrap(), 0);
    assert_eq!(grouped.with_weights(0, |weights| weights[0]).unwrap(), 1.0);

    assert_eq!(
        grouped.update_all(job, advance_group).unwrap(),
        Update::Committed
    );
    assert_eq!(grouped_backing.0.borrow().stage_writes, writes + 4);
    assert_eq!(grouped.cursor().unwrap(), 1);
}
