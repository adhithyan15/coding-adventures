use neural_framework::sparse_checkpoint::{
    Error, RecordAddress, RecordSource, SparseCheckpoint, LOGICAL_PAGE_COUNT,
};
use std::{cell::RefCell, collections::BTreeMap, io, rc::Rc};

#[derive(Default)]
struct Records {
    root: Vec<u8>,
    objects: BTreeMap<[u8; 32], Vec<u8>>,
    reads: Vec<(RecordAddress, usize)>,
    fault: Option<(RecordAddress, Fault)>,
}

#[derive(Clone, Copy)]
enum Fault {
    Io,
    Missing,
    Extent(u64),
}

#[derive(Clone)]
struct Memory(Rc<RefCell<Records>>);

impl RecordSource for Memory {
    fn read_record(&mut self, address: RecordAddress, into: &mut [u8]) -> io::Result<Option<u64>> {
        let mut records = self.0.borrow_mut();
        records.reads.push((address, into.len()));
        if let Some((_, fault)) = records.fault.filter(|(target, _)| *target == address) {
            return match fault {
                Fault::Io => Err(io::Error::other("record source refused read")),
                Fault::Missing => Ok(None),
                Fault::Extent(extent) => Ok(Some(extent)),
            };
        }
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

fn reset_reads(source: &Memory) {
    source.0.borrow_mut().reads.clear();
}

fn seal_root(root: &mut [u8]) {
    let sum = coding_adventures_sha256::sha256(&root[..120]);
    root[120..].copy_from_slice(&sum);
}

fn edit_root(source: &Memory, change: impl FnOnce(&mut [u8])) {
    let mut media = source.0.borrow_mut();
    change(&mut media.root);
    seal_root(&mut media.root);
}

// Follow and rebuild the *fixture*, separately from the actual reader.
// Prefix records stay installed to model an old retained generation.
fn replace_fixture_path(source: &Memory, index: u32, target: usize, edit: impl FnOnce(&mut [u8])) {
    let mut records = source.0.borrow_mut();
    let mut chain = Vec::new();
    let mut address: [u8; 32] = records.root[56..88].try_into().unwrap();
    for step in 0..target {
        let parent = records.objects[&address].clone();
        let offset = 16 + (((index >> (16 - 4 * step)) & 15) as usize) * 32;
        address = parent[offset..offset + 32].try_into().unwrap();
        chain.push((parent, offset));
    }
    let mut current = records.objects[&address].clone();
    edit(&mut current);
    let mut digest = coding_adventures_sha256::sha256(&current);
    records.objects.insert(digest, current);
    while let Some((mut node, offset)) = chain.pop() {
        node[offset..offset + 32].copy_from_slice(&digest);
        digest = coding_adventures_sha256::sha256(&node);
        records.objects.insert(digest, node);
    }
    records.root[56..88].copy_from_slice(&digest);
    seal_root(&mut records.root);
}

#[test]
fn absence_finishes_early_and_out_of_bounds_never_requests_records() {
    let source = fixture();
    let mut reader = SparseCheckpoint::open(source.clone(), profile()).unwrap();
    reset_reads(&source);
    assert!(reader.read_page(0x2_0000).unwrap().is_none());
    assert_eq!(source.0.borrow().reads.len(), 1);
    reset_reads(&source);
    assert!(reader.read_page(1).unwrap().is_none());
    let media = source.0.borrow();
    assert_eq!(media.reads.len(), 5);
    assert!(media
        .reads
        .iter()
        .all(|&(a, n)| matches!(a, RecordAddress::Node(_)) && n == 528));
    drop(media);

    reset_reads(&source);
    for invalid in [LOGICAL_PAGE_COUNT, u32::MAX] {
        assert!(
            matches!(reader.read_page(invalid),Err(Error::PageOutOfRange{index}) if index==invalid)
        );
    }
    assert!(source.0.borrow().reads.is_empty());

    let empty = fixture();
    edit_root(&empty, |root| {
        root[16..24].fill(0);
        root[56..120].fill(0);
    });
    let mut empty_reader = SparseCheckpoint::open(empty.clone(), profile()).unwrap();
    assert_eq!(empty_reader.snapshot().cursor, 0);
    assert!(empty_reader.read_page(0).unwrap().is_none());
    assert_eq!(empty.0.borrow().reads, [(RecordAddress::Current, 152)]);
}

#[test]
fn root_shapes_identity_and_epoch_rules_are_closed() {
    let source = fixture();
    assert!(matches!(
        SparseCheckpoint::open(source.clone(), [1; 32]),
        Err(Error::ProfileMismatch)
    ));
    for offset in [0, 8, 10, 12] {
        let malformed = fixture();
        edit_root(&malformed, |root| root[offset] ^= 1);
        assert!(matches!(
            SparseCheckpoint::open(malformed.clone(), profile()),
            Err(Error::InvalidRoot)
        ));
        assert_eq!(malformed.0.borrow().reads, [(RecordAddress::Current, 152)]);
    }
    for offset in [23, 87, 119, 151] {
        let malformed = fixture();
        malformed.0.borrow_mut().root[offset] ^= 1;
        assert!(matches!(
            SparseCheckpoint::open(malformed, profile()),
            Err(Error::DigestMismatch {
                address: RecordAddress::Current
            })
        ));
    }
    let no_root = fixture();
    edit_root(&no_root, |root| root[56..88].fill(0));
    assert!(matches!(
        SparseCheckpoint::open(no_root, profile()),
        Err(Error::InvalidRoot)
    ));
    let illegal_empty = fixture();
    edit_root(&illegal_empty, |root| {
        root[16..24].fill(0);
        root[56..88].fill(0);
    });
    assert!(matches!(
        SparseCheckpoint::open(illegal_empty, profile()),
        Err(Error::InvalidRoot)
    ));
}

#[test]
fn root_node_and_page_extents_and_io_are_checked_before_decoding() {
    let source = fixture();
    for fault in [
        Fault::Missing,
        Fault::Extent(u64::MAX),
        Fault::Extent(151),
        Fault::Io,
    ] {
        source.0.borrow_mut().fault = Some((RecordAddress::Current, fault));
        let error = SparseCheckpoint::open(source.clone(), profile())
            .err()
            .unwrap();
        match fault {
            Fault::Missing => assert!(matches!(
                error,
                Error::MissingRecord {
                    address: RecordAddress::Current
                }
            )),
            Fault::Extent(actual) => assert!(matches!(error, Error::RecordExtent{
                address:RecordAddress::Current, expected:152, actual:reported
            } if reported==actual)),
            Fault::Io => assert!(matches!(
                error,
                Error::Source {
                    address: RecordAddress::Current,
                    ..
                }
            )),
        }
    }
    source.0.borrow_mut().fault = None;
    let mut reader = SparseCheckpoint::open(source.clone(), profile()).unwrap();
    let root_node = RecordAddress::Node(reader.snapshot().index_root);
    reader.read_page(0).unwrap().unwrap();
    let (page_record, _) = *source.0.borrow().reads.last().unwrap();
    let RecordAddress::Page(digest) = page_record else {
        unreachable!()
    };
    for (address, wanted, actual) in [
        (root_node, 528, 80),
        (root_node, 528, u64::MAX),
        (page_record, 52, 51),
    ] {
        source.0.borrow_mut().fault = Some((address, Fault::Extent(actual)));
        assert!(
            matches!(reader.read_page(0),Err(Error::RecordExtent{address:a,expected:e,actual:n})
            if (a,e,n)==(address,wanted,actual))
        );
    }

    source.0.borrow_mut().fault = None;
    let mut records = source.0.borrow_mut();
    let raw = records.objects.get_mut(&digest).unwrap();
    raw[20] ^= 1;
    drop(records);
    assert!(
        matches!(reader.read_page(0),Err(Error::DigestMismatch{address}) if address==page_record)
    );
}

#[test]
fn missing_or_torn_named_child_does_not_rescan_or_bind_to_another_root() {
    for torn in [false, true] {
        let source = fixture();
        let mut reader = SparseCheckpoint::open(source.clone(), profile()).unwrap();
        let root = reader.snapshot().index_root;
        let child: [u8; 32] = source.0.borrow().objects[&root][48..80].try_into().unwrap();
        if torn {
            source
                .0
                .borrow_mut()
                .objects
                .get_mut(&child)
                .unwrap()
                .truncate(527);
        } else {
            source.0.borrow_mut().objects.remove(&child);
        }
        reset_reads(&source);
        for _ in 0..2 {
            if torn {
                assert!(matches!(reader.read_page(0x1_2345),Err(Error::RecordExtent{
                    address:RecordAddress::Node(key),expected:528,actual:527
                }) if key==child));
            } else {
                assert!(
                    matches!(reader.read_page(0x1_2345),Err(Error::MissingRecord{
                    address:RecordAddress::Node(key)
                }) if key==child)
                );
            }
        }
        assert_eq!(
            source.0.borrow().reads,
            [
                (RecordAddress::Node(root), 528),
                (RecordAddress::Node(child), 528),
                (RecordAddress::Node(root), 528),
                (RecordAddress::Node(child), 528)
            ]
        );
        assert!(reader.read_page(LOGICAL_PAGE_COUNT - 1).unwrap().is_some());
    }
}

#[test]
fn rehashed_records_still_require_the_correct_node_and_page_roles() {
    for offset in [0, 8, 9] {
        let source = fixture();
        replace_fixture_path(&source, 0, 2, |raw| raw[offset] ^= 1);
        let mut reader = SparseCheckpoint::open(source, profile()).unwrap();
        assert!(matches!(
            reader.read_page(0),
            Err(Error::InvalidNode { level: 3, .. })
        ));
    }
    for offset in [0, 8] {
        let source = fixture();
        replace_fixture_path(&source, 0, 5, |raw| raw[offset] ^= 1);
        let mut reader = SparseCheckpoint::open(source, profile()).unwrap();
        assert!(matches!(
            reader.read_page(0),
            Err(Error::InvalidPage { index: 0 })
        ));
    }
    for revision in [0, 10, u64::MAX] {
        let source = fixture();
        replace_fixture_path(&source, 0, 5, |raw| {
            raw[12..20].copy_from_slice(&revision.to_le_bytes())
        });
        let mut reader = SparseCheckpoint::open(source, profile()).unwrap();
        assert!(matches!(
            reader.read_page(0),
            Err(Error::InvalidPage { index: 0 })
        ));
    }
    for invalid in [f64::INFINITY, f64::NAN] {
        let source = fixture();
        replace_fixture_path(&source, 0, 5, |raw| {
            raw[44..52].copy_from_slice(&invalid.to_le_bytes())
        });
        let mut reader = SparseCheckpoint::open(source, profile()).unwrap();
        assert!(matches!(
            reader.read_page(0),
            Err(Error::NonFinitePage { index: 0 })
        ));
    }
}

#[test]
fn retained_snapshot_survives_current_changes_and_lost_retention_fails_closed() {
    let source = fixture();
    let mut previous = SparseCheckpoint::open(source.clone(), profile()).unwrap();
    let initial = previous.snapshot();
    let old = previous.read_page(0).unwrap().unwrap();
    replace_fixture_path(&source, 0, 5, |raw| {
        raw[12..20].copy_from_slice(&u64::MAX.to_le_bytes());
        raw[20..28].copy_from_slice(&1.5f64.to_le_bytes());
    });
    edit_root(&source, |root| {
        root[16..24].copy_from_slice(&u64::MAX.to_le_bytes())
    });
    let mut newer = SparseCheckpoint::open(source.clone(), profile()).unwrap();
    assert_eq!(newer.snapshot().cursor, u64::MAX);
    assert_eq!(newer.read_page(0).unwrap().unwrap().revision, u64::MAX);
    assert_eq!(newer.read_page(0).unwrap().unwrap().weights[0], 1.5);

    reset_reads(&source);
    for _ in 0..2 {
        assert_eq!(previous.snapshot(), initial);
        assert_eq!(previous.read_page(0).unwrap().unwrap(), old);
    }
    assert_eq!(source.0.borrow().reads.len(), 12);
    assert!(!source
        .0
        .borrow()
        .reads
        .iter()
        .any(|(a, _)| *a == RecordAddress::Current));
    source.0.borrow_mut().objects.remove(&initial.index_root);
    assert!(
        matches!(previous.read_page(0),Err(Error::MissingRecord{address:RecordAddress::Node(key)})
        if key==initial.index_root)
    );
    assert_eq!(newer.read_page(0).unwrap().unwrap().weights[0], 1.5);
}

#[test]
fn generated_index_selections_match_the_fixture_model() {
    let source = fixture();
    let mut reader = SparseCheckpoint::open(source.clone(), profile()).unwrap();
    let anchors = [0, 0x1_2345, LOGICAL_PAGE_COUNT - 1];
    let mut seed = 0x14f5_63adu32;
    let indices = anchors
        .into_iter()
        .chain(
            anchors
                .into_iter()
                .flat_map(|index| (0..20).map(move |bit| index ^ (1 << bit))),
        )
        .chain((0..1_024).map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed % LOGICAL_PAGE_COUNT
        }));
    for index in indices {
        reset_reads(&source);
        let result = reader.read_page(index).unwrap();
        assert_eq!(result.is_some(), anchors.contains(&index));
        let records = source.0.borrow();
        assert!(records.reads.len() <= 6);
        assert!(records
            .reads
            .iter()
            .all(|(address, _)| *address != RecordAddress::Current));
        if let Some(page) = result {
            assert_eq!(page.index, index);
            assert_eq!(records.reads.len(), 6);
        }
    }
}

