//! Members of the two containers the fetched corpora arrive in (IC19 4.3).
//!
//! - A **zip** file, read through the repository `zip` crate.
//! - A **zip window**: a byte range cut out of a large zip and pinned by
//!   digest. It has no central directory, so members are found by walking
//!   local headers from the start. The walk ends at the first thing that is
//!   not a whole member, which in a window is normally the cut-off last one.
//!
//! ```text
//!   window: [PK34 name data][PK34 name data][PK34 na|   <- cut here
//! ```
//!
//! Both are untrusted input. Sizes are checked against [`ArchiveLimits`]
//! **before** anything is inflated, so a small file cannot ask for gigabytes,
//! and member names are only ever labels: nothing here writes a file.

use zip::{crc32, raw_inflate, ZipReader};

/// Maximums applied to one archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArchiveLimits {
    /// Members listed.
    pub max_members: usize,
    /// Uncompressed bytes of one member.
    pub max_member_bytes: usize,
    /// Uncompressed bytes of all members together.
    pub max_total_bytes: usize,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_members: 20_000,
            max_member_bytes: 1 << 24,
            max_total_bytes: 1 << 29,
        }
    }
}

/// Why an archive was refused. No variant quotes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveError {
    /// Not a readable zip, or not a window that starts at a member.
    Malformed,
    /// Over `max_members` or `max_total_bytes`.
    TooLarge,
    /// A member failed to decompress or did not match its checksum.
    Member,
}

impl std::fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Malformed => "malformed archive",
            Self::TooLarge => "archive over its limits",
            Self::Member => "archive member does not decompress",
        })
    }
}

impl std::error::Error for ArchiveError {}

/// One member: its name (untrusted) and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The name the archive gives it.
    pub name: String,
    /// Its uncompressed bytes.
    pub bytes: Vec<u8>,
}

/// File members that were not handed over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// Members stored in a way that is not read.
    pub others: usize,
    /// Names (untrusted) of members over `max_member_bytes`.
    pub oversized: Vec<String>,
}

/// Compressed bytes read from one zip may total this many times its length.
/// Honest members do not overlap, so their sum is below the length; entries
/// that all point at the same data would otherwise inflate it again and again.
const COMPRESSED_PER_ARCHIVE_BYTE: usize = 2;

struct Budget<'a> {
    limits: &'a ArchiveLimits,
    members: usize,
    total: usize,
}

impl Budget<'_> {
    /// Counts one member. `Ok(false)`: skip it, it alone is too large.
    fn admit(&mut self, size: usize) -> Result<bool, ArchiveError> {
        self.members = self.members.saturating_add(1);
        if self.members > self.limits.max_members {
            return Err(ArchiveError::TooLarge);
        }
        if size > self.limits.max_member_bytes {
            return Ok(false);
        }
        self.total = self.total.saturating_add(size);
        if self.total > self.limits.max_total_bytes {
            return Err(ArchiveError::TooLarge);
        }
        Ok(true)
    }
}

/// Calls `each` with every file member of a zip no larger than
/// `max_member_bytes`; returns the larger ones that were left out.
pub fn for_each_zip_member(
    data: &[u8],
    limits: &ArchiveLimits,
    each: &mut dyn FnMut(Member),
) -> Result<LeftOut, ArchiveError> {
    let reader = ZipReader::new(data).map_err(|_| ArchiveError::Malformed)?;
    let mut budget = Budget {
        limits,
        members: 0,
        total: 0,
    };
    let mut left_out = LeftOut::default();
    let mut compressed = 0usize;
    for entry in reader.entries() {
        if entry.is_directory {
            continue;
        }
        let size = usize::try_from(entry.size).map_err(|_| ArchiveError::TooLarge)?;
        if budget.admit(size)? {
            let packed =
                usize::try_from(entry.compressed_size).map_err(|_| ArchiveError::TooLarge)?;
            compressed = compressed.saturating_add(packed);
            if compressed > data.len().saturating_mul(COMPRESSED_PER_ARCHIVE_BYTE) {
                return Err(ArchiveError::TooLarge);
            }
            let bytes = reader.read(entry).map_err(|_| ArchiveError::Member)?;
            each(Member {
                name: entry.name.clone(),
                bytes,
            });
        } else {
            left_out.oversized.push(entry.name.clone());
        }
    }
    Ok(left_out)
}

/// The fixed part of a local file header.
const LOCAL_HEADER: usize = 30;

struct Local<'a> {
    name: &'a [u8],
    method: u16,
    checksum: u32,
    size: usize,
    data: &'a [u8],
    next: usize,
}

/// The whole member whose header starts at `at`, if there is one.
fn local(window: &[u8], at: usize) -> Option<Local<'_>> {
    let header = window.get(at..at.checked_add(LOCAL_HEADER)?)?;
    let word = |i: usize| {
        let pair = header.get(i..i.checked_add(2)?)?;
        Some(u16::from_le_bytes(pair.try_into().ok()?))
    };
    let long = |i: usize| {
        let quad = header.get(i..i.checked_add(4)?)?;
        Some(u32::from_le_bytes(quad.try_into().ok()?))
    };
    // Signature, and no "sizes follow the data" or encryption flags: without
    // the sizes here the next member cannot be found.
    if long(0)? != 0x0403_4B50 || word(6)? & 0x0009 != 0 {
        return None;
    }
    let compressed = usize::try_from(long(18)?).ok()?;
    let size = usize::try_from(long(22)?).ok()?;
    let name_start = at.checked_add(LOCAL_HEADER)?;
    let name_end = name_start.checked_add(usize::from(word(26)?))?;
    let start = name_end.checked_add(usize::from(word(28)?))?;
    let next = start.checked_add(compressed)?;
    Some(Local {
        name: window.get(name_start..name_end)?,
        method: word(8)?,
        checksum: long(14)?,
        size,
        data: window.get(start..next)?,
        next,
    })
}

/// Calls `each` with every whole member of a zip window, as
/// [`for_each_zip_member`] does. Members stored with a method other than
/// stored or deflate are counted as left out.
pub fn for_each_window_member(
    window: &[u8],
    limits: &ArchiveLimits,
    each: &mut dyn FnMut(Member),
) -> Result<LeftOut, ArchiveError> {
    let mut budget = Budget {
        limits,
        members: 0,
        total: 0,
    };
    let (mut at, mut left_out) = (0usize, LeftOut::default());
    while let Some(member) = local(window, at) {
        at = member.next;
        if member.name.ends_with(b"/") {
            continue;
        }
        if !budget.admit(member.size)? {
            let name = String::from_utf8_lossy(member.name).into_owned();
            left_out.oversized.push(name);
            continue;
        }
        if !matches!(member.method, 0 | 8) {
            left_out.others = left_out.others.saturating_add(1);
            continue;
        }
        let bytes = if member.method == 0 {
            member.data.to_vec()
        } else {
            let cap = i64::try_from(member.size).map_err(|_| ArchiveError::TooLarge)?;
            raw_inflate(member.data, cap).map_err(|_| ArchiveError::Member)?
        };
        if bytes.len() != member.size || crc32(&bytes, 0) != member.checksum {
            return Err(ArchiveError::Member);
        }
        each(Member {
            name: String::from_utf8_lossy(member.name).into_owned(),
            bytes,
        });
    }
    if at == 0 {
        return Err(ArchiveError::Malformed);
    }
    Ok(left_out)
}
