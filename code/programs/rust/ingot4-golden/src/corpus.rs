//! The corpus table: the recorded expectation from PF46 section 10.3 (as
//! amended by the owner decisions of PF46 section 16) for each golden program.
//!
//! PF46 section 10.3 was measured on 2026-12-07 with the Rust `nib-compiler`
//! and `intel4004-simulator`, which is oracle 1 of the lock-step run.  So this
//! table guards against *drift* (`check` fails if either oracle, or the
//! committed image, stops producing these numbers); it is **not** independent evidence
//! that the numbers are correct.  The test
//! `the_pf46_10_3_hex_images_match_the_generated_corpus` reads the hex images
//! straight from the spec so the spec and the fixtures cannot drift apart.
//!
//! U1 has no row in PF46 section 10.3 (only "per 07d"); its numbers were
//! measured here, on the same two oracles, and carry the same caveat.

/// How an input is turned into a binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The committed `<name>.hex` is the *input*: an image `nib-compiler` produced from
    /// `<name>.nib` (that equality is verified by `nib-compiler`'s own tests, since LANG106
    /// forbids this program from depending on the Route-A compiler).  `<name>.nib` stays
    /// committed as the readable source but this program never reads it.
    Nib,
    /// `<name>.asm`, assembled by `intel-4004-assembler` (hand-assembled cases).
    Asm,
}

impl Kind {
    /// The extension of the input file this program reads: `hex` for [`Kind::Nib`],
    /// `asm` for [`Kind::Asm`].
    pub fn extension(self) -> &'static str {
        match self {
            Kind::Nib => "hex",
            Kind::Asm => "asm",
        }
    }
}

/// One golden program and its expected result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Golden {
    /// Id, also the file stem (`G1` -> `G1.nib`, `G1.hex`, `G1.expect.json`).
    pub name: &'static str,
    /// Input kind.
    pub kind: Kind,
    /// Image length in bytes.
    pub bytes: usize,
    /// Instructions retired up to and including `HLT`.
    pub steps: u64,
    /// Expected non-zero registers as `(index, value)`; every other register is 0.
    pub regs: &'static [(usize, u8)],
}

/// The corpus: G1-G7, G5e and U1.  All halt with `ACC = 0` and `CY = 0`.
pub const CORPUS: [Golden; 9] = [
    Golden {
        name: "G1",
        kind: Kind::Nib,
        bytes: 12,
        steps: 11,
        regs: &[(2, 5), (3, 7), (4, 12)],
    },
    Golden {
        name: "G2",
        kind: Kind::Nib,
        bytes: 32,
        steps: 31,
        regs: &[(3, 1), (4, 1), (5, 2), (6, 3), (7, 5), (8, 8), (9, 13)],
    },
    Golden {
        name: "G3",
        kind: Kind::Nib,
        bytes: 18,
        steps: 15,
        regs: &[(1, 6), (2, 6)],
    },
    Golden {
        name: "G4",
        kind: Kind::Nib,
        bytes: 8,
        steps: 5,
        regs: &[(2, 1), (3, 11)],
    },
    Golden {
        name: "G5",
        kind: Kind::Nib,
        bytes: 26,
        steps: 21,
        regs: &[(2, 3), (3, 9), (4, 1), (5, 3)],
    },
    Golden {
        name: "G5e",
        kind: Kind::Nib,
        bytes: 26,
        steps: 20,
        regs: &[(2, 4), (3, 1), (5, 3)],
    },
    Golden {
        name: "G6",
        kind: Kind::Nib,
        bytes: 41,
        steps: 101,
        regs: &[(1, 12), (2, 12), (3, 12), (4, 4), (5, 4)],
    },
    Golden {
        name: "G7",
        kind: Kind::Nib,
        bytes: 37,
        steps: 180,
        regs: &[(1, 1), (2, 13), (3, 5), (4, 7), (5, 7)],
    },
    Golden {
        name: "U1",
        kind: Kind::Asm,
        bytes: 15,
        steps: 15,
        regs: &[(2, 9), (3, 2), (4, 1), (5, 1)],
    },
];

/// Look a golden program up by exact name.  A name that is not in the table
/// (including anything with `..` or a separator) is simply `None`.
pub fn find(name: &str) -> Option<&'static Golden> {
    CORPUS.iter().find(|g| g.name == name)
}

impl Golden {
    /// The expected 16 registers.
    pub fn expected_registers(&self) -> [u8; 16] {
        let mut out = [0u8; 16];
        for &(i, v) in self.regs {
            out[i] = v;
        }
        out
    }
}
