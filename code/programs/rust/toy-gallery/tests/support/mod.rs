//! Fakes for every collaborator of the program: gallery store, clock, codecs,
//! host and runner. All are ordinary implementations passed by parameter.

#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use gallery_corpus::{ByteStore, Format, MemoryStore, StoreError};
use image_oracle::{CodecUnderTest, Decoded, Refusal};
use image_oracle_process::{ProcessOutput, ProcessRequest, ProcessRunner, RunError};
use pixel_container::PixelContainer;
use toy_gallery::app::{Clock, GalleryStore};
use toy_gallery::cli::{Host, ToolPaths};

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

/// A small flat grey GIF. The crate's own encoder is fine here: these tests
/// are about the gallery's flow, never evidence that a codec is right.
pub fn gif(width: u16, height: u16, level: u8) -> Vec<u8> {
    let (width, height) = (u32::from(width), u32::from(height));
    let mut image = picture(width, height);
    for pixel in image.data.chunks_mut(4) {
        pixel.copy_from_slice(&[level, level, level, 255]);
    }
    image_codec_gif::encode_gif(&image)
}

/// How a store call misbehaves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StoreFault {
    Fail(StoreError),
    /// Lie: a read returns garbage; a list returns a record that is not there.
    Garbage,
}

pub const STORE_FAULTS: [StoreFault; 4] = [
    StoreFault::Fail(StoreError::Io),
    StoreFault::Fail(StoreError::NotFound),
    StoreFault::Fail(StoreError::TooLarge { limit: 0 }),
    StoreFault::Garbage,
];

/// A gallery in memory that records its calls and fails on request.
#[derive(Clone, Default)]
pub struct Shelf {
    pub items: Rc<RefCell<BTreeMap<String, Vec<u8>>>>,
    pub calls: Rc<RefCell<Vec<String>>>,
    pub at: Option<(usize, StoreFault)>,
}

impl Shelf {
    fn fault(&self, what: String) -> Option<StoreFault> {
        let index = self.calls.borrow().len();
        self.calls.borrow_mut().push(what);
        self.at.and_then(|(at, f)| (at == index).then_some(f))
    }
}

impl GalleryStore for Shelf {
    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), StoreError> {
        let suffix = name.split_once('.').map_or("", |(_, s)| s);
        match self.fault(format!("write {suffix}")) {
            Some(StoreFault::Fail(error)) => Err(error),
            _ => {
                self.items.borrow_mut().insert(name.into(), bytes.to_vec());
                Ok(())
            }
        }
    }

    fn read(&self, name: &str, max_len: usize) -> Result<Vec<u8>, StoreError> {
        match self.fault("read".into()) {
            Some(StoreFault::Fail(error)) => Err(error),
            Some(StoreFault::Garbage) => Ok(b"\xff\0garbage".to_vec()),
            None => {
                let item = self.items.borrow().get(name).cloned();
                let item = item.ok_or(StoreError::NotFound)?;
                if item.len() > max_len {
                    return Err(StoreError::TooLarge { limit: max_len });
                }
                Ok(item)
            }
        }
    }

    fn list(&self, max: usize) -> Result<Vec<String>, StoreError> {
        match self.fault("list".into()) {
            Some(StoreFault::Fail(error)) => Err(error),
            Some(StoreFault::Garbage) => Ok(vec!["phantom.post".into()]),
            None => {
                let names: Vec<String> = self.items.borrow().keys().cloned().collect();
                if names.len() > max {
                    return Err(StoreError::TooLarge { limit: max });
                }
                Ok(names)
            }
        }
    }
}

/// A clock that returns whatever it is told.
pub struct At(pub u64);

impl Clock for At {
    fn now_ms(&self) -> u64 {
        self.0
    }
}

/// A codec that does one fixed thing.
pub struct Fixed {
    pub format: Format,
    pub answer: fn() -> Result<Decoded, Refusal>,
    pub calls: Cell<usize>,
}

impl Fixed {
    pub fn new(answer: fn() -> Result<Decoded, Refusal>) -> Self {
        Self {
            format: Format::Gif,
            answer,
            calls: Cell::new(0),
        }
    }
}

impl CodecUnderTest for Fixed {
    fn format(&self) -> Format {
        self.format
    }

    fn decode(&self, _: &[u8]) -> Result<Decoded, Refusal> {
        self.calls.set(self.calls.get() + 1);
        (self.answer)()
    }
}

pub fn picture(width: u32, height: u32) -> PixelContainer {
    PixelContainer {
        width,
        height,
        data: vec![200; 4 * width as usize * height as usize],
    }
}

/// Every answer the fake runner can give.
pub struct Runner(pub Result<ProcessOutput, RunError>);

impl ProcessRunner for Runner {
    fn run(&self, _: &ProcessRequest<'_>) -> Result<ProcessOutput, RunError> {
        self.0.clone()
    }
}

/// A host made of memory.
pub struct FakeHost {
    pub corpus: MemoryStore,
    pub shelf: Shelf,
    pub files: BTreeMap<String, Vec<u8>>,
    pub gallery_fails: bool,
    pub tools: RefCell<Vec<ToolPaths>>,
}

impl Default for FakeHost {
    fn default() -> Self {
        Self {
            corpus: MemoryStore::new(),
            shelf: Shelf::default(),
            files: BTreeMap::new(),
            gallery_fails: false,
            tools: RefCell::new(Vec::new()),
        }
    }
}

impl Clock for FakeHost {
    fn now_ms(&self) -> u64 {
        1234
    }
}

impl Host for FakeHost {
    fn corpus(&self, _: &str) -> Box<dyn ByteStore> {
        Box::new(self.corpus.clone())
    }

    fn gallery(&self, _: &str) -> Result<Box<dyn GalleryStore>, StoreError> {
        if self.gallery_fails {
            Err(StoreError::Io)
        } else {
            Ok(Box::new(self.shelf.clone()))
        }
    }

    fn file(&self, path: &str, max_len: usize) -> Result<Vec<u8>, StoreError> {
        let bytes = self.files.get(path).ok_or(StoreError::NotFound)?;
        if bytes.len() > max_len {
            return Err(StoreError::TooLarge { limit: max_len });
        }
        Ok(bytes.clone())
    }

    fn runner(&self, tools: &ToolPaths) -> Box<dyn ProcessRunner> {
        self.tools.borrow_mut().push(tools.clone());
        Box::new(Runner(Err(RunError::Spawn)))
    }
}

/// The committed corpus directory.
pub fn corpus_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../packages/rust/gallery-corpus/fixtures")
}

/// A fresh, empty directory under cargo's test scratch space.
pub fn scratch(label: &str) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("{label}-{}-{n}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
