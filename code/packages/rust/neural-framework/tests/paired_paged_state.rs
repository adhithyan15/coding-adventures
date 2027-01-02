use coding_adventures_sha256::sha256;
use neural_framework::paged_state::{
    Backing, Error, PageAddress, PagedState, PairedPageDemand, PairedPagePhase, PairedPagedState,
    PairedProfile, PairedRequest, PairedUpdate, Profile, PublicationError, Request, Update,
};
use std::{cell::RefCell, collections::BTreeMap, io, rc::Rc};

#[derive(Clone, Default)]
struct Memory(Rc<RefCell<Store>>);

#[derive(Default)]
struct Store {
    manifest: Option<Vec<u8>>,
    banks: BTreeMap<(u16, u64), Vec<u8>>,
    visits: Vec<Visit>,
    publication: Publication,
    tear: Option<u16>,
}

#[derive(Debug, Eq, PartialEq)]
enum Visit {
    Read(u16, u64, usize),
    Stage(u16, u64, usize),
    Publish,
}

#[derive(Clone, Copy, Default)]
enum Publication {
    #[default]
    Normal,
    Refuse,
    LoseBefore,
    LoseAfter,
}

fn io_failure() -> io::Error {
    io::Error::other("injected backing failure")
}

impl Backing for Memory {
    fn read_manifest(&mut self, into: &mut [u8]) -> io::Result<Option<usize>> {
        let state = self.0.borrow();
        state
            .manifest
            .as_ref()
            .map(|manifest| {
                let region = into.get_mut(..manifest.len()).ok_or_else(io_failure)?;
                region.copy_from_slice(manifest);
                Ok(manifest.len())
            })
            .transpose()
    }

    fn read_page(
        &mut self,
        address: PageAddress,
        file_len: usize,
        into: &mut [u8],
    ) -> io::Result<()> {
        let mut state = self.0.borrow_mut();
        state
            .visits
            .push(Visit::Read(address.page(), address.revision(), into.len()));
        let bytes = state
            .banks
            .get(&(address.page(), address.bank()))
            .ok_or_else(io_failure)?;
        if bytes.len() != file_len {
            return Err(io_failure());
        }
        into.copy_from_slice(bytes.get(..into.len()).ok_or_else(io_failure)?);
        Ok(())
    }

    fn stage_page(&mut self, address: PageAddress, bytes: &[u8]) -> io::Result<()> {
        let mut state = self.0.borrow_mut();
        state.visits.push(Visit::Stage(
            address.page(),
            address.revision(),
            bytes.len(),
        ));
        let torn = state.tear == Some(address.page());
        let staged = if torn {
            &bytes[..bytes.len() / 2]
        } else {
            bytes
        };
        state
            .banks
            .insert((address.page(), address.bank()), staged.to_vec());
        if torn {
            Err(io_failure())
        } else {
            Ok(())
        }
    }

    fn publish_manifest(&mut self, bytes: &[u8]) -> Result<(), PublicationError> {
        let mut state = self.0.borrow_mut();
        state.visits.push(Visit::Publish);
        match state.publication {
            Publication::Refuse => return Err(PublicationError::Refused(io_failure())),
            Publication::LoseBefore => return Err(PublicationError::Uncertain(io_failure())),
            Publication::Normal | Publication::LoseAfter => state.manifest = Some(bytes.to_vec()),
        }
        if matches!(state.publication, Publication::LoseAfter) {
            Err(PublicationError::Uncertain(io_failure()))
        } else {
            Ok(())
        }
    }
}

fn profile() -> PairedProfile {
    PairedProfile {
        experts: 3,
        router_width: 12,
        expert_width: 13,
        training_id: [7; 32],
        dataset_id: [8; 32],
    }
}

fn request(sequence: u64) -> PairedRequest {
    PairedRequest {
        sequence,
        fingerprint: [sequence as u8; 32],
    }
}

