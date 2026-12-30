use neural_framework::elman_checkpoint::{CheckpointError, ElmanCheckpoint, CHECKPOINT_BYTES};
use neural_framework::{Activation, MAX_STEP};
use std::io::{self, Read};

const REFERENCE: [u8; 48] = [
    0x4e, 0x56, 0x45, 0x4c, 0x4d, 0x41, 0x4e, 0, 1, 2, 0, 0, 6, 0, 0, 0, 7, 6, 5, 4, 3, 2, 1, 0, 0,
    0, 0, 0, 0, 0, 0, 0x80, 1, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xef, 0x7f,
];

#[test]
fn canonical_reference_preserves_parameter_bits() {
    assert_eq!(CHECKPOINT_BYTES, REFERENCE.len());
    let state = ElmanCheckpoint::decode(&REFERENCE).unwrap();
    assert_eq!(state.activation, Activation::Tanh);
    assert_eq!(state.sequence_steps, 6);
    assert_eq!(state.updates, 0x0001_0203_0405_0607);
    assert_eq!(state.input_weight.to_bits(), (-0.0f64).to_bits());
    assert_eq!(state.recurrent_weight.to_bits(), 1);
    assert_eq!(state.bias, f64::MAX);
    assert_eq!(state.encode().unwrap(), REFERENCE);
}

#[test]
fn empty_short_long_and_malformed_headers_are_closed() {
    for size in 0..REFERENCE.len() {
        assert_eq!(
            ElmanCheckpoint::decode(&REFERENCE[..size]),
            Err(CheckpointError::Length)
        );
    }
    assert_eq!(
        ElmanCheckpoint::decode(&[0; 49]),
        Err(CheckpointError::Length)
    );
    for (offset, changed) in [(0, 255), (7, 1), (8, 2), (9, 4), (9, 255), (10, 1), (11, 1)] {
        let mut wire = REFERENCE;
        wire[offset] = changed;
        assert_eq!(ElmanCheckpoint::decode(&wire), Err(CheckpointError::Header));
    }
}

#[test]
fn exact_bounds_and_nonfinite_words_are_rejected_symmetrically() {
    let mut record = ElmanCheckpoint::decode(&REFERENCE).unwrap();
    record.sequence_steps = 1024;
    record.updates = MAX_STEP;
    let full = record.encode().unwrap();
    assert_eq!(ElmanCheckpoint::decode(&full), Ok(record));
    for steps in [0u32, 1025, u32::MAX] {
        let mut invalid = record;
        invalid.sequence_steps = steps;
        assert_eq!(invalid.encode(), Err(CheckpointError::SequenceLength));
        let mut wire = full;
        wire[12..16].copy_from_slice(&steps.to_le_bytes());
        assert_eq!(
            ElmanCheckpoint::decode(&wire),
            Err(CheckpointError::SequenceLength)
        );
    }
    for updates in [MAX_STEP + 1, u64::MAX] {
        let mut invalid = record;
        invalid.updates = updates;
        assert_eq!(invalid.encode(), Err(CheckpointError::UpdateCount));
        let mut wire = full;
        wire[16..24].copy_from_slice(&updates.to_le_bytes());
        assert_eq!(
            ElmanCheckpoint::decode(&wire),
            Err(CheckpointError::UpdateCount)
        );
    }
    for word in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::from_bits(0x7ff0_0000_0000_0001),
    ] {
        for offset in [24, 32, 40] {
            let mut wire = full;
            wire[offset..offset + 8].copy_from_slice(&word.to_le_bytes());
            assert_eq!(
                ElmanCheckpoint::decode(&wire),
                Err(CheckpointError::Parameters)
            );
        }
        let invalid = ElmanCheckpoint {
            input_weight: word,
            ..record
        };
        assert_eq!(invalid.encode(), Err(CheckpointError::Parameters));
    }
}

