//! Seeded random *valid* Ingot-4 programs, for lock-step and mutation stimulus.
//!
//! The golden corpus is nine programs; a mutation sweep that uses only those
//! leaves faults in logic the corpus never reaches (register `R13`, a `JCN`
//! condition nobody tests, a fourth nested call).  [`random_program`] makes more
//! programs, each in-subset, deterministic in its seed, and guaranteed to halt.
//!
//! ```text
//!   [ body: n random instructions ][ HLT ][ sub 0 ][ sub 1 ] ... [ sub k ]
//!      |        |       |
//!      |        |       +-- JMS into a sub; a sub may JMS a *higher* numbered sub, ends in BBL
//!      |        +-- JCN / JUN jump only FORWARD (to a later instruction of the same block)
//!      +-- ADD SUB LD XCH LDM FIM CLB CLC IAC CMC CMA RAL RAR TCC TCS NOP
//! ```
//!
//! ## Why it always halts, and never leaves the subset
//!
//! * Every jump goes *forward* within its own block, calls go to a strictly
//!   higher-numbered sub, so the control-flow graph is acyclic: the run is at
//!   most the program's instruction count times a small constant.
//! * No opcode outside the 21 is ever generated.
//! * The one exception to "acyclic" is deliberate and rare: every fourth seed
//!   sprinkles a `BBL` into the *body*.  It pops an empty stack, which on the
//!   4004 and on Ingot-4 loads the (zero) bottom entry and jumps to address 0,
//!   so such a program loops.  It is bounded by the runner's step bound, and it
//!   exercises the stack pointer's wrap-around, which no halting program does.
//!
//! ## Where the code sits
//!
//! The code does not always start at address 0.  A program of `n` bytes is placed
//! at a seed-chosen offset inside one 256-byte *page*, after a `JUN` at address 0
//! that jumps to it, so the high bits of the PC, the stack entries and the jump
//! targets take both values.  (Without this every address stays below the program
//! length and PC bit 7 is never set.)  The page is 0 for [`random_program`], so the
//! whole image fits `W = 8`; [`random_program_in_page`] places it in a higher page
//! for `W = 12`.  The code stays inside its page, so a page-relative `JCN` target
//! never crosses a page boundary.
//!
//! The same seed gives the same bytes on every machine (xorshift64*).

/// Most body instructions one program may have (the image must fit 256 bytes).
pub const MAX_BODY: usize = 60;
/// Most subroutines.
const MAX_SUBS: usize = 4;
/// Most instructions in a subroutine, excluding its `BBL`.
const MAX_SUB_BODY: usize = 5;

/// xorshift64*: tiny, deterministic, good enough to pick opcodes.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A value in `0..n` (`n >= 1`).
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }

    fn nibble(&mut self) -> u8 {
        self.below(16) as u8
    }
}

/// One generated instruction, with jump targets still symbolic.
#[derive(Clone, Copy)]
enum Item {
    /// A one-byte instruction, already encoded.
    One(u8),
    /// `FIM`: opcode byte and data byte.
    Fim(u8, u8),
    /// `JCN cond, <item>` within the same block.
    Jcn(u8, usize),
    /// `JUN <item>` within the same block.
    Jun(usize),
    /// `JMS <sub>`.
    Jms(usize),
}

impl Item {
    fn len(self) -> usize {
        match self {
            Item::One(_) => 1,
            _ => 2,
        }
    }
}

/// The accumulator-group opcodes in the subset: `CLB CLC IAC CMC CMA RAL RAR TCC TCS`.
const ACC_GROUP: [u8; 9] = [0xF0, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF9];

/// A random item of a block (no control flow except forward jumps and calls).
///
/// `block_len` is the number of items in the block, `at` this item's index:
/// a jump may target `at + 1 ..= block_len - 1` (the block's last item always
/// exists: `HLT` or `BBL`).  `subs` are the subroutines this block may call.
fn random_item(
    rng: &mut Rng,
    at: usize,
    block_len: usize,
    calls: &[usize],
    underflow: bool,
) -> Item {
    // How many later items exist: at least 1, because `at` is never the block's last item
    // (the `HLT` or `BBL`), so a forward jump always has a target.
    let forward = block_len - 1 - at;
    match rng.below(20) {
        0 => Item::One(0x80 | rng.nibble()),     // ADD
        1 => Item::One(0x90 | rng.nibble()),     // SUB
        2 => Item::One(0xA0 | rng.nibble()),     // LD
        3 => Item::One(0xB0 | rng.nibble()),     // XCH
        4 | 5 => Item::One(0xD0 | rng.nibble()), // LDM
        6 => Item::Fim(0x20 | ((rng.below(8) as u8) << 1), rng.below(256) as u8),
        7..=11 => Item::One(ACC_GROUP[rng.below(ACC_GROUP.len())]),
        12 => Item::One(0x00), // NOP
        13 | 14 => Item::Jcn(rng.nibble(), at + 1 + rng.below(forward)),
        15 => Item::Jun(at + 1 + rng.below(forward)),
        16 | 17 if !calls.is_empty() => Item::Jms(calls[rng.below(calls.len())]),
        18 if underflow => Item::One(0xC0 | rng.nibble()), // BBL on whatever the stack holds
        _ => Item::One(0xA0 | rng.nibble()),
    }
}