fn initial(memory: Memory) -> PairedPagedState<Memory> {
    PairedPagedState::initialize(memory, profile(), |page, weights, momentum| {
        assert_eq!(weights.len(), if page == 0 { 12 } else { 13 });
        assert_eq!(weights.len(), momentum.len());
        weights[0] = 1.0 + f64::from(page);
        momentum[0] = 0.5;
        Ok(())
    })
    .unwrap()
}

fn advance(
    state: &mut PairedPagedState<Memory>,
    request: PairedRequest,
) -> Result<PairedUpdate, Error> {
    state.update_pair(
        request,
        |prior| Ok(if prior[0] > 0.0 { 2 } else { 3 }),
        |_, weights, momentum| {
            assert_eq!((weights.len(), momentum.len()), (12, 12));
            weights[0] = -weights[0];
            momentum[0] += 0.25;
            Ok(())
        },
        |page, weights, momentum| {
            assert_eq!((weights.len(), momentum.len()), (13, 13));
            assert!(page == 2 || page == 3);
            weights[0] += momentum[0];
            Ok(())
        },
    )
}

fn duplicate(
    state: &mut PairedPagedState<Memory>,
    request: PairedRequest,
) -> Result<PairedUpdate, Error> {
    state.update_pair(
        request,
        |_| unreachable!(),
        |_, _, _| unreachable!(),
        |_, _, _| unreachable!(),
    )
}

#[test]
fn selecting_prior_router_stages_only_one_expert_and_remembers_it_after_restart() {
    let memory = Memory::default();
    let mut state = initial(memory.clone());
    memory.0.borrow_mut().visits.clear();
    let untouched = memory.0.borrow().banks[&(1, 0)].clone();
    assert_eq!(
        advance(&mut state, request(1)).unwrap(),
        PairedUpdate {
            outcome: Update::Committed,
            expert: 2
        }
    );
    assert_eq!(
        memory.0.borrow().visits,
        [
            Visit::Read(0, 0, 216),
            Visit::Stage(0, 1, 216),
            Visit::Read(2, 0, 232),
            Visit::Stage(2, 1, 232),
            Visit::Publish,
        ]
    );
    assert_eq!(state.with_weights(0, |w| w[0]).unwrap(), -1.0);
    assert_eq!(state.with_weights(2, |w| w[0]).unwrap(), 3.5);
    drop(state);

    let mut state = PairedPagedState::open(memory.clone(), profile()).unwrap();
    memory.0.borrow_mut().visits.clear();
    assert_eq!(
        duplicate(&mut state, request(1)).unwrap(),
        PairedUpdate {
            outcome: Update::AlreadyCommitted,
            expert: 2
        }
    );
    assert!(memory.0.borrow().visits.is_empty());
    assert_eq!(
        advance(&mut state, request(2)).unwrap(),
        PairedUpdate {
            outcome: Update::Committed,
            expert: 3
        }
    );
    let store = memory.0.borrow();
    assert_eq!(
        store.visits,
        [
            Visit::Read(0, 1, 216),
            Visit::Stage(0, 2, 216),
            Visit::Read(3, 0, 232),
            Visit::Stage(3, 1, 232),
            Visit::Publish,
        ]
    );
    assert_eq!(store.banks[&(1, 0)], untouched);
    assert!(!store.banks.contains_key(&(1, 1)));
}

#[test]
fn refusal_torn_stage_and_numeric_fault_leave_the_committed_pair_intact() {
    let memory = Memory::default();
    let mut state = initial(memory.clone());
    let old = memory.0.borrow().manifest.clone();
    memory.0.borrow_mut().tear = Some(2);
    assert!(matches!(
        advance(&mut state, request(1)),
        Err(Error::Backing(_))
    ));
    memory.0.borrow_mut().tear = None;
    let bad_expert = state.update_pair(
        request(1),
        |_| Ok(2),
        |_, _, _| Ok(()),
        |_, w, _| {
            w[0] = f64::NAN;
            Ok(())
        },
    );
    assert!(matches!(bad_expert, Err(Error::NonFinite)));
    memory.0.borrow_mut().publication = Publication::Refuse;
    assert!(matches!(
        advance(&mut state, request(1)),
        Err(Error::PublicationRefused(_))
    ));
    assert_eq!(state.cursor().unwrap(), 0);
    assert_eq!(memory.0.borrow().manifest, old);
    assert_eq!(state.with_weights(0, |w| w[0]).unwrap(), 1.0);
    assert_eq!(state.with_weights(2, |w| w[0]).unwrap(), 3.0);
    memory.0.borrow_mut().publication = Publication::Normal;
    assert_eq!(advance(&mut state, request(1)).unwrap().expert, 2);
}

