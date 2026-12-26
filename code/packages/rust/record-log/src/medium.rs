//! The storage contract.

/// The shape of a medium.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Geometry {
    /// Number of segments, at least 1.
    pub segments: u16,
    /// Size of each segment in bytes.
    pub segment_bytes: u32,
    /// What an erased byte reads as: `0xFF` (NOR flash) or `0x00` (a file).
    pub erased: u8,
    /// Every append starts at a multiple of this and has such a length.
    pub write_unit: u16,
}

/// Segmented storage that can append, sync and erase.
///
/// An implementation grants **exclusive** access to its storage: two open logs
/// on one medium are not possible.
///
/// # What recovery relies on
///
/// * After a crash, each write unit of an unsynced append either holds the
///   new bytes or still reads as erased. Synced bytes are unchanged.
/// * `erase` is all or nothing across a crash: the segment is afterwards
///   either untouched or entirely erased. A medium whose hardware can leave a
///   half-erased block (NOR flash) must finish the erase itself before its
///   first read.
pub trait LogMedium {
    /// The medium's own error.
    type Error;

    /// The shape of the storage. It never changes.
    fn geometry(&self) -> Geometry;

    /// Fills `buf` from segment `seg` starting at `offset`.
    fn read(&mut self, seg: u16, offset: u32, buf: &mut [u8]) -> Result<(), Self::Error>;

    /// Writes into erased space.
    fn append(&mut self, seg: u16, offset: u32, data: &[u8]) -> Result<(), Self::Error>;

    /// Durability barrier: everything appended to `seg` survives a power cut.
    fn sync(&mut self, seg: u16) -> Result<(), Self::Error>;

    /// Erases a whole segment, durably before returning.
    fn erase(&mut self, seg: u16) -> Result<(), Self::Error>;
}

/// A borrowed medium is a medium, so a caller can keep the value and look at
/// it (or reopen it, or salvage it) after the log is gone.
impl<M: LogMedium + ?Sized> LogMedium for &mut M {
    type Error = M::Error;

    fn geometry(&self) -> Geometry {
        (**self).geometry()
    }

    fn read(&mut self, seg: u16, offset: u32, buf: &mut [u8]) -> Result<(), Self::Error> {
        (**self).read(seg, offset, buf)
    }

    fn append(&mut self, seg: u16, offset: u32, data: &[u8]) -> Result<(), Self::Error> {
        (**self).append(seg, offset, data)
    }

    fn sync(&mut self, seg: u16) -> Result<(), Self::Error> {
        (**self).sync(seg)
    }

    fn erase(&mut self, seg: u16) -> Result<(), Self::Error> {
        (**self).erase(seg)
    }
}
