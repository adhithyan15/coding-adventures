//! Writes a job a chunk at a time, pulling one row at a time.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use print_raster::{RasterSpec, RowSource};
use printer_dialect::{Boundary, Emit, EncodeError, JobEncoder, MIN_CHUNK};
use printer_model::{DeviceJob, JobSourceError, PageData};

use crate::LINE_BYTES;

/// What is written next.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Preamble,
    Header,
    Lines,
    End,
    Done,
}

/// Settings fixed when the job was accepted.
#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub width_mm: u8,
    pub right_pins: u16,
    pub print_pins: u16,
    pub margin_dots: u16,
    /// Shorter pages are padded white to this many lines.
    pub min_lines: u32,
    pub cut: bool,
    pub high_quality: bool,
}

/// The zero bytes every job begins with.
pub(crate) const INVALIDATE: usize = 400;

/// The encoder of one accepted job.
pub struct QlEncoder {
    layout: Layout,
    pages: Vec<RasterSpec>,
    copies: u16,
    stage: Stage,
    page: usize,
    copy: u16,
    line: u32,
    source: Option<Box<dyn RowSource>>,
    row: Vec<u8>,
    /// DI-P6: once set, every call returns it.
    failed: Option<EncodeError>,
}

/// Lines a page of this height takes, padding included.
pub(crate) fn padded(height: u32, min_lines: u32) -> u32 {
    let min_lines = match flawed!(pads_one_short) {
        true => min_lines.saturating_sub(1),
        false => min_lines,
    };
    height.max(min_lines)
}

/// Turns one page row (bit 7 of byte 0 is column 0) into one raster command.
fn raster_line(row: &[u8], width: u32, layout: Layout) -> [u8; LINE_BYTES + 3] {
    let mut command = [0u8; LINE_BYTES + 3];
    command[..3].copy_from_slice(&[0x67, 0x00, 0x5A]);
    let last = u32::from(layout.right_pins) + u32::from(layout.print_pins) - 1;
    for x in 0..width.min(u32::from(layout.print_pins)) {
        let black = row
            .get((x / 8) as usize)
            .is_some_and(|b| b & (0x80 >> (x % 8)) != 0);
        if black {
            // Mirrored: column 0 is the far end of the printable pins.
            let bit = match flawed!(columns_unmirrored) {
                true => u32::from(layout.right_pins) + x,
                false => last - x,
            };
            command[3 + (bit / 8) as usize] |= 0x80 >> (bit % 8);
        }
    }
    if flawed!(margin_pin_inked) {
        command[3] |= 0x80;
    }
    command
}

impl QlEncoder {
    pub(crate) fn new(layout: Layout, pages: Vec<RasterSpec>, copies: u16) -> Self {
        QlEncoder {
            layout,
            pages,
            copies,
            stage: Stage::Preamble,
            page: 0,
            copy: 0,
            line: 0,
            source: None,
            row: Vec::new(),
            failed: None,
        }
    }

    /// Opens the current page and checks it is still the page that was accepted.
    fn open(&mut self, job: &mut dyn DeviceJob) -> Result<RasterSpec, EncodeError> {
        let spec = self.pages[self.page];
        let index = self.page as u32;
        // A job that has grown or shrunk is not the one that was accepted.
        if job.page_count() as usize != self.pages.len() {
            return Err(EncodeError::SpecChanged);
        }
        let PageData::Rows(source) = job.open_page(index).map_err(EncodeError::Source)? else {
            return Err(EncodeError::SpecChanged);
        };
        if source.spec() != spec {
            return Err(EncodeError::SpecChanged);
        }
        let bytes = spec.row_bytes().map_err(|_| EncodeError::SpecChanged)?;
        self.row = vec![0; bytes];
        self.source = Some(source);
        Ok(spec)
    }

    /// The commands before a page's lines.
    fn header(&self, spec: RasterSpec) -> Vec<u8> {
        let l = self.layout;
        let first = self.page == 0 && self.copy == 0;
        let mut h = vec![0x1B, 0x69, 0x61, 0x01];
        let valid = 0x86
            | if l.high_quality && !flawed!(quality_unflagged) {
                0x40
            } else {
                0
            };
        h.extend_from_slice(&[0x1B, 0x69, 0x7A, valid, 0x0A, l.width_mm, 0x00]);
        let declared = match flawed!(declared_unpadded) {
            true => spec.height,
            false => padded(spec.height, l.min_lines),
        };
        h.extend_from_slice(&declared.to_le_bytes());
        h.extend_from_slice(&[u8::from(!first), 0x00]);
        h.extend_from_slice(&[0x1B, 0x69, 0x4D, if l.cut { 0x40 } else { 0x00 }]);
        if l.cut {
            h.extend_from_slice(&[0x1B, 0x69, 0x41, 0x01]);
        }
        h.extend_from_slice(&[0x1B, 0x69, 0x4B, if l.cut { 0x08 } else { 0x00 }]);
        h.extend_from_slice(&[0x1B, 0x69, 0x64]);
        h.extend_from_slice(&l.margin_dots.to_le_bytes());
        h
    }

