//! Record trees: length-prefixed records, each saying its own size and type.
//!
//! ```text
//!   [09 02 ..config..][09 04 ..interface..][07 05 ..endpoint..][05 24 ..class..]
//!    ^  ^              depth 1              depth 2             unknown: kept
//!    |  tag
//!    length
//! ```
//!
//! Records arrive as a flat run of bytes; the tree comes from the schema, which
//! says which tags may be a record's parent. Formats with true containers
//! (a value that holds further records) are supported too, with an explicit
//! stack. Either way there is no recursion, and every record must be at least
//! as long as its header, so the walk always moves forward.

use alloc::vec::Vec;
use core::fmt::Write;

use crate::listing::Listing;
use crate::record::{uint_at, Endian, Record, Value};
use crate::{widen, Error, ErrorKind};

/// Where a record's tag and length are.
#[derive(Clone, Copy, Debug)]
pub struct Framing {
    pub tag_at: u8,
    pub len_at: u8,
    /// 1 or 2 bytes.
    pub len_width: u8,
    pub len_endian: Endian,
    /// Bytes of tag and length together.
    pub header: u8,
    pub len_includes_header: bool,
}

/// One known record type.
#[derive(Clone, Copy, Debug)]
pub struct TagSpec {
    pub tag: u8,
    /// The layout of the whole record, header included.
    pub record: &'static Record,
    /// Tags that may be the parent: the latest earlier record with one of
    /// them is. Empty means no requirement.
    pub parents: &'static [u8],
    /// Longer records than the layout are allowed; the extra is preserved.
    pub allow_extra: bool,
    /// If set, the record's first `n` bytes are its own and the rest of its
    /// length holds child records.
    pub container: Option<u8>,
}

/// A rule across records. `field` indices refer to the tag's layout.
#[derive(Clone, Copy, Debug)]
pub enum TreeRule {
    /// The first record must have this tag, and there is only one of it.
    Root(u8),
    /// This field of record `tag` equals the total input length.
    TotalLength { tag: u8, field: u8 },
    /// This field equals the number of `child` records under this record,
    /// counting distinct values of child field `distinct_by` if given.
    ChildCount {
        tag: u8,
        field: u8,
        child: u8,
        distinct_by: Option<u8>,
    },
    /// No two `tag` records under the same parent share this field.
    Unique { tag: u8, field: u8 },
}

#[derive(Clone, Copy, Debug)]
pub struct TlvSchema {
    pub framing: Framing,
    pub tags: &'static [TagSpec],
    /// Keep unknown tags (as opaque records) or reject them.
    pub keep_unknown: bool,
    pub rules: &'static [TreeRule],
    pub max_nodes: u16,
    pub max_depth: u8,
}

/// One record. Records are listed in input order.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TlvNode<'a> {
    pub tag: u8,
    pub depth: u8,
    /// Index of the parent in the returned list.
    pub parent: Option<usize>,
    pub offset: u64,
    /// Empty for an unknown tag.
    pub values: Vec<Value<'a>>,
    /// Bytes not covered by `values`: all of an unknown record.
    pub extra: &'a [u8],
}

impl TlvSchema {
    pub fn spec(&self, tag: u8) -> Option<&TagSpec> {
        self.tags.iter().find(|t| t.tag == tag)
    }

    pub fn check(&self) -> bool {
        let f = self.framing;
        let header_ok = f.tag_at < f.header
            && (1..=2).contains(&f.len_width)
            && f.len_at
                .checked_add(f.len_width)
                .is_some_and(|end| end <= f.header);
        header_ok
            && self.tags.iter().enumerate().all(|(i, t)| {
                !self
                    .tags
                    .iter()
                    .skip(i.saturating_add(1))
                    .any(|u| u.tag == t.tag)
                    && t.record.check()
                    && t.container.is_none_or(|c| {
                        c >= f.header && t.record.fixed_len() == Some(usize::from(c))
                    })
            })
    }

