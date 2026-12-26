//! Device-ready job data: what a driver pulls, page by page.

use alloc::boxed::Box;

use print_raster::RowSource;

use crate::{DocumentFormat, JobTag};

/// Why a page could not be produced. Holds no content.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JobSourceError {
    Unavailable,
    NoSuchPage,
    Unsupported,
}

/// Bytes pulled a piece at a time (a pass-through document).
pub trait ByteSource {
    /// Returns how many bytes were written to `out`; 0 is the end.
    fn read(&mut self, out: &mut [u8]) -> Result<usize, JobSourceError>;
}

/// One page, ready for a device.
///
/// The source is **owned**: an encoder keeps it between bounded steps while
/// the job itself stays free to be asked about other things.
pub enum PageData {
    Rows(Box<dyn RowSource>),
    Encoded {
        format: DocumentFormat,
        bytes: Box<dyn ByteSource>,
    },
}

/// The pages of one job. Produced above the content line.
pub trait DeviceJob {
    fn tag(&self) -> &JobTag;
    /// 1..=10,000.
    fn page_count(&self) -> u32;
    /// Opens page `index` from its beginning. May be called again (copies).
    fn open_page(&mut self, index: u32) -> Result<PageData, JobSourceError>;
}
