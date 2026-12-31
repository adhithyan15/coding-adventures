//! # rv-symex: concrete-PC path enumeration for RV32I
//!
//! The first slice of VOS-029a ([VOS-029a](https://github.com/adhithyan15/coding-adventures/issues/23467),
//! VOS30 section 10 item 1): enumerate every structural path through a
//! little-endian RV32I byte image, decoding with
//! `riscv-simulator::decode`, forking both directions of every branch with
//! a concrete program counter, and failing closed when the fork budget or
//! the path capacity runs out.
//!
//! ## What this crate does not do (later slices, same issue)
//!
//! * No symbolic values: branch directions are structural, so infeasible
//!   paths are listed alongside feasible ones. That matches the coverage
//!   obligation (VOS30 section 3.1: every path, feasible or not) — the
//!   differential against the concrete simulator (next slice) decides
//!   feasibility by replay.
//! * No register, memory or CSR modelling: `jal` follows its immediate,
//!   `jalr` ends the path as [`PathEnd::Indirect`], CSR and system
//!   instructions advance or halt without effects. Trap entry and CSR
//!   modelling are explicitly out of VOS-029 (VOS30 section 10).
//! * No proof output: per-path obligations, the SAT replay and the `pick`
//!   X3 consume the [`PathSet`] this crate produces.
//!
//! ## Shape
//!
//! The crate is `no_std`, has no `unsafe`, no static and no allocation:
//! every set is a fixed-capacity array and every bound is a named
//! constant. State moves by value; errors and truncations are values.
//! Class **C** (contract component): SH2-SH11, SH13-SH15 — loops are
//! `for i in 0..K`, indexing is by the loop variable or `get`, widths
//! are fixed, ends are values. Every `None` arm below names the
//! invariant that makes it unreachable; each stays a single line so the
//! unreachable surface stays visible and small.

#![no_std]
#![forbid(unsafe_code)]

/// The most paths one enumeration can cover. A fork beyond this fails
/// the run closed ([`Truncation::TooManyForks`]), never silently.
pub const MAX_PATHS: usize = 64;

/// The most instructions one path can hold. A longer walk fails the run
/// closed ([`Truncation::PathTooLong`]), never silently.
pub const MAX_STEPS: usize = 256;

/// The most bytes one enumeration reads. The image travels by value, so
/// its capacity is named here, not assumed.
pub const MAX_IMAGE: usize = 1024;

/// The most walk visits one run makes: every visit completes a path or
/// truncates, and completions stop at `MAX_PATHS`.
pub const MAX_VISITS: usize = 65;

/// A validated fork budget: `1..=MAX_PATHS`.
///
/// Zero would cover nothing and anything past `MAX_PATHS` could not be
/// stored; both are refused at construction, not clamped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ForkLimit(u32);

impl ForkLimit {
    /// `Some` budget for `1..=MAX_PATHS`, `None` otherwise.
    pub fn new(limit: u32) -> Option<ForkLimit> {
        if limit >= 1 && (limit as usize) <= MAX_PATHS {
            Some(ForkLimit(limit))
        } else {
            None
        }
    }

    /// The budget.
    pub fn get(self) -> u32 {
        self.0
    }
}

/// Why a path stopped. Every variant is a fact about the image, never a
/// failure of the enumerator.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PathEnd {
    /// The PC left the image: nothing to fetch.
    OutOfImage,
    /// A `jalr` (or other register-indirect jump): the target is a value
    /// this slice does not track.
    Indirect,
    /// `ecall` or `mret`: control leaves the enumerated code. (`ebreak`
    /// decodes as `ecall`.)
    Halt,
    /// An instruction the decoder does not know, a branch with a
    /// reserved `funct3`, a system instruction outside the priv set, or a
    /// pass with a missing immediate: the enumerator stops the path
    /// instead of guessing through it.
    UnknownInsn,
    /// A computed target inside the image but off the 4-byte grid. RV32I
    /// without the C extension cannot land there; real hardware traps,
    /// and traps are out of VOS-029.
    Misaligned,
}

/// One structural path: the PCs visited in order and why it stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Path {
    /// Visited PCs; only the first `len` entries mean anything.
    pcs: [u32; MAX_STEPS],
    /// How many entries of `pcs` the walk visited.
    len: u32,
    /// Why the path stopped.
    end: PathEnd,
}

impl Path {
    /// The visited PCs and how many entries of the array they fill.
    pub fn pcs(self) -> ([u32; MAX_STEPS], u32) {
        (self.pcs, self.len)
    }

    /// Why the path stopped.
    pub fn end(self) -> PathEnd {
        self.end
    }
}

/// The covered paths, in first-visit order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PathSet {
    /// Covered paths; only the first `count` entries mean anything.
    paths: [Path; MAX_PATHS],
    /// How many entries of `paths` are covered.
    count: u32,
}