#[test]
fn uncertain_publication_resolves_against_authoritative_reopen() {
    for (mode, durable) in [
        (Publication::LoseBefore, false),
        (Publication::LoseAfter, true),
    ] {
        let memory = Memory::default();
        let mut state = initial(memory.clone());
        memory.0.borrow_mut().publication = mode;
        assert!(matches!(
            advance(&mut state, request(1)),
            Err(Error::PublicationUncertain(_))
        ));
        memory.0.borrow_mut().visits.clear();
        assert!(matches!(state.cursor(), Err(Error::NeedsReopen)));
        assert!(matches!(
            state.with_weights(0, |_| unreachable!()),
            Err(Error::NeedsReopen)
        ));
        assert!(matches!(
            duplicate(&mut state, request(1)),
            Err(Error::NeedsReopen)
        ));
        assert!(memory.0.borrow().visits.is_empty());
        drop(state);

        memory.0.borrow_mut().publication = Publication::Normal;
        let mut state = PairedPagedState::open(memory.clone(), profile()).unwrap();
        assert_eq!(state.cursor().unwrap(), u64::from(durable));
        let outcome = if durable {
            duplicate(&mut state, request(1))
        } else {
            advance(&mut state, request(1))
        }
        .unwrap();
        assert_eq!(outcome.expert, 2);
        assert_eq!(
            outcome.outcome,
            if durable {
                Update::AlreadyCommitted
            } else {
                Update::Committed
            }
        );
        if durable {
            assert!(memory.0.borrow().visits.is_empty());
        }
        assert_eq!(state.with_weights(2, |w| w[0]).unwrap(), 3.5);
    }
}

#[test]
fn wrong_profiles_requests_and_selected_roles_refuse_at_their_boundary() {
    let memory = Memory::default();
    for bad in [
        PairedProfile {
            experts: 0,
            ..profile()
        },
        PairedProfile {
            experts: 256,
            ..profile()
        },
        PairedProfile {
            router_width: 0,
            ..profile()
        },
        PairedProfile {
            expert_width: 65_537,
            ..profile()
        },
    ] {
        assert!(matches!(
            PairedPagedState::initialize(memory.clone(), bad, |_, _, _| unreachable!()),
            Err(Error::InvalidProfile)
        ));
    }
    assert!(matches!(
        PairedPagedState::open(memory.clone(), profile()),
        Err(Error::MissingManifest)
    ));
    let mut state = initial(memory.clone());
    assert!(matches!(
        PairedPagedState::initialize(memory.clone(), profile(), |_, _, _| unreachable!()),
        Err(Error::AlreadyInitialized)
    ));
    memory.0.borrow_mut().visits.clear();
    for mismatch in [
        PairedProfile {
            router_width: 13,
            ..profile()
        },
        PairedProfile {
            expert_width: 12,
            ..profile()
        },
    ] {
        assert!(matches!(
            PairedPagedState::open(memory.clone(), mismatch),
            Err(Error::ProfileMismatch)
        ));
    }
    assert!(matches!(
        duplicate(&mut state, request(0)),
        Err(Error::Sequence)
    ));
    assert!(matches!(
        duplicate(&mut state, request(2)),
        Err(Error::Sequence)
    ));
    assert!(matches!(
        state.with_weights(4, |_| unreachable!()),
        Err(Error::PageIndex)
    ));
    assert!(memory.0.borrow().visits.is_empty());
    for invalid in [0, 4] {
        let error = state.update_pair(
            request(1),
            |_| Ok(invalid),
            |_, _, _| unreachable!(),
            |_, _, _| unreachable!(),
        );
        assert!(matches!(error, Err(Error::PageIndex)));
    }
    assert_eq!(
        memory.0.borrow().visits,
        [Visit::Read(0, 0, 216), Visit::Read(0, 0, 216)]
    );
    assert_eq!(state.cursor().unwrap(), 0);
}

