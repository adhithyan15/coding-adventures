use neural_framework::vector_elman_checkpoint::{
    VectorElmanCheckpoint, VectorElmanCheckpointError as Error, MAX_RECORD_BYTES,
};
use neural_framework::MAX_STEP;
use std::io::{self, Cursor, Read};

// T=3, H=2, step=7, input [-0, 2^-1074], row-major R [[1,-2],[.5,-.25]],
// and biases [3,-4]. Values are specified directly as little-endian words.
const GOLDEN: &str = concat!(
    "4e56454c4d56454301000000030002000700000000000000",
    "00000000000000800100000000000000",
    "000000000000f03f00000000000000c0000000000000e03f000000000000d0bf",
    "000000000000084000000000000010c0"
);

fn golden() -> Vec<u8> {
    let (pairs, remainder) = GOLDEN.as_bytes().as_chunks::<2>();
    assert!(remainder.is_empty());
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn external_golden_round_trips_exactly() {
    let mut wire = golden();
    let record = VectorElmanCheckpoint::decode(&wire).unwrap();
    assert_eq!(record.sequence_length(), 3);
    assert_eq!(record.state_width(), 2);
    assert_eq!(record.step(), 7);
    assert_eq!(record.input_weights()[0].to_bits(), 1 << 63);
    assert_eq!(record.input_weights()[1].to_bits(), 1);
    assert_eq!(record.recurrent_weights(), &[1.0, -2.0, 0.5, -0.25]);
    assert_eq!(record.biases(), &[3.0, -4.0]);
    assert_eq!(record.encode(), wire);
    wire.fill(0xff);
    assert_eq!(record.encode(), golden());
}

fn independent_wire(length: u16, width: u16, step: u64, words: &[u64]) -> Vec<u8> {
    let header = [
        b"NVELMVEC".as_slice(),
        &[1, 0, 0, 0],
        &length.to_le_bytes(),
        &width.to_le_bytes(),
        &step.to_le_bytes(),
    ];
    let mut wire = header.concat();
    wire.extend(words.iter().flat_map(|word| word.to_le_bytes()));
    wire
}

#[test]
fn preserves_finite_patterns_across_every_supported_shape() {
    let mut random = 20_853_u64;
    let mut tested_words = 0;
    for length in 1..=64 {
        for width in 1..=16_u16 {
            let count = usize::from(width) * (usize::from(width) + 2);
            let words: Vec<_> = (0..count)
                .map(|index| {
                    random ^= random << 13;
                    random ^= random >> 7;
                    random ^= random << 17;
                    match index % 13 {
                        0 => 0,
                        1 => 1 << 63,
                        2 => 1,
                        3 => (1 << 63) | 1,
                        4 => f64::MAX.to_bits(),
                        5 => (-f64::MAX).to_bits(),
                        _ if f64::from_bits(random).is_finite() => random,
                        _ => random ^ (1 << 52),
                    }
                })
                .collect();
            let step = if length == 64 && width == 16 {
                MAX_STEP
            } else {
                random & MAX_STEP
            };
            let raw = independent_wire(length, width, step, &words);
            let restored = VectorElmanCheckpoint::decode(&raw).unwrap();
            assert_eq!(restored.sequence_length(), usize::from(length));
            assert_eq!(restored.state_width(), usize::from(width));
            assert_eq!(restored.step(), step);
            assert_eq!(restored.input_weights().len(), usize::from(width));
            assert_eq!(
                restored.recurrent_weights().len(),
                usize::from(width).pow(2)
            );
            assert_eq!(restored.biases().len(), usize::from(width));
            assert!(restored
                .input_weights()
                .iter()
                .chain(restored.recurrent_weights())
                .chain(restored.biases())
                .map(|value| value.to_bits())
                .eq(words));
            assert_eq!(restored.encode(), raw);
            assert_eq!(
                VectorElmanCheckpoint::read_from(&mut Cursor::new(&raw))
                    .unwrap()
                    .encode(),
                raw
            );
            tested_words += count;
        }
    }
    assert_eq!(tested_words, 113_152);
}

#[test]
fn rejects_malformed_header_shape_counter_and_words() {
    let raw = golden();
    for len in 0..raw.len() {
        assert_eq!(
            VectorElmanCheckpoint::decode(&raw[..len]).unwrap_err(),
            Error::Length
        );
    }
    let mut extended = raw.clone();
    extended.push(0);
    assert_eq!(
        VectorElmanCheckpoint::decode(&extended).unwrap_err(),
        Error::Length
    );
    let oversized = vec![0; MAX_RECORD_BYTES + 1];
    assert_eq!(
        VectorElmanCheckpoint::decode(&oversized).unwrap_err(),
        Error::Length
    );
    for (offset, value, error) in [
        (0, b'X', Error::Header),
        (8, 2, Error::Header),
        (9, 1, Error::Header),
        (10, 1, Error::Header),
        (11, 1, Error::Header),
        (12, 0, Error::Dimensions),
        (12, 65, Error::Dimensions),
        (13, 1, Error::Dimensions),
        (14, 0, Error::Dimensions),
        (14, 17, Error::Dimensions),
        (15, 1, Error::Dimensions),
        (14, 1, Error::Length),
        (14, 3, Error::Length),
    ] {
        let mut modified = raw.clone();
        modified[offset] = value;
        assert_eq!(
            VectorElmanCheckpoint::decode(&modified).unwrap_err(),
            error,
            "byte {offset} replaced by {value}"
        );
    }

    let mut count = raw.clone();
    count[16..24].copy_from_slice(&(MAX_STEP + 1).to_le_bytes());
    assert_eq!(
        VectorElmanCheckpoint::decode(&count).unwrap_err(),
        Error::Step
    );
    for offset in (24..raw.len()).step_by(8) {
        for value in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            let mut modified = raw.clone();
            modified[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
            assert_eq!(
                VectorElmanCheckpoint::decode(&modified).unwrap_err(),
                Error::Parameters,
                "parameter at offset {offset}"
            );
        }
    }
}

struct Chunked<'a> {
    source: &'a [u8],
    maximum: usize,
    fail_at: Option<(usize, io::ErrorKind)>,
    consumed: usize,
    offered: usize,
}

