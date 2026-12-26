//! Fakes for the three collaborators: a codec built from the truth with a
//! chosen defect, a scripted reference and a faulty store. All are ordinary
//! implementations passed in; nothing is patched.

#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use coding_adventures_sha256::sha256_hex;
use gallery_corpus::{ByteStore, Case, Format, Manifest, ManifestLimits, MemoryStore, StoreError};
use image_oracle::{
    pnm, CodecUnderTest, Decoded, Reference, ReferenceDecoder, ReferenceError, Refusal,
};
use pixel_container::PixelContainer;

/// xorshift64*.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// The committed corpus of `gallery-corpus`, in memory.
pub fn committed() -> (MemoryStore, Manifest) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../gallery-corpus/fixtures");
    let mut store = MemoryStore::new();
    let text = std::fs::read(root.join("manifest.tsv")).unwrap();
    let manifest = Manifest::parse(&text, &ManifestLimits::default()).unwrap();
    for case in manifest.cases() {
        for name in [&case.input, &case.reference] {
            store.insert(name, std::fs::read(root.join(name)).unwrap());
        }
    }
    (store, manifest)
}

/// What is wrong with a [`Truth`] codec.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Defect {
    None,
    /// Copies one chroma sample over each 2x2 block, as a decoder that
    /// upsamples 4:2:0 by nearest neighbour (or worse) does.
    NearestChroma,
    /// Forgets to reset the DC predictor at restart markers: everything after
    /// the first MCU drifts brighter.
    IgnoresRestart,
    /// Loses the last row.
    DropsLastRow,
    /// Accepts any truncated file as complete, the missing part grey.
    CleanOkOnPrefix,
    /// Fails on files that need LZW codes wider than the minimum.
    NarrowLzw,
    /// Forgets the transparent colour and returns every pixel opaque.
    IgnoresTransparency,
}

/// A decoder that knows the answers, then spoils them in a chosen way.
pub struct Truth {
    format: Format,
    answers: BTreeMap<Vec<u8>, PixelContainer>,
    pub defect: Defect,
}

impl Truth {
    pub fn new(format: Format, store: &MemoryStore, manifest: &Manifest, defect: Defect) -> Self {
        let answers = manifest
            .cases()
            .iter()
            .filter(|c| c.format == format)
            .map(|c| {
                let input = store.read(&c.input, 1 << 20).unwrap();
                let reference = store.read(&c.reference, 1 << 20).unwrap();
                (input, pnm::parse(&reference, 1 << 24).unwrap())
            })
            .collect();
        Self {
            format,
            answers,
            defect,
        }
    }

    fn spoil(&self, input: &[u8], mut image: PixelContainer) -> Result<PixelContainer, Refusal> {
        let (width, height) = (image.width as usize, image.height as usize);
        match self.defect {
            Defect::None | Defect::CleanOkOnPrefix => {}
            Defect::NearestChroma => {
                let truth = image.data.clone();
                for y in 0..height {
                    for x in 0..width {
                        let at = 4 * (y * width + x);
                        let from = 4 * ((y & !1) * width + (x & !1));
                        // Keep this pixel's luma, take the corner's chroma.
                        let luma = |p: usize| {
                            (i32::from(truth[p]) * 299
                                + i32::from(truth[p + 1]) * 587
                                + i32::from(truth[p + 2]) * 114)
                                / 1000
                        };
                        let shift = luma(at) - luma(from);
                        for channel in 0..3 {
                            image.data[at + channel] =
                                (i32::from(truth[from + channel]) + shift).clamp(0, 255) as u8;
                        }
                    }
                }
            }
            Defect::IgnoresRestart => {
                let restarted = input
                    .windows(2)
                    .any(|w| w[0] == 0xFF && (0xD0..=0xD7).contains(&w[1]));
                if restarted {
                    for (index, byte) in image.data.iter_mut().enumerate() {
                        let pixel = index / 4;
                        if index % 4 != 3 && (pixel % width >= 8 || pixel / width >= 8) {
                            *byte = byte.saturating_add(40);
                        }
                    }
                }
            }
            Defect::DropsLastRow => {
                image.height -= 1;
                image.data.truncate(4 * width * (height - 1));
            }
            Defect::NarrowLzw => {
                if input.len() > 64 {
                    return Err(Refusal::new("LZW: invalid code"));
                }
            }
            Defect::IgnoresTransparency => {
                for alpha in image.data.iter_mut().skip(3).step_by(4) {
                    *alpha = 255;
                }
            }
        }
        Ok(image)
    }
}