fn rehash(raw: &mut [u8]) {
    let trailing = raw.len() - 32;
    let digest = sha256(&raw[..trailing]);
    raw[trailing..].copy_from_slice(&digest);
}

#[test]
fn manifest_checks_independent_revision_sums_even_at_maximum_cursor() {
    const HEADER: usize = 126;
    const RECORD: usize = 72;
    let memory = Memory::default();
    drop(initial(memory.clone()));
    let mut raw = memory.0.borrow().manifest.clone().unwrap();
    assert_eq!(&raw[..10], b"NVSTATE1\x03\x00");
    raw[20..28].copy_from_slice(&u64::MAX.to_le_bytes());
    raw[92..94].copy_from_slice(&1_u16.to_le_bytes());
    raw[94..126].fill(9);
    raw[HEADER..HEADER + 8].copy_from_slice(&u64::MAX.to_le_bytes());
    raw[HEADER + RECORD..HEADER + RECORD + 8].copy_from_slice(&u64::MAX.to_le_bytes());
    rehash(&mut raw);
    memory.0.borrow_mut().manifest = Some(raw.clone());
    let mut state = PairedPagedState::open(memory.clone(), profile()).unwrap();
    assert_eq!(state.cursor().unwrap(), u64::MAX);
    memory.0.borrow_mut().visits.clear();
    assert_eq!(
        duplicate(
            &mut state,
            PairedRequest {
                sequence: u64::MAX,
                fingerprint: [9; 32]
            }
        )
        .unwrap()
        .expert,
        1
    );
    assert!(matches!(
        duplicate(
            &mut state,
            PairedRequest {
                sequence: u64::MAX,
                fingerprint: [8; 32]
            }
        ),
        Err(Error::Sequence)
    ));
    assert!(memory.0.borrow().visits.is_empty());
    drop(state);

    // A separately valid router revision cannot hide overflowing expert revisions.
    let mut overflow = raw.clone();
    overflow[HEADER + 2 * RECORD..HEADER + 2 * RECORD + 8].copy_from_slice(&1_u64.to_le_bytes());
    rehash(&mut overflow);
    memory.0.borrow_mut().manifest = Some(overflow);
    assert!(matches!(
        PairedPagedState::open(memory.clone(), profile()),
        Err(Error::InvalidManifest)
    ));
    let mut wrong_router = raw.clone();
    wrong_router[HEADER..HEADER + 8].copy_from_slice(&(u64::MAX - 1).to_le_bytes());
    rehash(&mut wrong_router);
    memory.0.borrow_mut().manifest = Some(wrong_router);
    assert!(matches!(
        PairedPagedState::open(memory.clone(), profile()),
        Err(Error::InvalidManifest)
    ));
    raw[92..94].copy_from_slice(&3_u16.to_le_bytes());
    rehash(&mut raw);
    memory.0.borrow_mut().manifest = Some(raw);
    assert!(matches!(
        PairedPagedState::open(memory.clone(), profile()),
        Err(Error::InvalidManifest)
    ));
}

