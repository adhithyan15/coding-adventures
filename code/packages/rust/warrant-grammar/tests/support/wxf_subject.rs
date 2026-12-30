// The subject of tests/wxf_array.rs (VOS-D025): eight cells, each 0 or 1, in a byte array.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cells {
    pub cells: [u8; 8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Total {
    pub n: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Idle,
    Run(u8),
}

pub fn tally(s: Cells) -> Total {
    Total { n: s.cells.iter().filter(|&&c| c != 0).count() as u8 }
}

pub fn lowest(s: Cells) -> Pick {
    match s.cells.iter().position(|&c| c != 0) {
        Some(i) => Pick::Run(i as u8),
        None => Pick::Idle,
    }
}

pub fn highest(s: Cells) -> Pick {
    match s.cells.iter().rposition(|&c| c != 0) {
        Some(i) => Pick::Run(i as u8),
        None => Pick::Idle,
    }
}

/// VOS-D101: the state-producing step. An out-of-range position leaves the
/// state unchanged, matching `set_matches_the_model`.
pub fn set(s: Cells, i: u8, on: bool) -> Cells {
    let mut cells = s.cells;
    if (i as usize) < cells.len() {
        cells[i as usize] = u8::from(on);
    }
    Cells { cells }
}