    fn last_output_page(&self) -> bool {
        self.page + 1 == self.pages.len() && self.copy + 1 == self.copies
    }
}

impl JobEncoder for QlEncoder {
    fn next(&mut self, job: &mut dyn DeviceJob, out: &mut [u8]) -> Result<Emit, EncodeError> {
        // A caller's mistake: nothing has moved, so it does not stick.
        if out.len() < MIN_CHUNK {
            return Err(EncodeError::BufferTooSmall);
        }
        if let Some(error) = self.failed {
            return Err(error);
        }
        // Marked failed before the source is called and cleared after, so
        // that a panic out of it, caught by the caller, leaves the mark: the
        // encoder has moved past rows nobody received.
        self.failed = Some(EncodeError::Source(JobSourceError::Unavailable));
        let result = self.write(job, out);
        self.failed = result.err().filter(|_| !flawed!(failure_forgotten));
        result
    }
}

impl QlEncoder {
    fn write(&mut self, job: &mut dyn DeviceJob, out: &mut [u8]) -> Result<Emit, EncodeError> {
        let mut len = 0;
        let mut boundary = Boundary::MidCommand;
        // Each turn writes one whole command, if it fits.
        loop {
            let room = out.len() - len;
            match self.stage {
                Stage::Preamble => {
                    // 400 zero bytes end any half-sent job; then ESC @.
                    out[len..len + INVALIDATE].fill(0);
                    len += INVALIDATE;
                    out[len..len + 2].copy_from_slice(&[0x1B, 0x40]);
                    len += 2;
                    self.stage = Stage::Header;
                }
                // A header is only ever written first in a chunk, or right
                // after the preamble, so `MIN_CHUNK` always has room for it.
                Stage::Header => {
                    let spec = self.open(job)?;
                    let h = self.header(spec);
                    out[len..len + h.len()].copy_from_slice(&h);
                    len += h.len();
                    self.line = 0;
                    self.stage = Stage::Lines;
                }
                Stage::Lines => {
                    if room < LINE_BYTES + 3 {
                        if flawed!(row_lost_at_boundary) {
                            self.line += 1;
                        }
                        break;
                    }
                    let spec = self.pages[self.page];
                    if self.line < spec.height {
                        let source = self.source.as_mut().ok_or(EncodeError::SpecChanged)?;
                        match source.next_row(&mut self.row) {
                            Ok(true) => {}
                            _ => {
                                return Err(EncodeError::Source(JobSourceError::Unavailable));
                            }
                        }
                        // A source with rows left over is not the page that
                        // was accepted: ending it would cut it short.
                        if self.line + 1 == spec.height
                            && !matches!(source.next_row(&mut self.row.clone()), Ok(false))
                            && !flawed!(leftover_rows_ignored)
                        {
                            return Err(EncodeError::SpecChanged);
                        }
                    } else {
                        // Short pages are padded white to the minimum length.
                        self.row.fill(0);
                    }
                    let command = raster_line(&self.row, spec.width, self.layout);
                    out[len..len + command.len()].copy_from_slice(&command);
                    len += command.len();
                    self.line += 1;
                    if self.line >= padded(spec.height, self.layout.min_lines) {
                        self.stage = Stage::End;
                    }
                }
                Stage::End => {
                    if room < 1 {
                        break;
                    }
                    let last = self.last_output_page();
                    let ends_job = last
                        || (flawed!(every_copy_ends_the_job) && self.page + 1 == self.pages.len());
                    out[len] = if ends_job { 0x1A } else { 0x0C };
                    len += 1;
                    boundary = Boundary::PageEnd {
                        page: self.page as u32,
                        copy: self.copy,
                    };
                    self.source = None;
                    self.page += 1;
                    if self.page == self.pages.len() {
                        self.page = 0;
                        self.copy += 1;
                    }
                    self.stage = if last { Stage::Done } else { Stage::Header };
                    // The engine may need to wait here: stop the chunk.
                    break;
                }
                Stage::Done => break,
            }
        }
        if len == 0 {
            Ok(Emit::Done)
        } else {
            Ok(Emit::Bytes { len, boundary })
        }
    }
}
