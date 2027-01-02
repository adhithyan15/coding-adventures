use neural_framework::paged_state::{
    Backing, Error, PageAddress, PagedState, Profile, PublicationError, Request, Update, MAX_WIDTH,
};
use std::{cell::RefCell, collections::BTreeMap, io, rc::Rc};

#[derive(Default)]
struct Records {
    manifest: Option<Vec<u8>>,
    banks: BTreeMap<(u16, u64), Vec<u8>>,
    reads: Vec<(u16, u64, usize, usize)>,
    fail_read: bool,
    lose_ack: bool,
    writes: usize,
}

#[derive(Clone, Default)]
struct Memory(Rc<RefCell<Records>>);

impl Backing for Memory {
    fn read_manifest(&mut self, buf: &mut [u8]) -> io::Result<Option<usize>> {
        Ok(self.0.borrow().manifest.as_ref().map(|raw| {
            buf[..raw.len()].copy_from_slice(raw);
            raw.len()
        }))
    }

    fn read_page(&mut self, address: PageAddress, full: usize, buf: &mut [u8]) -> io::Result<()> {
        let mut state = self.0.borrow_mut();
        state
            .reads
            .push((address.page(), address.revision(), full, buf.len()));
        let raw = &state.banks[&(address.page(), address.bank())];
        if state.fail_read {
            buf[0] = raw[0];
            return Err(io::Error::other("partial read"));
        }
        if raw.len() != full {
            return Err(io::Error::other("wrong extent"));
        }
        buf.copy_from_slice(&raw[..buf.len()]);
        Ok(())
    }

    fn stage_page(&mut self, address: PageAddress, bytes: &[u8]) -> io::Result<()> {
        let mut state = self.0.borrow_mut();
        state.writes += 1;
        state
            .banks
            .insert((address.page(), address.bank()), bytes.to_vec());
        Ok(())
    }

    fn publish_manifest(&mut self, bytes: &[u8]) -> Result<(), PublicationError> {
        let mut state = self.0.borrow_mut();
        state.writes += 1;
        state.manifest = Some(bytes.to_vec());
        if state.lose_ack {
            Err(PublicationError::Uncertain(io::Error::other("lost reply")))
        } else {
            Ok(())
        }
    }
}

fn profile(pages: u16, width: u32) -> Profile {
    Profile {
        pages,
        width,
        training_id: [7; 32],
        dataset_id: [8; 32],
    }
}

fn initialize(memory: &Memory, layout: Profile) -> PagedState<Memory> {
    PagedState::initialize(memory.clone(), layout, |page, w, state| {
        w[0] = f64::from(page) + 1.0;
        state[0] = -0.0;
        state[1] = f64::from_bits(1);
        Ok(())
    })
    .unwrap()
}

fn request() -> Request {
    Request {
        sequence: 1,
        page: 1,
        fingerprint: [9; 32],
    }
}

#[test]
fn reads_the_single_authoritative_revision_with_borrowed_binary64_words() {
    let memory = Memory::default();
    let mut store = initialize(&memory, profile(3, 4));
    assert_eq!(
        store
            .update(request(), |w, state| {
                w[0] += 4.0;
                state[2] = -1.25;
                Ok(())
            })
            .unwrap(),
        Update::Committed
    );
    let (manifest, banks, writes) = {
        let mut state = memory.0.borrow_mut();
        state.banks.get_mut(&(1, 0)).unwrap().truncate(1);
        state.banks.get_mut(&(2, 0)).unwrap().truncate(1);
        state.reads.clear();
        (state.manifest.clone(), state.banks.clone(), state.writes)
    };
    let result = store
        .with_state(1, |weights, optimizer| {
            assert_eq!(weights, [6.0, 0.0, 0.0, 0.0]);
            optimizer
                .iter()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>()
        })
        .unwrap();
    assert_eq!(result, [(-0.0_f64).to_bits(), 1, (-1.25_f64).to_bits(), 0]);
    assert_eq!(store.cursor().unwrap(), 1);
    assert_eq!(
        store.update(request(), |_, _| unreachable!()).unwrap(),
        Update::AlreadyCommitted
    );
    let state = memory.0.borrow();
    assert_eq!(state.reads, [(1, 1, 88, 88)]);
    assert_eq!(
        (state.manifest.clone(), state.banks.clone(), state.writes),
        (manifest, banks, writes)
    );
}

#[test]
fn optimizer_corruption_refuses_the_full_view_without_touching_storage() {
    let memory = Memory::default();
    let mut store = initialize(&memory, profile(2, 4));
    let (manifest, banks, writes) = {
        let mut state = memory.0.borrow_mut();
        state.banks.get_mut(&(1, 0)).unwrap()[56] ^= 1;
        (state.manifest.clone(), state.banks.clone(), state.writes)
    };
    assert_eq!(store.with_weights(1, |w| w[0]).unwrap(), 2.0);
    assert!(matches!(
        store.with_state(1, |_, _| unreachable!()),
        Err(Error::InvalidPage)
    ));
    assert_eq!(store.cursor().unwrap(), 0);
    let state = memory.0.borrow();
    assert_eq!(state.reads, [(1, 0, 88, 56), (1, 0, 88, 88)]);
    assert_eq!(
        (state.manifest.clone(), state.banks.clone(), state.writes),
        (manifest, banks, writes)
    );
}