#[test]
fn errors_keep_their_typed_source_and_context() {
    use std::error::Error as _;
    let cases = [
        (
            Error::Source {
                address: RecordAddress::Current,
                error: io::Error::other("read refused"),
            },
            "read refused",
            true,
        ),
        (
            Error::MissingRecord {
                address: RecordAddress::Current,
            },
            "missing record",
            false,
        ),
        (
            Error::RecordExtent {
                address: RecordAddress::Current,
                expected: 152,
                actual: 151,
            },
            "151 bytes",
            false,
        ),
        (
            Error::DigestMismatch {
                address: RecordAddress::Current,
            },
            "digest mismatch",
            false,
        ),
        (Error::InvalidRoot, "invalid sparse checkpoint root", false),
        (Error::ProfileMismatch, "profile does not match", false),
        (Error::PageOutOfRange { index: 4 }, "page 4", false),
        (
            Error::InvalidNode {
                digest: [3; 32],
                level: 5,
            },
            "level 5",
            false,
        ),
        (Error::InvalidPage { index: 6 }, "page 6", false),
        (
            Error::NonFinitePage { index: 7 },
            "nonfinite value in page 7",
            false,
        ),
    ];
    for (error, phrase, has_source) in cases {
        assert!(error.to_string().contains(phrase));
        assert_eq!(error.source().is_some(), has_source);
    }
}