    /// The length of the record starting `rest`, header included.
    fn length(&self, rest: &[u8], at: u64) -> Result<(u8, usize), Error> {
        let f = self.framing;
        let header = usize::from(f.header);
        let bytes = rest
            .get(..header)
            .ok_or(Error::new(at, ErrorKind::Truncated))?;
        let bad = Error::new(at, ErrorKind::BadSchema);
        let tag = *bytes.get(usize::from(f.tag_at)).ok_or(bad)?;
        let start = usize::from(f.len_at);
        let len_bytes = start
            .checked_add(usize::from(f.len_width))
            .and_then(|end| bytes.get(start..end))
            .ok_or(bad)?;
        let fold = |acc: usize, &b: &u8| (acc << 8) | usize::from(b);
        let declared = match f.len_endian {
            Endian::Big => len_bytes.iter().fold(0, fold),
            Endian::Little => len_bytes.iter().rev().fold(0, fold),
        };
        let total = if f.len_includes_header {
            declared
        } else {
            declared.saturating_add(header)
        };
        // A record shorter than its header (above all, length 0) would not
        // move the walk forward.
        if total < header.max(1) {
            return Err(Error::new(at, ErrorKind::BadLength));
        }
        if total > rest.len() {
            return Err(Error::new(at, ErrorKind::Truncated));
        }
        Ok((tag, total))
    }