#[test]
fn partial_reads_and_bad_indices_do_not_publish_views() {
    let memory = Memory::default();
    let mut store = initialize(&memory, profile(2, 4));
    let (manifest, banks, writes) = {
        let mut state = memory.0.borrow_mut();
        state.fail_read = true;
        (state.manifest.clone(), state.banks.clone(), state.writes)
    };
    assert!(matches!(
        store.with_state(2, |_, _| unreachable!()),
        Err(Error::PageIndex)
    ));
    assert!(memory.0.borrow().reads.is_empty());
    assert!(matches!(
        store.with_state(1, |_, _| unreachable!()),
        Err(Error::Backing(error)) if error.to_string() == "partial read"
    ));
    memory.0.borrow_mut().fail_read = false;
    assert_eq!(store.with_state(1, |w, _| w[0]).unwrap(), 2.0);
    let state = memory.0.borrow();
    assert_eq!(state.reads, [(1, 0, 88, 88); 2]);
    assert_eq!(
        (state.manifest.clone(), state.banks.clone(), state.writes),
        (manifest, banks, writes)
    );
}

#[test]
fn uncertain_session_refuses_before_address_or_page_io() {
    let memory = Memory::default();
    let layout = profile(2, 4);
    let mut store = initialize(&memory, layout);
    memory.0.borrow_mut().lose_ack = true;
    assert!(matches!(
        store.update(request(), |w, _| {
            w[0] = 7.0;
            Ok(())
        }),
        Err(Error::PublicationUncertain(_))
    ));
    memory.0.borrow_mut().reads.clear();
    for page in [1, u16::MAX] {
        assert!(matches!(
            store.with_state(page, |_, _| unreachable!()),
            Err(Error::NeedsReopen)
        ));
    }
    assert!(memory.0.borrow().reads.is_empty());
    drop(store);
    let mut reopened = PagedState::open(memory.clone(), layout).unwrap();
    assert_eq!(reopened.with_state(1, |w, _| w[0]).unwrap(), 7.0);
    assert_eq!(memory.0.borrow().reads, [(1, 1, 88, 88)]);
}

#[test]
fn maximum_width_checks_the_full_selected_extent() {
    let memory = Memory::default();
    let mut store = initialize(&memory, profile(1, MAX_WIDTH));
    store
        .with_state(0, |w, state| {
            assert_eq!((w.len(), state.len()), (65_536, 65_536));
            assert_eq!(state[1].to_bits(), 1);
        })
        .unwrap();
    assert_eq!(memory.0.borrow().reads, [(0, 0, 1_048_600, 1_048_600)]);
}

#[test]
fn seeded_binary64_and_selected_record_mutations() {
    fn next(seed: &mut u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    }

    let mut seed = 0xa456_f392_c3be_a91c_u64;
    for case in 0..4_096 {
        let width = 2 + case % 17;
        let page = (case % 2) as u16;
        let memory = Memory::default();
        let expected: Vec<_> = (0..2 * width)
            .map(|_| {
                let bits = next(&mut seed);
                // Keep a finite binary64 word while retaining sign and significand.
                if bits & 0x7ff0_0000_0000_0000 == 0x7ff0_0000_0000_0000 {
                    bits ^ (1 << 52)
                } else {
                    bits
                }
            })
            .collect();
        let mut store = PagedState::initialize(
            memory.clone(),
            profile(2, width as u32),
            |index, weights, optimizer| {
                if index == page {
                    for (out, &bits) in weights.iter_mut().chain(optimizer).zip(&expected) {
                        *out = f64::from_bits(bits);
                    }
                }
                Ok(())
            },
        )
        .unwrap();
        store
            .with_state(page, |weights, optimizer| {
                assert!(weights
                    .iter()
                    .chain(optimizer)
                    .map(|value| value.to_bits())
                    .eq(expected));
            })
            .unwrap();
        {
            let mut state = memory.0.borrow_mut();
            let raw = state.banks.get_mut(&(page, 0)).unwrap();
            let offset = next(&mut seed) as usize % raw.len();
            raw[offset] ^= 1 << (case % 8);
        }
        assert!(matches!(
            store.with_state(page, |_, _| unreachable!()),
            Err(Error::InvalidPage)
        ));
        assert_eq!(store.cursor().unwrap(), 0);
    }
}

#[test]
fn a_current_digest_does_not_admit_nonfinite_optimizer_words() {
    use coding_adventures_sha256::sha256;

    let memory = Memory::default();
    let layout = profile(2, 4);
    drop(initialize(&memory, layout));
    {
        let mut state = memory.0.borrow_mut();
        let page = state.banks.get_mut(&(1, 0)).unwrap();
        page[56..64].copy_from_slice(&f64::INFINITY.to_le_bytes());
        let page_digest = sha256(page);
        let manifest = state.manifest.as_mut().unwrap();
        // V1 uses a 122-byte header and 72-byte records. The full-page
        // digest is the last 32 bytes of the second record.
        manifest[234..266].copy_from_slice(&page_digest);
        let body = manifest.len() - 32;
        let digest = sha256(&manifest[..body]);
        manifest[body..].copy_from_slice(&digest);
    }
    let mut store = PagedState::open(memory.clone(), layout).unwrap();
    assert_eq!(store.with_weights(1, |w| w[0]).unwrap(), 2.0);
    assert!(matches!(
        store.with_state(1, |_, _| unreachable!()),
        Err(Error::NonFinite)
    ));
    assert_eq!(store.cursor().unwrap(), 0);
}
