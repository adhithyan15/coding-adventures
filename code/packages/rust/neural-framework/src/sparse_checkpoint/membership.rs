//! Incremental reference membership over retained immutable V1 roots.

use super::{
    read_node, Error, RecordAddress, RecordSource, SnapshotAnchor, SparseCheckpoint,
    CHILDREN_OFFSET, DEPTH, EMPTY, FANOUT,
};
use std::{error, fmt};

const MAX_ROOTS: usize = 5;
const MAX_CANDIDATES: usize = 16;
const MAX_QUANTUM: usize = 128;
// Depth-first traversal leaves at most FANOUT - 1 siblings at each level.
const MAX_PENDING: usize = MAX_ROOTS + (FANOUT - 1) * DEPTH as usize;

/// A membership admission, traversal, or completion failure.
#[derive(Debug)]
pub enum MembershipError {
    RetainedRootCount { count: usize },
    ProfileMismatch { index: usize },
    CandidateCount { count: usize },
    InvalidCandidate { index: usize },
    DuplicateCandidate { index: usize },
    InvalidQuantum { quantum: usize },
    Record(Error),
    Incomplete,
    Failed,
}

impl fmt::Display for MembershipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RetainedRootCount { count } => write!(f, "too many retained roots: {count}"),
            Self::ProfileMismatch { index } => {
                write!(f, "retained root {index} has a different profile")
            }
            Self::CandidateCount { count } => {
                write!(f, "invalid membership candidate count: {count}")
            }
            Self::InvalidCandidate { index } => write!(f, "invalid membership candidate {index}"),
            Self::DuplicateCandidate { index } => {
                write!(f, "duplicate membership candidate {index}")
            }
            Self::InvalidQuantum { quantum } => {
                write!(f, "invalid membership scan quantum: {quantum}")
            }
            Self::Record(error) => write!(f, "membership scan could not verify a node: {error}"),
            Self::Incomplete => f.write_str("membership scan is incomplete"),
            Self::Failed => f.write_str("membership scan has failed"),
        }
    }
}

impl error::Error for MembershipError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Record(error) => Some(error),
            _ => None,
        }
    }
}

/// Completed reachability for the captured roots and ordered candidate batch.
pub struct MembershipReport {
    roots: [SnapshotAnchor; MAX_ROOTS],
    root_count: usize,
    candidates: [RecordAddress; MAX_CANDIDATES],
    candidate_count: usize,
    hits: u16,
}

impl MembershipReport {
    /// Return the opened root followed by the retained anchors in caller order.
    pub fn roots(&self) -> &[SnapshotAnchor] {
        &self.roots[..self.root_count]
    }

    /// Iterate over candidate addresses and their reachable bits in caller order.
    pub fn memberships(&self) -> impl ExactSizeIterator<Item = (RecordAddress, bool)> + '_ {
        self.candidates[..self.candidate_count]
            .iter()
            .copied()
            .enumerate()
            .map(|(index, address)| (address, self.hits & (1 << index) != 0))
    }
}

#[derive(Clone, Copy)]
struct Pending {
    digest: [u8; 32],
    level: u8,
}

/// One bounded, read-only traversal that owns the reader's RecordSource.
pub struct MembershipScan<S> {
    source: S,
    report: MembershipReport,
    pending: [Pending; MAX_PENDING],
    pending_len: usize,
    failed: bool,
}

