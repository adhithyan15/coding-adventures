//! Reusable Merkle tree primitive with inclusion proofs (MERKLE00).
//!
//! One verified implementation per language, all byte-compatible. The hash
//! function is injected, so this crate has no algorithm opinions and no
//! dependencies: leaf hash is `H(0x00 || data)`, node hash is
//! `H(0x01 || left || right)`, odd levels duplicate their last node, and an
//! empty leaf set is an explicit error, never a default root.

use std::fmt;

/// Failures of Merkle tree construction and proving. Verification itself
/// never fails: it answers accept/reject, failing closed on hostile bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MerkleError {
    /// No leaves were supplied; no root exists for nothing.
    EmptyTree,
    /// Proof requested outside `0..leaves`.
    IndexOutOfRange {
        /// The requested index.
        index: usize,
        /// The leaf count.
        leaves: usize,
    },
    /// The injected hash returned the wrong digest size.
    BadDigestSize {
        /// Expected bytes per the declared size.
        expected: usize,
        /// Bytes actually returned.
        got: usize,
    },
}

impl fmt::Display for MerkleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MerkleError::EmptyTree => write!(f, "empty leaf set has no root"),
            MerkleError::IndexOutOfRange { index, leaves } => {
                write!(f, "leaf index {index} out of range for {leaves} leaves")
            }
            MerkleError::BadDigestSize { expected, got } => {
                write!(f, "hash provider returned {got} bytes, declared {expected}")
            }
        }
    }
}

impl std::error::Error for MerkleError {}

/// An explicitly injected hash function plus its fixed digest size.
#[derive(Debug, Clone, Copy)]
pub struct HashFn {
    digest_size: usize,
    hash: fn(&[u8]) -> Vec<u8>,
}

impl HashFn {
    /// Bind a digest size (at least 1 byte) and a deterministic hash.
    /// Collision resistance is an assumption of the function, not
    /// something this crate proves.
    pub fn new(digest_size: usize, hash: fn(&[u8]) -> Vec<u8>) -> Result<Self, MerkleError> {
        if digest_size == 0 {
            return Err(MerkleError::BadDigestSize {
                expected: 1,
                got: 0,
            });
        }
        Ok(Self { digest_size, hash })
    }

    fn apply(&self, input: &[u8]) -> Result<Vec<u8>, MerkleError> {
        let out = (self.hash)(input);
        if out.len() != self.digest_size {
            return Err(MerkleError::BadDigestSize {
                expected: self.digest_size,
                got: out.len(),
            });
        }
        Ok(out)
    }
}

/// An inclusion proof: sibling hashes leaf-to-root, each tagged with
/// whether the sibling sits left. Directions stored, never derived, so
/// verification needs no index arithmetic that could panic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proof {
    /// `(sibling_hash, sibling_is_left)` from leaf level upward.
    pub siblings: Vec<(Vec<u8>, bool)>,
}

/// A Merkle tree over an ordered leaf list. Levels are stored expanded
/// (odd levels repeat their last node), so every proof step has a real
/// sibling and proving indexes nothing that might not exist.
#[derive(Debug, Clone)]
pub struct MerkleTree {
    hash: HashFn,
    levels: Vec<Vec<Vec<u8>>>,
    root: Vec<u8>,
    leaves: usize,
}

impl MerkleTree {
    /// Build over an ordered leaf list. Rejects empty input and digest
    /// sizes the provider does not honor.
    pub fn new(leaves: &[Vec<u8>], hash: HashFn) -> Result<Self, MerkleError> {
        if leaves.is_empty() {
            return Err(MerkleError::EmptyTree);
        }
        let mut level: Vec<Vec<u8>> = Vec::with_capacity(leaves.len());
        for leaf in leaves {
            level.push(Self::leaf_hash(&hash, leaf)?);
        }
        let mut levels = Vec::new();
        loop {
            if level.len() > 1 && level.len() % 2 == 1 {
                if let Some(last) = level.last().cloned() {
                    level.push(last);
                }
            }
            if level.len() == 1 {
                break;
            }
            let mut next = Vec::with_capacity(level.len().div_ceil(2));
            let (pairs, rest) = level.as_chunks::<2>();
            debug_assert!(rest.is_empty(), "odd levels expand before pairing");
            for pair in pairs {
                next.push(Self::node_hash(&hash, &pair[0], &pair[1])?);
            }
            levels.push(std::mem::replace(&mut level, next));
        }
        // By the loop guard `level` holds exactly the root here.
        let root = level.pop().expect("single root by loop guard");
        Ok(Self {
            hash,
            levels,
            root,
            leaves: leaves.len(),
        })
    }

    /// The root hash bytes.
    pub fn root(&self) -> &[u8] {
        &self.root
    }

    /// The leaf count.
    pub fn len(&self) -> usize {
        self.leaves
    }

    /// Trees are never empty (the constructor rejects that), but the
    /// predicate keeps `len` honest for future API-compatible states.
    pub fn is_empty(&self) -> bool {
        self.leaves == 0
    }

    /// Prove membership of leaf `index`. Refuses out-of-range indices
    /// typed; every sibling in the proof exists by expanded storage.
    pub fn prove(&self, index: usize) -> Result<Proof, MerkleError> {
        if index >= self.leaves {
            return Err(MerkleError::IndexOutOfRange {
                index,
                leaves: self.leaves,
            });
        }
        let mut siblings = Vec::with_capacity(self.levels.len());
        let mut at = index;
        for level in &self.levels {
            // Expanded storage guarantees even length: every even slot has
            // `slot + 1`, every odd slot has `slot - 1`. The descent keeps
            // `at` inside the level (`at/2 < len/2` each round).
            let (sib, is_left) = if at.is_multiple_of(2) {
                (&level[at + 1], false)
            } else {
                (&level[at - 1], true)
            };
            siblings.push((sib.clone(), is_left));
            at /= 2;
        }
        Ok(Proof { siblings })
    }

    /// Accept or reject a claimed membership. Never throws on hostile
    /// proof bytes: wrong lengths, wrong directions, and tampered hashes
    /// all recompute to a non-root and return `false`.
    pub fn verify(&self, root: &[u8], leaf: &[u8], proof: &Proof) -> bool {
        let Ok(mut acc) = Self::leaf_hash(&self.hash, leaf) else {
            return false;
        };
        for (sibling, is_left) in &proof.siblings {
            if sibling.len() != self.hash.digest_size {
                return false;
            }
            let mut input = Vec::with_capacity(1 + 2 * self.hash.digest_size);
            input.push(0x01);
            if *is_left {
                input.extend_from_slice(sibling);
                input.extend_from_slice(&acc);
            } else {
                input.extend_from_slice(&acc);
                input.extend_from_slice(sibling);
            }
            let Ok(next) = self.hash.apply(&input) else {
                return false;
            };
            acc = next;
        }
        acc.as_slice() == root
    }

    fn leaf_hash(hash: &HashFn, data: &[u8]) -> Result<Vec<u8>, MerkleError> {
        let mut input = Vec::with_capacity(1 + data.len());
        input.push(0x00);
        input.extend_from_slice(data);
        hash.apply(&input)
    }

    fn node_hash(hash: &HashFn, left: &[u8], right: &[u8]) -> Result<Vec<u8>, MerkleError> {
        let mut input = Vec::with_capacity(1 + left.len() + right.len());
        input.push(0x01);
        input.extend_from_slice(left);
        input.extend_from_slice(right);
        hash.apply(&input)
    }
}