impl PathSet {
    /// The covered paths and how many entries of the array they fill.
    pub fn paths(self) -> ([Path; MAX_PATHS], u32) {
        (self.paths, self.count)
    }
}

/// Why a run stopped before covering everything. Either variant means
/// the returned set is partial; there is no silent partial result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Truncation {
    /// A fork past the [`ForkLimit`], or more paths than [`MAX_PATHS`].
    TooManyForks,
    /// A path past [`MAX_STEPS`] instructions.
    PathTooLong,
}

/// The outcome of an enumeration: full coverage, or the covered prefix
/// with the reason coverage stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EnumerateOutcome {
    /// Every structural path is in the set.
    Covered(PathSet),
    /// `covered` holds the finished paths; `reason` says what stopped
    /// the run. Re-run with a bigger image slice, a bigger budget, or —
    /// for a loop — a cut point (a later slice).
    Truncated {
        covered: PathSet,
        reason: Truncation,
    },
}

/// The jump target `pc + imm`: the address, or how the path ends when
/// there is no landing there. Out of the address space reads as leaving
/// the image; inside it but off the 4-byte grid is misaligned (RV32I has
/// no compressed landing there, and traps are out of VOS-029).
fn target(pc: u32, imm: i32) -> Result<u32, PathEnd> {
    // Exact: `pc <= u32::MAX` and `|imm| <= 2^31`, so the sum fits `i64`.
    let t = pc as i64 + imm as i64;
    if t < 0 || t > u32::MAX as i64 {
        Err(PathEnd::OutOfImage)
    } else if t & 3 != 0 {
        Err(PathEnd::Misaligned)
    } else {
        Ok(t as u32)
    }
}

/// Store one finished path. Callers check capacity first, so the store
/// always lands; the `if let` keeps the function total.
fn store(covered: PathSet, path: Path) -> PathSet {
    let mut out = covered;
    if let Some(slot) = out.paths.get_mut(covered.count as usize) {
        *slot = path;
        out.count += 1;
    }
    out
}

/// A truncated run, in one line, so every unreachable `None` arm below
/// stays a single visible line.
fn truncated(covered: PathSet, reason: Truncation) -> EnumerateOutcome {
    EnumerateOutcome::Truncated { covered, reason }
}