impl Read for Chunked<'_> {
    fn read(&mut self, available: &mut [u8]) -> io::Result<usize> {
        self.offered += available.len();
        let mut count = available.len().min(self.maximum).min(self.source.len());
        if let Some((stop, error)) = self.fail_at {
            if self.consumed == stop {
                return Err(io::Error::new(error, "injected private source text"));
            }
            count = count.min(stop - self.consumed);
        }
        let (prefix, rest) = self.source.split_at(count);
        available[..count].copy_from_slice(prefix);
        self.source = rest;
        self.consumed += count;
        Ok(count)
    }
}

fn chunked(source: &[u8], maximum: usize) -> Chunked<'_> {
    Chunked {
        source,
        maximum,
        fail_at: None,
        consumed: 0,
        offered: 0,
    }
}

#[test]
fn reads_largest_record_then_one_byte_for_eof() {
    let raw = independent_wire(64, 16, MAX_STEP, &[0; 288]);
    assert_eq!(raw.len(), MAX_RECORD_BYTES);
    let mut reader = chunked(&raw, MAX_RECORD_BYTES + 1);
    let restored = VectorElmanCheckpoint::read_from(&mut reader as &mut dyn Read).unwrap();
    assert_eq!(reader.consumed, MAX_RECORD_BYTES);
    assert_eq!(reader.offered, MAX_RECORD_BYTES + 2);
    assert_eq!(restored.encode(), raw);

    let mut trailing = raw;
    trailing.extend_from_slice(&[9, 8, 7]);
    let mut reader = chunked(&trailing, 1);
    assert_eq!(
        VectorElmanCheckpoint::read_from(&mut reader).unwrap_err(),
        Error::Length
    );
    assert_eq!(reader.consumed, MAX_RECORD_BYTES + 1);
    assert_eq!(reader.source, &[8, 7]);
}

#[test]
fn reader_faults_preserve_prior_checkpoint_and_allow_reopen() {
    let raw = independent_wire(64, 16, MAX_STEP, &[1; 288]);
    let mut retained = VectorElmanCheckpoint::decode(&golden()).unwrap();
    for offset in 0..=raw.len() {
        let kind = match offset % 3 {
            0 => io::ErrorKind::Interrupted,
            1 => io::ErrorKind::PermissionDenied,
            _ => io::ErrorKind::UnexpectedEof,
        };
        let mut broken = chunked(&raw, 23);
        broken.fail_at = Some((offset, kind));
        let disposition = VectorElmanCheckpoint::read_from(&mut broken);
        assert!(matches!(
            disposition,
            Err(Error::Read(actual)) if actual == kind
        ));
        assert_eq!(
            disposition.unwrap_err().to_string(),
            format!("vector Elman checkpoint Read({kind:?})")
        );
        assert_eq!(broken.consumed, offset);
        assert_eq!(retained.encode(), golden());
    }
    let mut retry = chunked(&raw, 7);
    if let Ok(replacement) = VectorElmanCheckpoint::read_from(&mut retry) {
        retained = replacement;
    }
    assert_eq!(retained.encode(), raw);
}

struct ImpossibleCount;

impl Read for ImpossibleCount {
    fn read(&mut self, dest: &mut [u8]) -> io::Result<usize> {
        Ok(dest.len() + 1)
    }
}

#[test]
fn refuses_impossible_count_and_stream_truncation() {
    assert_eq!(
        VectorElmanCheckpoint::read_from(&mut ImpossibleCount).unwrap_err(),
        Error::Read(io::ErrorKind::InvalidData)
    );
    let raw = independent_wire(64, 16, MAX_STEP, &[1; 288]);
    for end in [0, 7, 23, 24, raw.len() - 1] {
        assert_eq!(
            VectorElmanCheckpoint::read_from(&mut chunked(&raw[..end], 5)).unwrap_err(),
            Error::Length
        );
    }
}
