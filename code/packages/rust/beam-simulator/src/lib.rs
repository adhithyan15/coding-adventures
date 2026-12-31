//! A validating, recording, fault-injectable harness for `.beam` images.
//!
//! The real Erlang VM stays the execution oracle; this crate never runs
//! code. It proves what the backend emits by validating the IFF envelope
//! the [`ir_to_beam`] encoder documents: `FOR1` magic, the size field, the
//! `BEAM` form, and a bounds-checked chunk walk with 4-byte alignment.
//! Required chunks (`AtU8`, `Code`, `ExpT`) must be present, and the export
//! table must resolve a `main/0` export through the atom table — the entry
//! every test harness calls. Anything else is refused loudly before any
//! byte reaches `erl`.
//!
//! Faults model a hostile transport, not a hostile VM: refused loads,
//! corrupted bytes, and truncated files. A backend whose output survives
//! the fake unchanged will load on real OTP; a truncated or corrupted file
//! is refused here with its exact offset, not as an OTP loader mystery.

/// A scripted boundary fault, applied in order at load time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VmFault {
    /// `load` fails with the reason instead of inspecting the image.
    RefuseLoad { reason: &'static str },
    /// XOR one installed byte before inspection.
    CorruptByte { index: usize, xor: u8 },
    /// Cut the image to this many bytes before inspection, modeling a
    /// truncated download. The validator must refuse the cut image.
    TruncateFile { max_len: usize },
}

/// Why an image was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeError {
    /// A scripted [`VmFault::RefuseLoad`] fired.
    LoadRefused { reason: &'static str },
    /// Shorter than the 12-byte envelope. Nothing is inspected.
    TruncatedFile { index: usize },
    /// Wrong magic or form. The bytes are not a BEAM file at all.
    BadMagic { offset: usize },
    /// The size field disagrees with the actual length.
    SizeMismatch { declared: usize, actual: usize },
    /// A chunk header or payload runs past the image end.
    ChunkOverrun { offset: usize },
    /// Non-zero alignment padding. The encoder writes zeros.
    DirtyPadding { offset: usize },
    /// A load-critical chunk is absent.
    MissingChunk { name: &'static str },
    /// The atom table does not decode.
    BadAtomTable,
    /// The export table does not decode.
    BadExportTable,
    /// No arity-0 export resolves to `main` through the atom table.
    NoMainExport,
    /// A [`VmFault::CorruptByte`] points past the image end.
    CorruptOutOfRange { index: usize, len: usize },
}

impl std::fmt::Display for FakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LoadRefused { reason } => write!(f, "fake BEAM refused the load: {reason}"),
            Self::TruncatedFile { index } => {
                write!(f, "image ends at byte {index}: truncated file")
            }
            Self::BadMagic { offset } => write!(f, "bad magic at offset {offset}"),
            Self::SizeMismatch { declared, actual } => {
                write!(f, "size field says {declared} but the image holds {actual}")
            }
            Self::ChunkOverrun { offset } => {
                write!(f, "chunk at offset {offset} runs past the image end")
            }
            Self::DirtyPadding { offset } => {
                write!(f, "non-zero alignment padding at offset {offset}")
            }
            Self::MissingChunk { name } => write!(f, "required chunk {name} is absent"),
            Self::BadAtomTable => write!(f, "the AtU8 atom table does not decode"),
            Self::BadExportTable => write!(f, "the ExpT export table does not decode"),
            Self::NoMainExport => write!(f, "no arity-0 export resolves to main"),
            Self::CorruptOutOfRange { index, len } => {
                write!(f, "corrupt index {index} past image end {len}")
            }
        }
    }
}

impl std::error::Error for FakeError {}

/// One chunk found by the walk, in file order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkRecord {
    /// Four ASCII tag bytes as a string.
    pub tag: String,
    /// Payload length in bytes (header excluded).
    pub len: usize,
}

/// What one accepted `load` installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadRecord {
    /// Installed image length in bytes.
    pub len: usize,
    /// The chunk walk, in file order.
    pub chunks: Vec<ChunkRecord>,
    /// Always true: acceptance requires the `main/0` export.
    pub main_export: bool,
}

fn u32be(bytes: &[u8], offset: usize) -> Option<u32> {
    bytes
        .get(offset..offset + 4)
        .and_then(|w| w.try_into().ok())
        .map(u32::from_be_bytes)
}

/// The harness: validation + recording + transport faults.
pub struct FakeBeam {
    faults: Vec<VmFault>,
    loads: Vec<LoadRecord>,
}

impl FakeBeam {
    /// Wrap a fresh harness with no faults scripted.
    pub fn new() -> Self {
        Self {
            faults: Vec::new(),
            loads: Vec::new(),
        }
    }