/// Enumerate every structural path from `entry` through the first `len`
/// bytes of the RV32I image `image`.
///
/// Decoding uses `riscv-simulator::decode`; the PC stays concrete and
/// every conditional branch forks both directions against `limit`. The
/// walk is depth-first, paths complete in first-visit order with their
/// full prefix, and the run is [`EnumerateOutcome::Covered`] exactly
/// when no fork, path or step was left unexplored.
pub fn enumerate(
    image: [u8; MAX_IMAGE],
    len: u32,
    entry: u32,
    limit: ForkLimit,
) -> EnumerateOutcome {
    let blank = Path {
        pcs: [0; MAX_STEPS],
        len: 0,
        end: PathEnd::OutOfImage,
    };
    let mut covered = PathSet {
        paths: [blank; MAX_PATHS],
        count: 0,
    };
    // Pending forks, depth-first: the resume PC, the length of the
    // prefix that led to the fork, and the prefixes packed flat
    // (`slot * MAX_STEPS + i`). One slot per path plus the entry: a
    // full stack means more paths than `MAX_PATHS` can hold.
    let mut pending_pc = [entry; MAX_PATHS];
    let mut pending_len = [0u32; MAX_PATHS];
    let mut pending_prefix = [0u32; MAX_PATHS * MAX_STEPS];
    let mut pending_count = 1u32;
    let mut forks = 0u32;

    for _visit in 0..MAX_VISITS {
        if pending_count == 0 {
            break;
        }
        pending_count -= 1;
        let slot = pending_count as usize;
        // Unreachable: `slot` counts outstanding pushes, at most
        // `MAX_PATHS`, so both reads land.
        let (mut pc, prefix_len) = match (
            pending_pc.get(slot).copied(),
            pending_len.get(slot).copied(),
        ) {
            (Some(pc), Some(prefix_len)) => (pc, prefix_len),
            _ => return truncated(covered, Truncation::TooManyForks),
        };
        let mut path = blank;
        let prefix_base = slot * MAX_STEPS;
        for i in 0..MAX_STEPS {
            if (i as u32) >= prefix_len {
                break;
            }
            // Unreachable: `slot < MAX_PATHS` and `i < MAX_STEPS`.
            path.pcs[i] = match pending_prefix.get(prefix_base + i) {
                Some(v) => *v,
                None => return truncated(covered, Truncation::TooManyForks),
            };
        }
        path.len = prefix_len;
        let mut end: Option<PathEnd> = None;
        for _step in 0..MAX_STEPS {
            if (pc as u64) + 4 > len as u64 {
                end = Some(PathEnd::OutOfImage);
                break;
            }
            let base = pc as usize;
            let mut raw = [0u8; 4];
            #[allow(clippy::needless_range_loop)]
            for i in 0..4 {
                // Unreachable past a truthful `len`; a lying `len`
                // reads as the image ending here, never as bytes.
                match image.get(base + i) {
                    Some(b) => raw[i] = *b,
                    None => end = Some(PathEnd::OutOfImage),
                }
                if end.is_some() {
                    break;
                }
            }
            if end.is_some() {
                break;
            }
            let word = u32::from_le_bytes(raw);
            // Full exactly when the path holds `MAX_STEPS`: the walk
            // is longer than the capacity, so the run truncates.
            if let Some(slot) = path.pcs.get_mut(path.len as usize) {
                *slot = pc;
                path.len += 1;
            } else {
                return truncated(covered, Truncation::PathTooLong);
            }
            let decoded = riscv_simulator::decode::decode(word, pc as i32);
            let mnemonic = decoded.mnemonic.as_str();
            let is_branch = mnemonic == "beq"
                || mnemonic == "bne"
                || mnemonic == "blt"
                || mnemonic == "bge"
                || mnemonic == "bltu"
                || mnemonic == "bgeu";
            if is_branch {
                // Unreachable: the decoder always fills `imm` for
                // these mnemonics; a decoder change truncates the
                // run closed instead of guessing.
                let imm = match decoded.fields.get("imm").copied() {
                    Some(imm) => imm,
                    None => return truncated(covered, Truncation::TooManyForks),
                };
                if forks >= limit.get() {
                    return truncated(covered, Truncation::TooManyForks);
                }
                forks += 1;
                match target(pc, imm) {
                    Ok(taken) => {
                        let push = pending_count as usize;
                        // Unreachable past the fork budget: at most
                        // `MAX_PATHS` pushes stand outstanding.
                        match (pending_pc.get_mut(push), pending_len.get_mut(push)) {
                            (Some(ppc), Some(plen)) => {
                                *ppc = taken;
                                *plen = path.len;
                            }
                            _ => return truncated(covered, Truncation::TooManyForks),
                        }
                        let flat = push * MAX_STEPS;
                        for i in 0..MAX_STEPS {
                            if (i as u32) >= path.len {
                                break;
                            }
                            // Unreachable: `push < MAX_PATHS`,
                            // `i < MAX_STEPS`.
                            match pending_prefix.get_mut(flat + i) {
                                Some(slot) => *slot = path.pcs[i],
                                None => return truncated(covered, Truncation::TooManyForks),
                            }
                        }
                        pending_count += 1;
                        // Exact: the fetch above put `pc + 4` inside
                        // `len <= MAX_IMAGE`, far from `u32::MAX`.
                        pc = pc.wrapping_add(4);
                    }
                    Err(taken_end) => {
                        // The taken side has no landing: it is a path
                        // that ends at once, recorded here, while the
                        // walk continues down the fall-through. No
                        // capacity check: a stub consumes exactly one
                        // fork, forks stop at `MAX_PATHS`, and at most
                        // one completion rides each visit, so a stub
                        // store can never be the 65th — the completion
                        // check below is the load-bearing one.
                        let mut stub = path;
                        stub.end = taken_end;
                        covered = store(covered, stub);
                        // Exact: same fetch bound as above.
                        pc = pc.wrapping_add(4);
                    }
                }
            } else if mnemonic == "jal" {
                // Unreachable: the decoder always fills `imm` for
                // `jal`; a decoder change truncates the run closed.
                let imm = match decoded.fields.get("imm").copied() {
                    Some(imm) => imm,
                    None => return truncated(covered, Truncation::TooManyForks),
                };
                match target(pc, imm) {
                    Ok(t) => pc = t,
                    Err(landing) => {
                        end = Some(landing);
                        break;
                    }
                }
            } else if mnemonic == "jalr" {
                end = Some(PathEnd::Indirect);
                break;
            } else if mnemonic == "ecall" || mnemonic == "mret" {
                end = Some(PathEnd::Halt);
                break;
            } else if mnemonic == "branch_unknown"
                || mnemonic == "system_unknown"
                || mnemonic.starts_with("UNKNOWN")
            {
                end = Some(PathEnd::UnknownInsn);
                break;
            } else {
                // Exact: the fetch above put `pc + 4` inside
                // `len <= MAX_IMAGE`, far from `u32::MAX`.
                pc = pc.wrapping_add(4);
            }
        }
        match end {
            Some(reached) => {
                path.end = reached;
                if covered.count >= MAX_PATHS as u32 {
                    return truncated(covered, Truncation::TooManyForks);
                }
                covered = store(covered, path);
            }
            // The step budget ran out with the walk still going: the
            // path is longer than `MAX_STEPS`.
            None => {
                return truncated(covered, Truncation::PathTooLong);
            }
        }
    }
    EnumerateOutcome::Covered(covered)
}
