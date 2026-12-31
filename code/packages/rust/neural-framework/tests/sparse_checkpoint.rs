use neural_framework::sparse_checkpoint::{
    RecordAddress, RecordSource, SparseCheckpoint, LOGICAL_PAGE_COUNT,
};
use std::{cell::RefCell, collections::BTreeMap, io, rc::Rc};

#[derive(Default)]
struct Records {
    root: Vec<u8>,
    objects: BTreeMap<[u8; 32], Vec<u8>>,
    reads: Vec<(RecordAddress, usize)>,
}

#[derive(Clone)]
struct Memory(Rc<RefCell<Records>>);

impl RecordSource for Memory {
    fn read_record(&mut self, address: RecordAddress, into: &mut [u8]) -> io::Result<Option<u64>> {
        let mut records = self.0.borrow_mut();
        records.reads.push((address, into.len()));
        let record = match address {
            RecordAddress::Current => Some(&records.root),
            RecordAddress::Node(digest) | RecordAddress::Page(digest) => {
                records.objects.get(&digest)
            }
        };
        Ok(record.map(|raw| {
            if into.len() == raw.len() {
                into.copy_from_slice(raw);
            }
            raw.len() as u64
        }))
    }
}

fn fixture() -> Memory {
    let bundle = include_bytes!("fixtures/sparse-reader-v1.bin");
    let mut records = Records {
        root: bundle[..152].to_vec(),
        ..Records::default()
    };
    let count = u16::from_le_bytes(bundle[152..154].try_into().unwrap());
    let mut next = 154;
    for _ in 0..count {
        let key = bundle[next..next + 32].try_into().unwrap();
        let size = u16::from_le_bytes(bundle[next + 32..next + 34].try_into().unwrap()) as usize;
        next += 34;
        records
            .objects
            .insert(key, bundle[next..next + size].to_vec());
        next += size;
    }
    assert_eq!(next, bundle.len());
    Memory(Rc::new(RefCell::new(records)))
}

fn profile() -> [u8; 32] {
    coding_adventures_sha256::sha256(
        b"local sparse F64 checkpoint: 2 weights, 2 momentum values; 16-way depth 5",
    )
}

#[test]
fn sealed_python_fixture_reads_only_the_selected_path_at_both_boundaries() {
    let source = fixture();
    let mut reader = SparseCheckpoint::open(source.clone(), profile()).unwrap();
    assert_eq!(reader.snapshot().cursor, 9);
    let low = reader.read_page(0).unwrap().unwrap();
    assert_eq!((low.index, low.revision), (0, 1));
    assert_eq!(low.weights.map(f64::to_bits), [1 << 63, 1]);
    assert_eq!(low.optimizer.map(f64::to_bits), [0x3fe0000000000000, 0]);

    let actual = source.0.borrow();
    assert_eq!(actual.reads[0], (RecordAddress::Current, 152));
    assert_eq!(actual.reads.len(), 7);
    assert!(actual.reads[1..6]
        .iter()
        .all(|&(a, n)| matches!(a, RecordAddress::Node(_)) && n == 528));
    assert!(matches!(actual.reads[6], (RecordAddress::Page(_), 52)));
    drop(actual);

    let high = reader.read_page(LOGICAL_PAGE_COUNT - 1).unwrap().unwrap();
    assert_eq!((high.index, high.revision), (LOGICAL_PAGE_COUNT - 1, 9));
    assert_eq!(
        high.weights.map(f64::to_bits),
        [0x7fefffffffffffff, (1 << 63) | 1]
    );
    let actual = source.0.borrow();
    assert_eq!(actual.reads.len(), 13);
    assert_eq!(
        actual
            .reads
            .iter()
            .filter(|(a, _)| *a == RecordAddress::Current)
            .count(),
        1
    );
}
