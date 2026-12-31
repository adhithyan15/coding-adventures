use neural_framework::paged_state::{
    Backing, Error, PageAddress, PagedState, Profile, PublicationError, Request, Update,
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
        if records.fault == Fault::Stage {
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
    use neural_framework::paged_state::{GroupRequest, GroupedPagedState};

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