#[test]
fn generated_finite_records_keep_wire_identity() {
    let mut state = 0x84ac_2f26_6c68_a16du64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let activations = [
        Activation::Linear,
        Activation::Sigmoid,
        Activation::Tanh,
        Activation::Relu,
    ];
    for ordinal in 0..4096 {
        let mut value = || f64::from_bits(next() & !0x0010_0000_0000_0000);
        let record = ElmanCheckpoint {
            sequence_steps: ordinal % 1024 + 1,
            updates: u64::from(ordinal) * 1829,
            activation: activations[(ordinal % 4) as usize],
            input_weight: value(),
            recurrent_weight: value(),
            bias: value(),
        };
        let got = record.encode().unwrap();
        let mut expected = REFERENCE;
        expected[9] = (ordinal % 4) as u8;
        expected[12..16].copy_from_slice(&record.sequence_steps.to_le_bytes());
        expected[16..24].copy_from_slice(&record.updates.to_le_bytes());
        for (offset, parameter) in [24, 32, 40].into_iter().zip([
            record.input_weight,
            record.recurrent_weight,
            record.bias,
        ]) {
            expected[offset..offset + 8].copy_from_slice(&parameter.to_bits().to_le_bytes());
        }
        assert_eq!(got, expected);
        assert_eq!(
            ElmanCheckpoint::decode(&expected)
                .unwrap()
                .encode()
                .unwrap(),
            expected
        );
    }
}

struct Source<'a> {
    remaining: &'a [u8],
    fragments: usize,
    fail_at: Option<(usize, io::ErrorKind)>,
    calls: usize,
}

impl Read for Source<'_> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        self.calls += 1;
        if let Some((call, kind)) = self.fail_at {
            if call == self.calls {
                return Err(io::Error::new(kind, "private data"));
            }
        }
        let limit = output.len().min(self.fragments);
        self.remaining.read(&mut output[..limit])
    }
}

#[test]
fn read_failure_keeps_committed_record_until_successful_retry() {
    let committed = ElmanCheckpoint {
        updates: 31,
        ..ElmanCheckpoint::decode(&REFERENCE).unwrap()
    };
    let before = committed.encode().unwrap();
    for kind in [
        io::ErrorKind::Interrupted,
        io::ErrorKind::BrokenPipe,
        io::ErrorKind::UnexpectedEof,
    ] {
        let mut failed = Source {
            remaining: &REFERENCE,
            fragments: 9,
            fail_at: Some((3, kind)),
            calls: 0,
        };
        let mut candidate = committed;
        let result = ElmanCheckpoint::read_from(&mut failed);
        if let Ok(replacement) = result {
            candidate = replacement;
        }
        assert_eq!(result, Err(CheckpointError::Read(kind)));
        assert_eq!(failed.remaining.len(), REFERENCE.len() - 18);
        assert_eq!(candidate.encode().unwrap(), before);
        let mut reopened = Source {
            remaining: &REFERENCE,
            fragments: 3,
            fail_at: None,
            calls: 0,
        };
        let resumed = ElmanCheckpoint::read_from(&mut reopened).unwrap();
        assert_eq!(resumed.encode().unwrap(), REFERENCE);
    }
}

#[test]
fn reader_stops_at_the_first_trailing_byte_and_rejects_bad_counts() {
    let mut oversized = &[0; 2048][..];
    assert_eq!(
        ElmanCheckpoint::read_from(&mut oversized),
        Err(CheckpointError::Length)
    );
    assert_eq!(oversized.len(), 2048 - 49);
    assert_eq!(
        ElmanCheckpoint::read_from(&mut &REFERENCE[..41]),
        Err(CheckpointError::Length)
    );

    struct BadReader;
    impl Read for BadReader {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            Ok(output.len() + 1)
        }
    }
    assert_eq!(
        ElmanCheckpoint::read_from(&mut BadReader),
        Err(CheckpointError::Read(io::ErrorKind::InvalidData))
    );
}
