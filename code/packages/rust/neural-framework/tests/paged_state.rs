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
    Stage,
    RefusePublication,
    LoseBeforePublication,
    LoseAfterPublication,
}

fn injected() -> io::Error {
    io::Error::other("injected fault")
}

fn key(address: PageAddress) -> (u16, u64) {
    (address.page(), address.revision() % 2)
}

impl Backing for Memory {
    fn read_manifest(&mut self, into: &mut [u8]) -> io::Result<Option<usize>> {
        let records = self.0.borrow();
        records.manifest.as_ref().map(|bytes| {
            if bytes.len() > into.len() {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "manifest extent"));
            }
            into[..bytes.len()].copy_from_slice(bytes);
            Ok(bytes.len())
        }).transpose()
    }

    fn read_page(&mut self, address: PageAddress, file_len: usize, into: &mut [u8]) -> io::Result<()> {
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
            records.pages.insert(key(address), bytes[..bytes.len() / 2].to_vec());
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
    }).unwrap()
}

fn request(sequence: u64, page: u16) -> Request {
    Request { sequence, page, fingerprint: [sequence as u8; 32] }
}

#[test]
fn selected_read_update_and_duplicate_are_bounded() {
    let backing = Memory::default();
    let mut model = create(backing.clone());
    assert_eq!(model.cursor().unwrap(), 0);
    assert_eq!(backing.0.borrow().stage_writes, 3);
    assert_eq!(model.with_weights(2, |w| w.iter().map(|x| x.to_bits()).collect::<Vec<_>>()).unwrap(), [3.0f64.to_bits(), (-0.0f64).to_bits()]);
    assert_eq!(backing.0.borrow().page_reads, [(2, 40)]);

    let job = request(1, 1);
    assert_eq!(model.update(job, |w, m| {
        assert_eq!(w, [2.0, 0.0]);
        assert_eq!(m[1].to_bits(), 1);
        m[0] = 0.5;
        w[0] -= m[0];
        Ok(())
    }).unwrap(), Update::Committed);
    assert_eq!(backing.0.borrow().page_reads, [(2, 40), (1, 56)]);
    drop(model);

    let mut model = PagedState::open(backing.clone(), profile()).unwrap();
    assert_eq!(model.update(job, |_, _| panic!("duplicate page callback")).unwrap(), Update::AlreadyCommitted);
    assert!(matches!(model.update(request(1, 0), |_, _| unreachable!()), Err(Error::Sequence)));
    assert!(matches!(model.update(request(3, 1), |_, _| unreachable!()), Err(Error::Sequence)));
    assert_eq!(backing.0.borrow().stage_writes, 4);
    assert_eq!(backing.0.borrow().page_reads, [(2, 40), (1, 56)]);
    assert_eq!(model.with_weights(1, |w| w[0]).unwrap(), 1.5);
    assert_eq!(model.with_weights(0, |w| w[0]).unwrap(), 1.0);
}