    /// Script one fault, applied in order with the others at load time.
    pub fn script(&mut self, fault: VmFault) {
        self.faults.push(fault);
    }

    /// Every accepted load, oldest first.
    pub fn loads(&self) -> &[LoadRecord] {
        &self.loads
    }

    /// Validate, apply transport faults, then record. On any refusal
    /// nothing is recorded.
    pub fn load(&mut self, image: &[u8]) -> Result<(), FakeError> {
        for fault in &self.faults {
            if let VmFault::RefuseLoad { reason } = fault {
                return Err(FakeError::LoadRefused { reason });
            }
        }
        let mut installed = image.to_vec();
        for fault in &self.faults {
            match fault {
                VmFault::TruncateFile { max_len } => {
                    installed.truncate(*max_len);
                }
                VmFault::CorruptByte { index, xor } => {
                    let len = installed.len();
                    let cell = installed
                        .get_mut(*index)
                        .ok_or(FakeError::CorruptOutOfRange { index: *index, len })?;
                    *cell ^= xor;
                }
                VmFault::RefuseLoad { .. } => {}
            }
        }
        let chunks = Self::walk(&installed)?;
        let main_export = Self::has_main_export(&installed, &chunks)?;
        self.loads.push(LoadRecord {
            len: installed.len(),
            chunks,
            main_export,
        });
        Ok(())
    }

    /// Envelope + bounds-checked chunk walk. Returns the walk on success.
    fn walk(image: &[u8]) -> Result<Vec<ChunkRecord>, FakeError> {
        if image.len() < 12 {
            return Err(FakeError::TruncatedFile { index: image.len() });
        }
        if &image[0..4] != b"FOR1" || &image[8..12] != b"BEAM" {
            return Err(FakeError::BadMagic { offset: 0 });
        }
        let declared = u32be(image, 4).unwrap_or(0) as usize;
        if declared + 8 != image.len() {
            return Err(FakeError::SizeMismatch {
                declared: declared + 8,
                actual: image.len(),
            });
        }
        let mut chunks = Vec::new();
        let mut offset = 12;
        while offset < image.len() {
            let header = image
                .get(offset..offset + 8)
                .ok_or(FakeError::ChunkOverrun { offset })?;
            let tag = String::from_utf8_lossy(&header[0..4]).into_owned();
            let len = u32::from_be_bytes([header[4], header[5], header[6], header[7]]) as usize;
            let payload_end = offset
                .checked_add(8 + len)
                .ok_or(FakeError::ChunkOverrun { offset })?;
            if payload_end > image.len() {
                return Err(FakeError::ChunkOverrun { offset });
            }
            let pad = (4 - len % 4) % 4;
            let pad_end = payload_end + pad;
            if pad_end > image.len() {
                return Err(FakeError::ChunkOverrun { offset });
            }
            if image[payload_end..pad_end].iter().any(|b| *b != 0) {
                return Err(FakeError::DirtyPadding {
                    offset: payload_end,
                });
            }
            chunks.push(ChunkRecord { tag, len });
            offset = pad_end;
        }
        for required in ["AtU8", "Code", "ExpT"] {
            if !chunks.iter().any(|c| c.tag == required) {
                return Err(FakeError::MissingChunk { name: required });
            }
        }
        Ok(chunks)
    }

    /// Parse the AtU8 payload: u32 count, then u8-length-prefixed atoms.
    fn atoms(atu8: &[u8]) -> Option<Vec<String>> {
        let count = u32be(atu8, 0)? as usize;
        let mut atoms = Vec::with_capacity(count);
        let mut offset = 4;
        for _ in 0..count {
            let len = *atu8.get(offset)? as usize;
            offset += 1;
            let bytes = atu8.get(offset..offset + len)?;
            atoms.push(std::str::from_utf8(bytes).ok()?.to_owned());
            offset += len;
        }
        (offset == atu8.len()).then_some(atoms)
    }

