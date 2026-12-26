//! All randomness (RAD01 section 6).
//!
//! Draws are *counter based*: a draw is a hash of what it is about, not the
//! next value of a stream. So adding a device, or a new purpose, changes no
//! draw of an existing link.

/// What a draw is for. Numbers are only ever appended.
pub(crate) mod purpose {
    /// Is this byte damaged.
    pub(crate) const BYTE_DAMAGE: u64 = 1;
    /// Which of its bits flips.
    pub(crate) const WHICH_BIT: u64 = 2;
    /// Is this interferer on in this slot.
    pub(crate) const BURST: u64 = 3;
    /// Does this fault rule fire.
    pub(crate) const RULE: u64 = 4;
}

/// The finaliser of SplitMix64, as RAD01 writes it.
pub(crate) fn mix(z: u64) -> u64 {
    let z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The draw of `[purpose, sender, sender's transmission number, receiver,
/// index]` under `seed`.
pub(crate) fn draw(seed: u64, mut words: [u64; 5]) -> u64 {
    if flawed!(words_mixed_backwards) {
        words.reverse();
    }
    words.iter().fold(mix(seed), |h, w| mix(h ^ w))
}

/// Whether an event of `ppb` parts per billion happens on this draw.
pub(crate) fn happens(h: u64, ppb: u32) -> bool {
    ((u128::from(h) * 1_000_000_000) >> 64) < u128::from(ppb)
}