impl CodecUnderTest for Truth {
    fn format(&self) -> Format {
        self.format
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded, Refusal> {
        let decoded = |image| {
            Ok(Decoded {
                image,
                damaged: false,
            })
        };
        if let Some(image) = self.answers.get(bytes) {
            return decoded(self.spoil(bytes, image.clone())?);
        }
        if self.defect == Defect::CleanOkOnPrefix && bytes.len() > 8 {
            if let Some((_, image)) = self.answers.iter().find(|(k, _)| k.starts_with(bytes)) {
                let mut image = image.clone();
                image.data.fill(128);
                return decoded(image);
            }
        }
        Err(Refusal::new("not a file I know"))
    }
}

/// What a [`Scripted`] codec does on its n-th call.
pub type Script = Box<dyn Fn(usize, &[u8]) -> Result<Decoded, Refusal>>;

/// A codec that does one fixed thing, or misbehaves on chosen calls.
pub struct Scripted {
    pub calls: Cell<usize>,
    pub script: Script,
}

impl Scripted {
    pub fn new(script: impl Fn(usize, &[u8]) -> Result<Decoded, Refusal> + 'static) -> Self {
        Self {
            calls: Cell::new(0),
            script: Box::new(script),
        }
    }
}

impl CodecUnderTest for Scripted {
    fn format(&self) -> Format {
        Format::Gif
    }

    fn decode(&self, bytes: &[u8]) -> Result<Decoded, Refusal> {
        let call = self.calls.get();
        self.calls.set(call + 1);
        (self.script)(call, bytes)
    }
}

/// A picture of one grey level.
pub fn grey(width: u32, height: u32, level: u8) -> PixelContainer {
    let mut data = Vec::new();
    for _ in 0..width * height {
        data.extend([level, level, level, 255]);
    }
    PixelContainer {
        width,
        height,
        data,
    }
}

pub fn clean(image: PixelContainer) -> Result<Decoded, Refusal> {
    Ok(Decoded {
        image,
        damaged: false,
    })
}

/// A reference that returns the same answer every time and records its calls.
pub struct Fixed {
    pub answer: Result<Reference, ReferenceError>,
    pub calls: RefCell<Vec<String>>,
}

impl Fixed {
    pub fn new(answer: Result<Reference, ReferenceError>) -> Self {
        Self {
            answer,
            calls: RefCell::new(Vec::new()),
        }
    }
}

impl ReferenceDecoder for Fixed {
    fn reference(&self, case: &Case, _: &[u8]) -> Result<Reference, ReferenceError> {
        self.calls.borrow_mut().push(case.id.clone());
        self.answer.clone()
    }
}

/// A one-GIF-case corpus: input `IN`, reference a 2x1 grey-7 PPM.
pub fn one_case() -> (MemoryStore, Manifest) {
    corpus_of(b"IN", b"P6\n2 1\n255\n\x07\x07\x07\x07\x07\x07", "-")
}

/// A corpus of one GIF case, with its twin column.
pub fn corpus_of(input: &[u8], reference: &[u8], twin: &str) -> (MemoryStore, Manifest) {
    let mut store = MemoryStore::new();
    store.insert("in", input.to_vec());
    store.insert("ref", reference.to_vec());
    let line = format!(
        "one\tgif\tin\t{}\tref\t{}\t2\t1\tyes\t{twin}\n",
        sha256_hex(input),
        sha256_hex(reference)
    );
    let manifest = Manifest::parse(line.as_bytes(), &ManifestLimits::default()).unwrap();
    (store, manifest)
}

/// A store that fails call `at` with `error`, or lies.
pub struct FaultStore {
    pub inner: MemoryStore,
    pub calls: Cell<usize>,
    pub at: usize,
    /// `None` corrupts the bytes instead of failing.
    pub error: Option<StoreError>,
}

impl ByteStore for FaultStore {
    fn read(&self, name: &str, max_len: usize) -> Result<Vec<u8>, StoreError> {
        let call = self.calls.get();
        self.calls.set(call + 1);
        if call != self.at {
            return self.inner.read(name, max_len);
        }
        match self.error {
            Some(error) => Err(error),
            None => self.inner.read(name, max_len).map(|mut b| {
                b.push(0);
                b
            }),
        }
    }
}