/// A random valid program with `body` body instructions (clamped to
/// `1..=`[`MAX_BODY`]), deterministic in `seed`, placed in page 0.
///
/// ```
/// use ingot4_oracles::stimulus::random_program;
/// let a = random_program(7, 30);
/// assert_eq!(a, random_program(7, 30));
/// assert!(a.len() <= 256);
/// assert!(a.contains(&0x01)); // the HLT
/// ```
pub fn random_program(seed: u64, body: usize) -> Vec<u8> {
    random_program_in_page(seed, body, 0)
}

/// Like [`random_program`], with the code in 256-byte page `page` (`0..=15`;
/// larger values wrap).  The image is `page * 256 + offset + length` bytes long,
/// so a page above 0 needs `W = 12`.
///
/// ```
/// use ingot4_oracles::stimulus::random_program_in_page;
/// let rom = random_program_in_page(3, 20, 9);
/// assert!(rom.len() > 9 * 256);
/// assert_eq!(rom[0] & 0xF0, 0x40); // JUN to the code
/// assert_eq!(rom[0] & 0x0F, 9);    // ...in page 9
/// ```
pub fn random_program_in_page(seed: u64, body: usize, page: usize) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let body = body.clamp(1, MAX_BODY);
    let subs = 1 + rng.below(MAX_SUBS);
    let all_subs: Vec<usize> = (0..subs).collect();
    let underflow = seed % 4 == 3;

    // Block 0 is the body (ending in HLT); blocks 1.. are the subs (ending in BBL).
    let mut blocks: Vec<Vec<Item>> = Vec::new();
    let mut items = Vec::new();
    for at in 0..body {
        items.push(random_item(&mut rng, at, body + 1, &all_subs, underflow));
    }
    items.push(Item::One(0x01)); // HLT
    blocks.push(items);
    for s in 0..subs {
        let n = 1 + rng.below(MAX_SUB_BODY);
        let later: Vec<usize> = (s + 1..subs).collect();
        let mut items = Vec::new();
        for at in 0..n {
            items.push(random_item(&mut rng, at, n + 1, &later, false));
        }
        items.push(Item::One(0xC0 | rng.nibble())); // BBL
        blocks.push(items);
    }
    let length: usize = blocks.iter().flatten().map(|i| i.len()).sum();

    // Where the code starts: inside one page, after the `JUN` at address 0.
    let room = 256usize.saturating_sub(length + 2);
    let offset = if rng.below(4) == 0 {
        0
    } else {
        2 + rng.below(room.max(1))
    };
    let origin = (page % 16) * 256 + if offset + length <= 256 { offset } else { 0 };

    // Layout: the address of every item.
    let mut starts: Vec<Vec<usize>> = Vec::new();
    let mut addr = origin;
    for block in &blocks {
        let mut v = Vec::new();
        for item in block {
            v.push(addr);
            addr += item.len();
        }
        starts.push(v);
    }
    // Encode, resolving symbolic targets.
    let mut rom = vec![0u8; origin];
    if origin >= 2 {
        rom[0] = 0x40 | (origin >> 8) as u8;
        rom[1] = (origin & 0xFF) as u8;
    }
    for (b, block) in blocks.iter().enumerate() {
        for item in block {
            match *item {
                Item::One(op) => rom.push(op),
                Item::Fim(op, data) => rom.extend([op, data]),
                Item::Jcn(cond, to) => rom.extend([0x10 | cond, (starts[b][to] & 0xFF) as u8]),
                Item::Jun(to) => {
                    let t = starts[b][to];
                    rom.extend([0x40 | (t >> 8) as u8, (t & 0xFF) as u8]);
                }
                Item::Jms(sub) => {
                    let t = starts[1 + sub][0];
                    rom.extend([0x50 | (t >> 8) as u8, (t & 0xFF) as u8]);
                }
            }
        }
    }
    rom
}
