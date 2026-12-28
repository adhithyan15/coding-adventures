//! # Sabotage controls: wrong copies of the document
//!
//! A check that cannot fail checks nothing. Each entry below is one edit of the document text
//! that breaks one rule of GPU00 section 2; the same pipeline must report it SAT with a
//! counterexample that the interpreter and the Rust model disagree on.
//!
//! | id | rule broken (GPU00) |
//! |---|---|
//! | `G-add` | `ADD` subtracts (2.3) |
//! | `G-cmp-replaces` | `CMP` replaces the mask instead of ANDing into it (2.4) |
//! | `G-mnot-raw` | `MNOT` complements the stored mask, not `m_eff` (2.4) |
//! | `G-end-no-freeze` | `END` does not freeze register and colour writes (2.3) |
//! | `G-done-sticks` | slot 0 does not clear `done` (2.4) |
//! | `G-out-unmasked` | `OUT` ignores the mask (2.3) |
//! | `G-display-late` | `d` loads the old `c` (3.2) |
//! | `G-rds-x` | `RDS X` forgets the lane number (2.1) |
//! | `G-init-done` | reset sets `done` (7.7) |

/// One named edit: replace the only occurrence of `from` with `to`.
#[derive(Clone, Copy, Debug)]
pub struct Sabotage {
    /// The control id.
    pub id: &'static str,
    /// What is wrong.
    pub what: &'static str,
    /// The text replaced; it must occur exactly once.
    pub from: &'static str,
    /// The replacement.
    pub to: &'static str,
}

impl Sabotage {
    /// The sabotaged document. A `from` that is missing or ambiguous is an error: an edit
    /// that silently did nothing would be a control that controls nothing.
    pub fn apply(&self, source: &str) -> Result<String, String> {
        match source.matches(self.from).count() {
            1 => Ok(source.replacen(self.from, self.to, 1)),
            n => Err(format!("{}: the target text occurs {n} times", self.id)),
        }
    }
}

/// The controls of the step obligation.
pub const STEP: [Sabotage; 8] = [
    Sabotage {
        id: "G-add",
        what: "ADD subtracts",
        from: "then a + b",
        to: "then a - b",
    },
    Sabotage {
        id: "G-cmp-replaces",
        what: "CMP replaces the mask",
        from: "then active and holds",
        to: "then holds",
    },
    Sabotage {
        id: "G-mnot-raw",
        what: "MNOT complements the stored mask",
        from: "if is_mnot(byte) then not active",
        to: "if is_mnot(byte) then active",
    },
    Sabotage {
        id: "G-end-no-freeze",
        what: "END does not freeze writes",
        from: "-> Bool = not done_eff(done, t) and m_eff(moff, t)",
        to: "-> Bool = m_eff(moff, t)",
    },
    Sabotage {
        id: "G-done-sticks",
        what: "slot 0 does not clear done",
        from: "bit(done, 0) and t != bits<4>(0)",
        to: "bit(done, 0)",
    },
    Sabotage {
        id: "G-out-unmasked",
        what: "OUT ignores the mask",
        from: "if is_out(byte) and live(moff, done, t)",
        to: "if is_out(byte) and not done_eff(done, t)",
    },
    Sabotage {
        id: "G-display-late",
        what: "the display copy loads the old c",
        from: "then next_c(c, r0, r1, r2, r3, moff, done, byte, t) else d",
        to: "then c else d",
    },
    Sabotage {
        id: "G-rds-x",
        what: "RDS X forgets the lane number",
        from: "then concat(g, lane_id)",
        to: "then concat(g, bits<2>(0))",
    },
];

/// The controls of the initial-state obligation.
pub const INIT: [Sabotage; 1] = [Sabotage {
    id: "G-init-done",
    what: "reset leaves done set",
    from: "done == bits<1>(0))",
    to: "done == bits<1>(1))",
}];