    /// Parses all of `input`.
    pub fn parse<'a>(&self, input: &'a [u8]) -> Result<Vec<TlvNode<'a>>, Error> {
        let mut nodes: Vec<TlvNode<'a>> = Vec::new();
        // The latest node index for each tag, so finding a parent is O(1).
        let mut latest: [Option<usize>; 256] = [None; 256];
        // Open containers: (end offset, node index).
        let mut open: Vec<(usize, usize)> = Vec::new();
        let mut pos = 0usize;
        loop {
            while open.last().is_some_and(|&(end, _)| end <= pos) {
                open.pop();
            }
            if pos >= input.len() {
                break;
            }
            let at = widen(pos);
            let limit = open.last().map_or(input.len(), |&(end, _)| end);
            let rest = input
                .get(pos..limit)
                .ok_or(Error::new(at, ErrorKind::BadLength))?;
            let (tag, total) = self.length(rest, at)?;
            let record = rest
                .get(..total)
                .ok_or(Error::new(at, ErrorKind::Truncated))?;
            if nodes.len() >= usize::from(self.max_nodes) {
                return Err(Error::new(at, ErrorKind::TooManyNodes));
            }
            let spec = self.spec(tag);
            let container = open.last().map(|&(_, i)| i);
            let (parent, values, used) = match spec {
                Some(s) => {
                    let parent = if s.parents.is_empty() {
                        container
                    } else {
                        let found = s
                            .parents
                            .iter()
                            .filter_map(|&p| latest.get(usize::from(p)).copied().flatten())
                            .max();
                        Some(found.ok_or(Error::new(at, ErrorKind::Orphan { tag }))?)
                    };
                    let own = match s.container {
                        Some(n) => record
                            .get(..usize::from(n))
                            .ok_or(Error::new(at, ErrorKind::BadLength))?,
                        None => record,
                    };
                    let (values, used) = s.record.split(own, at).map_err(|e| {
                        // Short inside a complete record: the length byte lies.
                        if e.kind == ErrorKind::Truncated {
                            Error::new(at, ErrorKind::BadLength)
                        } else {
                            e
                        }
                    })?;
                    if used < own.len() && !s.allow_extra {
                        return Err(Error::new(at, ErrorKind::BadLength));
                    }
                    s.record.validate(&values, at)?;
                    (parent, values, used)
                }
                None if self.keep_unknown => {
                    // An unknown record hangs under the latest known one.
                    let parent = nodes.iter().rposition(|n| !n.values.is_empty());
                    (container.or(parent), Vec::new(), 0)
                }
                None => return Err(Error::new(at, ErrorKind::WrongType { tag })),
            };
            let depth = match parent.and_then(|p| nodes.get(p)) {
                Some(p) => p.depth.saturating_add(1),
                None => 0,
            };
            if depth > self.max_depth {
                return Err(Error::new(at, ErrorKind::TooDeep));
            }
            let index = nodes.len();
            let is_container = spec.and_then(|s| s.container);
            let own_end = is_container.map_or(total, usize::from);
            nodes.push(TlvNode {
                tag,
                depth,
                parent,
                offset: at,
                values,
                extra: record.get(used..own_end).unwrap_or(&[]),
            });
            if spec.is_some() {
                if let Some(slot) = latest.get_mut(usize::from(tag)) {
                    *slot = Some(index);
                }
            }
            if is_container.is_some() {
                if open.len() >= usize::from(self.max_depth) {
                    return Err(Error::new(at, ErrorKind::TooDeep));
                }
                open.push((pos.saturating_add(total), index));
            }
            pos = pos.saturating_add(own_end);
        }
        self.apply_rules(&nodes, widen(input.len()))?;
        Ok(nodes)
    }

    fn apply_rules(&self, nodes: &[TlvNode<'_>], total: u64) -> Result<(), Error> {
        for rule in self.rules {
            match *rule {
                TreeRule::Root(tag) => {
                    if nodes.first().map(|n| n.tag) != Some(tag) {
                        return Err(Error::new(0, ErrorKind::WrongType { tag }));
                    }
                    if let Some(second) = nodes.iter().skip(1).find(|n| n.tag == tag) {
                        return Err(Error::new(second.offset, ErrorKind::Duplicate { field: 0 }));
                    }
                }
                TreeRule::TotalLength { tag, field } => {
                    for n in nodes.iter().filter(|n| n.tag == tag) {
                        if uint_at(&n.values, field) != Some(total) {
                            return Err(Error::new(n.offset, ErrorKind::Mismatch { field }));
                        }
                    }
                }
                TreeRule::ChildCount {
                    tag,
                    field,
                    child,
                    distinct_by,
                } => {
                    for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.tag == tag) {
                        let children = nodes
                            .iter()
                            .filter(|c| c.tag == child && c.parent == Some(i));
                        let got = match distinct_by {
                            None => children.count(),
                            Some(by) => {
                                let mut seen: Vec<u64> = Vec::new();
                                for c in children {
                                    if let Some(v) = uint_at(&c.values, by) {
                                        if !seen.contains(&v) {
                                            seen.push(v);
                                        }
                                    }
                                }
                                seen.len()
                            }
                        };
                        let expected = uint_at(&n.values, field).unwrap_or(0);
                        if expected != widen(got) {
                            return Err(Error::new(
                                n.offset,
                                ErrorKind::CountMismatch {
                                    expected,
                                    got: widen(got),
                                },
                            ));
                        }
                    }
                }
                TreeRule::Unique { tag, field } => {
                    // Quadratic, over at most `max_nodes` records.
                    for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.tag == tag) {
                        let value = uint_at(&n.values, field);
                        if nodes.iter().take(i).any(|m| {
                            m.tag == tag
                                && m.parent == n.parent
                                && uint_at(&m.values, field) == value
                        }) {
                            return Err(Error::new(n.offset, ErrorKind::Duplicate { field }));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// The canonical writer. The result is parsed back and compared, so a list
    /// of nodes that does not describe one consistent tree is refused.
    pub fn encode(&self, nodes: &[TlvNode<'_>]) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        for n in nodes {
            let bad = Error::new(widen(out.len()), ErrorKind::BadInput);
            if nodes.len() > usize::from(self.max_nodes) || n.extra.len() > 0xFFFF {
                return Err(bad);
            }
            if !n.values.is_empty() {
                let spec = self.spec(n.tag).ok_or(bad)?;
                spec.record.encode_into(&n.values, &mut out)?;
            }
            out.extend_from_slice(n.extra);
        }
        if self.parse(&out)? != nodes {
            return Err(Error::new(0, ErrorKind::BadInput));
        }
        Ok(out)
    }

    /// An indented listing. Unknown records show only tag and size.
    pub fn describe(&self, nodes: &[TlvNode<'_>], out: &mut Listing) {
        for n in nodes {
            // Writing to a `Listing` cannot fail.
            let _ = write!(out, "{:04x} ", n.offset);
            for _ in 0..n.depth {
                let _ = out.write_str("  ");
            }
            match self.spec(n.tag) {
                Some(s) => {
                    let _ = out.write_str(s.record.name);
                    s.record.describe(&n.values, out);
                    if !n.extra.is_empty() {
                        let _ = write!(out, " extra=[{} bytes]", n.extra.len());
                    }
                }
                None => {
                    let _ = write!(out, "unknown type={:#x} [{} bytes]", n.tag, n.extra.len());
                }
            }
            let _ = out.write_str("\n");
        }
    }
}