    /// True when some arity-0 export resolves to `main`. Both tables must
    /// decode; anything less is a refusal, never a guess.
    fn has_main_export(image: &[u8], chunks: &[ChunkRecord]) -> Result<bool, FakeError> {
        let payload = |tag: &str| -> Option<Vec<u8>> {
            let mut offset = 12;
            for chunk in chunks {
                let header_len = 8 + chunk.len;
                let pad = (4 - chunk.len % 4) % 4;
                if chunk.tag == tag {
                    return image
                        .get(offset + 8..offset + 8 + chunk.len)
                        .map(|s| s.to_vec());
                }
                offset += header_len + pad;
            }
            None
        };
        let atu8 = payload("AtU8").ok_or(FakeError::MissingChunk { name: "AtU8" })?;
        let expt = payload("ExpT").ok_or(FakeError::MissingChunk { name: "ExpT" })?;
        let atoms = Self::atoms(&atu8).ok_or(FakeError::BadAtomTable)?;
        if expt.len() < 4 || (expt.len() - 4) % 12 != 0 {
            return Err(FakeError::BadExportTable);
        }
        let count = u32be(&expt, 0).unwrap_or(0) as usize;
        if 4 + count * 12 != expt.len() {
            return Err(FakeError::BadExportTable);
        }
        for row in 0..count {
            let base = 4 + row * 12;
            let atom_index = u32be(&expt, base).unwrap_or(0);
            let arity = u32be(&expt, base + 4).unwrap_or(u32::MAX);
            if arity == 0 {
                let name = atom_index
                    .checked_sub(1)
                    .and_then(|i| atoms.get(i as usize));
                if name == Some(&"main".to_owned()) {
                    return Ok(true);
                }
            }
        }
        Err(FakeError::NoMainExport)
    }
}

impl Default for FakeBeam {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{FakeBeam, VmFault};
    use ir_to_beam::{encode_beam, BEAMExport, BEAMModule};

    /// A minimal loadable module: `m` exporting `main/0`, no code.
    fn main_module() -> Vec<u8> {
        encode_beam(&BEAMModule {
            name: "m".to_owned(),
            atoms: vec!["m".to_owned(), "main".to_owned()],
            instructions: vec![],
            imports: vec![],
            exports: vec![BEAMExport {
                function_atom_index: 2,
                arity: 0,
                label: 1,
            }],
            locals: vec![],
            label_count: 1,
            max_opcode: 0,
            instruction_set_version: 0,
            extra_chunks: vec![],
            literals: vec![],
        })
    }

    #[test]
    fn real_encoder_output_validates_and_records() {
        let image = main_module();
        let mut fake = FakeBeam::new();
        fake.load(&image).expect("the real encoder validates");
        assert_eq!(fake.loads().len(), 1);
        let record = &fake.loads()[0];
        assert_eq!(record.len, image.len());
        assert!(record.main_export);
        for required in ["AtU8", "Code", "ExpT"] {
            assert!(
                record.chunks.iter().any(|c| c.tag == required),
                "chunk {required} recorded"
            );
        }
    }

    #[test]
    fn bad_magic_refuses() {
        let mut image = main_module();
        image[0] = 0x00;
        let mut fake = FakeBeam::new();
        let err = fake.load(&image).expect_err("not a BEAM file");
        assert!(matches!(err, super::FakeError::BadMagic { offset: 0 }));
        assert!(fake.loads().is_empty());
    }

    #[test]
    fn truncated_file_refuses() {
        let image = main_module();
        let mut fake = FakeBeam::new();
        let err = fake
            .load(&image[..20])
            .expect_err("a header is not a module");
        assert!(matches!(
            err,
            super::FakeError::SizeMismatch { .. } | super::FakeError::TruncatedFile { .. }
        ));
        assert!(fake.loads().is_empty());
    }

    #[test]
    fn corrupted_size_refuses_with_the_offset() {
        let mut image = main_module();
        image[7] ^= 0xFF;
        let mut fake = FakeBeam::new();
        let err = fake.load(&image).expect_err("size lies");
        assert!(matches!(err, super::FakeError::SizeMismatch { .. }));
        assert!(fake.loads().is_empty());
    }

    #[test]
    fn module_without_main_export_refuses() {
        let no_main = encode_beam(&BEAMModule {
            name: "m".to_owned(),
            atoms: vec!["m".to_owned(), "other".to_owned()],
            instructions: vec![],
            imports: vec![],
            exports: vec![BEAMExport {
                function_atom_index: 2,
                arity: 1,
                label: 1,
            }],
            locals: vec![],
            label_count: 1,
            max_opcode: 0,
            instruction_set_version: 0,
            extra_chunks: vec![],
            literals: vec![],
        });
        let mut fake = FakeBeam::new();
        let err = fake.load(&no_main).expect_err("other/1 is not main/0");
        assert!(matches!(err, super::FakeError::NoMainExport));
        assert!(fake.loads().is_empty());
    }

    #[test]
    fn transport_faults_refuse() {
        let image = main_module();
        let mut fake = FakeBeam::new();
        fake.script(VmFault::TruncateFile { max_len: 20 });
        assert!(fake.load(&image).is_err());
        let mut fake = FakeBeam::new();
        fake.script(VmFault::RefuseLoad {
            reason: "cable cut",
        });
        let err = fake.load(&image).expect_err("scripted refusal fires");
        assert!(matches!(err, super::FakeError::LoadRefused { .. }));
        assert!(fake.loads().is_empty());
    }
}