#[test]
fn v1_golden_manifest_retains_initialized_and_selected_update_bytes() {
    let memory = Memory::default();
    let legacy = Profile {
        pages: 2,
        width: 2,
        training_id: [7; 32],
        dataset_id: [8; 32],
    };
    let mut state = PagedState::initialize(memory.clone(), legacy, |page, w, m| {
        w.copy_from_slice(&[1.0 + f64::from(page), -0.0]);
        m[0] = 0.5;
        Ok(())
    })
    .unwrap();
    let digest = || {
        sha256(memory.0.borrow().manifest.as_ref().unwrap())
            .map(|b| format!("{b:02x}"))
            .concat()
    };
    assert_eq!(
        digest(),
        "fa223a35951a752502fdc9707557c05d30dd01ce7e35b8afd9332d1bd230394f"
    );
    state
        .update(
            Request {
                sequence: 1,
                page: 1,
                fingerprint: [9; 32],
            },
            |w, _| {
                w[0] += 0.25;
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(
        digest(),
        "337a5b629c3d3f3885d3f236801a075c44cfa715e35e6bfa41311a719e6b09ce"
    );
    drop(state);
    assert!(matches!(
        PairedPagedState::open(memory.clone(), profile()),
        Err(Error::InvalidManifest)
    ));
    let paired = Memory::default();
    drop(initial(paired.clone()));
    assert!(matches!(
        PagedState::open(paired, legacy),
        Err(Error::InvalidManifest)
    ));
}

#[test]
fn maximal_roster_reopens_and_updates_the_last_expert_only() {
    let memory = Memory::default();
    let maximal = PairedProfile {
        experts: 255,
        router_width: 1,
        expert_width: 1,
        ..profile()
    };
    drop(
        PairedPagedState::initialize(memory.clone(), maximal, |page, weights, _| {
            weights[0] = f64::from(page);
            Ok(())
        })
        .unwrap(),
    );
    assert_eq!(
        memory.0.borrow().manifest.as_ref().unwrap().len(),
        126 + 72 * 256 + 32
    );
    let mut state = PairedPagedState::open(memory.clone(), maximal).unwrap();
    memory.0.borrow_mut().visits.clear();
    assert_eq!(
        state
            .update_pair(request(1), |_| Ok(255), |_, _, _| Ok(()), |_, _, _| Ok(()))
            .unwrap()
            .expert,
        255
    );
    assert_eq!(
        memory.0.borrow().visits,
        [
            Visit::Read(0, 0, 40),
            Visit::Stage(0, 1, 40),
            Visit::Read(255, 0, 40),
            Visit::Stage(255, 1, 40),
            Visit::Publish,
        ]
    );
}

#[test]
fn v3_refuses_malformed_headers_before_page_access() {
    let memory = Memory::default();
    drop(initial(memory.clone()));
    let raw = memory.0.borrow().manifest.clone().unwrap();
    let mut bad_digest = raw.clone();
    bad_digest[94] ^= 1;
    let mut bad_width = raw.clone();
    bad_width[12..16].fill(0);
    rehash(&mut bad_width);
    let mut bad_empty_identity = raw.clone();
    bad_empty_identity[94] = 1;
    rehash(&mut bad_empty_identity);
    let mut bad_extent = raw.clone();
    bad_extent.push(0);
    rehash(&mut bad_extent);
    memory.0.borrow_mut().visits.clear();
    for invalid in [
        raw[..12].to_vec(),
        bad_digest,
        bad_width,
        bad_empty_identity,
        bad_extent,
    ] {
        memory.0.borrow_mut().manifest = Some(invalid);
        assert!(matches!(
            PairedPagedState::open(memory.clone(), profile()),
            Err(Error::InvalidManifest)
        ));
    }
    assert!(memory.0.borrow().visits.is_empty());
}

#[test]
fn each_callback_can_refuse_without_publishing() {
    let memory = Memory::default();
    let mut state = initial(memory.clone());
    let previous = memory.0.borrow().manifest.clone();
    assert!(matches!(
        state.update_pair(
            request(1),
            |_| Err("select"),
            |_, _, _| unreachable!(),
            |_, _, _| unreachable!()
        ),
        Err(Error::Callback("select"))
    ));
    assert!(matches!(
        state.update_pair(
            request(1),
            |_| Ok(2),
            |_, _, _| Err("router"),
            |_, _, _| unreachable!()
        ),
        Err(Error::Callback("router"))
    ));
    assert!(matches!(
        state.update_pair(
            request(1),
            |_| Ok(2),
            |_, _, _| Ok(()),
            |_, _, _| Err("expert")
        ),
        Err(Error::Callback("expert"))
    ));
    assert_eq!(memory.0.borrow().manifest, previous);
    assert_eq!(state.cursor().unwrap(), 0);
    assert_eq!(advance(&mut state, request(1)).unwrap().expert, 2);
}

const ROUTER_DEMAND: PairedPageDemand = PairedPageDemand {
    phase: PairedPagePhase::Router,
    encoded_read_bytes: 216,
    encoded_stage_bytes: 216,
    page_buffer_bytes: 408,
};
const EXPERT_DEMAND: PairedPageDemand = PairedPageDemand {
    phase: PairedPagePhase::SelectedExpert(2),
    encoded_read_bytes: 232,
    encoded_stage_bytes: 232,
    page_buffer_bytes: 440,
};

fn within_cap(demand: PairedPageDemand, cap: usize) -> Result<(), &'static str> {
    if demand.page_buffer_bytes <= cap {
        Ok(())
    } else {
        Err("page quota")
    }
}

#[test]
fn admission_byte_boundaries_and_exact_fit_retry_preserve_authority() {
    let memory = Memory::default();
    let mut state = initial(memory.clone());
    let before_manifest = memory.0.borrow().manifest.clone();
    let before_banks = memory.0.borrow().banks.clone();
    let select = |weights: &[f64]| {
        assert_eq!(weights[0], 1.0);
        Ok(2)
    };
    for (cap, demand_count, expected_visits) in
        [(407, 1, vec![]), (439, 2, vec![Visit::Read(0, 0, 216)])]
    {
        memory.0.borrow_mut().visits.clear();
        let mut demands = Vec::new();
        assert!(matches!(
            state.update_pair_with_admission(
                request(1),
                |demand| {
                    demands.push(demand);
                    within_cap(demand, cap)
                },
                select,
                |_, _, _| unreachable!(),
                |_, _, _| unreachable!(),
            ),
            Err(Error::Callback("page quota"))
        ));
        assert_eq!(demands, [ROUTER_DEMAND, EXPERT_DEMAND][..demand_count]);
        assert_eq!(memory.0.borrow().visits, expected_visits);
        assert_eq!(memory.0.borrow().manifest, before_manifest);
        assert_eq!(memory.0.borrow().banks, before_banks);
        assert_eq!(state.cursor().unwrap(), 0);
        assert_eq!(state.with_weights(0, |weights| weights[0]).unwrap(), 1.0);
        assert_eq!(state.with_weights(2, |weights| weights[0]).unwrap(), 3.0);
    }

    memory.0.borrow_mut().visits.clear();
    let mut demands = Vec::new();
    let retry = state.update_pair_with_admission(
        request(1),
        |demand| {
            let visits = &memory.0.borrow().visits;
            match demand.phase {
                PairedPagePhase::Router => assert!(visits.is_empty()),
                PairedPagePhase::SelectedExpert(_) => assert_eq!(visits, &[Visit::Read(0, 0, 216)]),
            }
            demands.push(demand);
            within_cap(demand, 440)
        },
        select,
        |_, weights, momentum| {
            weights[0] = -weights[0];
            momentum[0] += 0.25;
            Ok(())
        },
        |expert, weights, momentum| {
            assert_eq!(expert, 2);
            weights[0] += momentum[0];
            Ok(())
        },
    );
    assert_eq!(demands, [ROUTER_DEMAND, EXPERT_DEMAND]);

    let control = Memory::default();
    let mut unconditional = initial(control.clone());
    control.0.borrow_mut().visits.clear();
    assert_eq!(
        retry.unwrap(),
        advance(&mut unconditional, request(1)).unwrap()
    );
    assert_eq!(memory.0.borrow().manifest, control.0.borrow().manifest);
    assert_eq!(memory.0.borrow().banks, control.0.borrow().banks);
    assert_eq!(memory.0.borrow().visits, control.0.borrow().visits);
}

#[test]
fn invalid_requests_duplicate_and_uncertain_handle_bypass_admission() {
    fn zero_quota(
        state: &mut PairedPagedState<Memory>,
        request: PairedRequest,
    ) -> Result<PairedUpdate, Error> {
        state.update_pair_with_admission(
            request,
            |demand| {
                assert_eq!(within_cap(demand, 0), Err("page quota"));
                panic!("zero-quota request must skip admission")
            },
            |_| unreachable!(),
            |_, _, _| unreachable!(),
            |_, _, _| unreachable!(),
        )
    }

    let memory = Memory::default();
    let mut state = initial(memory.clone());
    memory.0.borrow_mut().visits.clear();
    assert!(matches!(
        zero_quota(&mut state, request(2)),
        Err(Error::Sequence)
    ));
    assert!(memory.0.borrow().visits.is_empty());
    advance(&mut state, request(1)).unwrap();

    memory.0.borrow_mut().visits.clear();
    assert_eq!(
        zero_quota(&mut state, request(1)).unwrap(),
        PairedUpdate {
            outcome: Update::AlreadyCommitted,
            expert: 2,
        }
    );
    let other = PairedRequest {
        fingerprint: [9; 32],
        ..request(1)
    };
    assert!(matches!(
        zero_quota(&mut state, other),
        Err(Error::Sequence)
    ));
    assert!(memory.0.borrow().visits.is_empty());

    memory.0.borrow_mut().publication = Publication::LoseAfter;
    assert!(matches!(
        advance(&mut state, request(2)),
        Err(Error::PublicationUncertain(_))
    ));
    memory.0.borrow_mut().visits.clear();
    assert!(matches!(
        zero_quota(&mut state, request(2)),
        Err(Error::NeedsReopen)
    ));
    assert!(memory.0.borrow().visits.is_empty());
    drop(state);
    let mut state = PairedPagedState::open(memory.clone(), profile()).unwrap();
    assert_eq!(
        zero_quota(&mut state, request(2)).unwrap(),
        PairedUpdate {
            outcome: Update::AlreadyCommitted,
            expert: 3,
        }
    );
    assert!(memory.0.borrow().visits.is_empty());
}

#[test]
fn injected_reservation_and_execution_faults_preserve_authority() {
    let memory = Memory::default();
    let mut state = initial(memory.clone());
    memory.0.borrow_mut().visits.clear();
    let before = memory.0.borrow().manifest.clone();
    assert!(matches!(
        state.update_pair_with_admission(
            request(1),
            |_| Err("injected allocation reservation failure"),
            |_| unreachable!(),
            |_, _, _| unreachable!(),
            |_, _, _| unreachable!(),
        ),
        Err(Error::Callback("injected allocation reservation failure"))
    ));
    assert!(memory.0.borrow().visits.is_empty());

    assert!(matches!(
        state.update_pair_with_admission(
            request(1),
            |demand| {
                assert_eq!(demand, ROUTER_DEMAND);
                Ok(())
            },
            |_| Ok(0),
            |_, _, _| unreachable!(),
            |_, _, _| unreachable!(),
        ),
        Err(Error::PageIndex)
    ));
    assert_eq!(memory.0.borrow().visits, [Visit::Read(0, 0, 216)]);
    memory.0.borrow_mut().visits.clear();

    assert!(matches!(
        state.update_pair_with_admission(
            request(1),
            |demand| within_cap(demand, 440),
            |_| Ok(2),
            |_, weights, _| {
                weights[0] = 99.0;
                Ok(())
            },
            |_, weights, _| {
                weights[0] = 99.0;
                Err("injected expert executor failure")
            },
        ),
        Err(Error::Callback("injected expert executor failure"))
    ));
    assert_eq!(
        memory.0.borrow().visits,
        [
            Visit::Read(0, 0, 216),
            Visit::Stage(0, 1, 216),
            Visit::Read(2, 0, 232),
        ]
    );
    assert_eq!(memory.0.borrow().manifest, before);
    assert_eq!(state.cursor().unwrap(), 0);
    assert_eq!(state.with_weights(0, |weights| weights[0]).unwrap(), 1.0);
    assert_eq!(
        advance(&mut state, request(1)).unwrap().outcome,
        Update::Committed
    );
}