impl<S: RecordSource> SparseCheckpoint<S> {
    /// Begin membership over the opened root and up to four additional roots.
    ///
    /// The application retains all these roots and reachable records and
    /// exposes them through this reader's source for the scan's lifetime.
    /// Admit one through sixteen distinct, nonzero node or page addresses.
    /// No record is requested by this operation.
    pub fn begin_membership(
        self,
        retained: &[SnapshotAnchor],
        candidates: &[RecordAddress],
    ) -> Result<MembershipScan<S>, MembershipError> {
        if retained.len() >= MAX_ROOTS {
            return Err(MembershipError::RetainedRootCount {
                count: retained.len(),
            });
        }
        if !(1..=MAX_CANDIDATES).contains(&candidates.len()) {
            return Err(MembershipError::CandidateCount {
                count: candidates.len(),
            });
        }
        for (index, anchor) in retained.iter().enumerate() {
            if anchor.profile != self.anchor.profile {
                return Err(MembershipError::ProfileMismatch { index });
            }
        }
        for (index, candidate) in candidates.iter().enumerate() {
            match *candidate {
                RecordAddress::Node(digest) | RecordAddress::Page(digest) if digest != EMPTY => {}
                _ => return Err(MembershipError::InvalidCandidate { index }),
            }
            if candidates[..index].contains(candidate) {
                return Err(MembershipError::DuplicateCandidate { index });
            }
        }

        let mut report = MembershipReport {
            roots: [self.anchor; MAX_ROOTS],
            root_count: 1 + retained.len(),
            candidates: [RecordAddress::Current; MAX_CANDIDATES],
            candidate_count: candidates.len(),
            hits: 0,
        };
        report.roots[1..report.root_count].copy_from_slice(retained);
        report.candidates[..report.candidate_count].copy_from_slice(candidates);

        let mut scan = MembershipScan {
            source: self.source,
            report,
            pending: [Pending {
                digest: EMPTY,
                level: 0,
            }; MAX_PENDING],
            pending_len: 0,
            failed: false,
        };
        // Keep the first occurrence of each root, then reverse for stack order.
        for index in 0..scan.report.root_count {
            let digest = scan.report.roots[index].snapshot.index_root;
            if digest != EMPTY
                && !scan.pending[..scan.pending_len]
                    .iter()
                    .any(|pending| pending.digest == digest)
            {
                scan.push(Pending {
                    digest,
                    level: DEPTH,
                });
            }
        }
        scan.pending[..scan.pending_len].reverse();
        Ok(scan)
    }
}

impl<S: RecordSource> MembershipScan<S> {
    fn push(&mut self, descriptor: Pending) {
        self.pending[self.pending_len] = descriptor;
        self.pending_len += 1;
    }

    /// Visit at most one through 128 descriptors. Return true when complete.
    ///
    /// A bad quantum can be corrected. A failed record read closes the scan.
    /// If the source unwinds, the panic propagates and the scan stays closed.
    pub fn advance(&mut self, quantum: usize) -> Result<bool, MembershipError> {
        if self.failed {
            return Err(MembershipError::Failed);
        }
        if !(1..=MAX_QUANTUM).contains(&quantum) {
            return Err(MembershipError::InvalidQuantum { quantum });
        }
        for _ in 0..quantum {
            if self.pending_len == 0 {
                break;
            }
            self.pending_len -= 1;
            let Pending { digest, level } = self.pending[self.pending_len];
            let address = if level == 0 {
                RecordAddress::Page(digest)
            } else {
                // The source can unwind after this descriptor was popped. Keep
                // the scan closed unless validation of this node returns.
                self.failed = true;
                let node =
                    read_node(&mut self.source, digest, level).map_err(MembershipError::Record)?;
                self.failed = false;
                let (children, _) = node[CHILDREN_OFFSET..].as_chunks::<32>();
                for &child in children.iter().rev() {
                    if child != EMPTY {
                        self.push(Pending {
                            digest: child,
                            level: level - 1,
                        });
                    }
                }
                RecordAddress::Node(digest)
            };
            if let Some(index) = self.report.candidates[..self.report.candidate_count]
                .iter()
                .position(|candidate| *candidate == address)
            {
                self.report.hits |= 1 << index;
            }
        }
        Ok(self.pending_len == 0)
    }

    /// Return root-bound membership only after successful complete traversal.
    /// Dropping the scan or reporting early releases the captured read source.
    pub fn finish(self) -> Result<MembershipReport, MembershipError> {
        if self.failed {
            return Err(MembershipError::Failed);
        }
        if self.pending_len != 0 {
            return Err(MembershipError::Incomplete);
        }
        Ok(self.report)
    }
}
