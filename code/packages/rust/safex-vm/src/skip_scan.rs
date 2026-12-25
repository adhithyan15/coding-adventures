//! # Looking for the next place a match could begin
//!
//! This is the one loop of the start skip ([`crate::skip`]) that reads the
//! text. It is kept on its own, behind [`scan`], so that it can be replaced
//! by a faster version (one that looks at many bytes at once) without the VM
//! noticing. What it must do is fixed by the tests below, which compare it
//! with a plain walk over `char`s.
//!
//! ## Lead bytes
//!
//! UTF-8 writes a character as one to four bytes, and the first one, the
//! **lead byte**, is never confused with the others:
//!
//! ```text
//! 'a'   61                  lead byte 0x61
//! 'é'   C3 A9               lead byte 0xC3, then a continuation byte
//! '€'   E2 82 AC            lead byte 0xE2, then two
//! '😀'  F0 9F 98 80         lead byte 0xF0, then three
//! ```
//!
//! Every continuation byte has the form `10xxxxxx` (`0x80..=0xBF`), and no
//! lead byte does. So a set of lead bytes can be searched for byte by byte, a
//! hit is always the start of a character, and counting the bytes that are not
//! continuation bytes counts the characters.

/// A set of UTF-8 lead bytes.
///
/// Besides the 256 bits it keeps how many bytes are in it and, while they are
/// few, which: a vectorised search compares many bytes of text with a handful
/// of values at once, and can choose that path without walking the bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LeadSet {
    bits: [u64; 4],
    count: u16,
    first: [u8; LeadSet::FEW],
}

/// Is `byte` the second, third or fourth byte of a character?
fn is_continuation(byte: u8) -> bool {
    byte & 0xC0 == 0x80
}

impl LeadSet {
    /// At most this many bytes are listed by [`Self::few`].
    pub(crate) const FEW: usize = 3;

    /// Add a lead byte. A continuation byte is not one and is left out: a
    /// search must never stop inside a character.
    pub(crate) fn insert(&mut self, byte: u8) {
        if is_continuation(byte) || self.contains(byte) {
            return;
        }
        if let Some(slot) = self.first.get_mut(usize::from(self.count)) {
            *slot = byte;
        }
        self.bits[usize::from(byte >> 6)] |= 1 << (byte & 63);
        self.count += 1;
    }

    /// Is `byte` in the set?
    #[inline]
    pub(crate) fn contains(&self, byte: u8) -> bool {
        self.bits[usize::from(byte >> 6)] >> (byte & 63) & 1 == 1
    }

    /// How many distinct bytes the set holds.
    #[allow(dead_code)] // for a vectorised search, and the tests
    pub(crate) fn len(&self) -> usize {
        usize::from(self.count)
    }

    /// The bytes of the set, in the order they were added, if there are at
    /// most [`Self::FEW`].
    #[allow(dead_code)] // for a vectorised search, and the tests
    pub(crate) fn few(&self) -> Option<&[u8]> {
        self.first.get(..self.len())
    }

    /// Broken on purpose, for a negative control: forget the highest byte.
    #[cfg(test)]
    pub(crate) fn forget_highest(&mut self) {
        let bytes: Vec<u8> = (0..=u8::MAX).filter(|&b| self.contains(b)).collect();
        *self = Self::default();
        for &byte in bytes.iter().take(bytes.len().saturating_sub(1)) {
            self.insert(byte);
        }
    }
}

/// Pass over the characters of `hay`, from byte `from`, whose lead byte is not
/// in `set`, looking at no more than `max_bytes` bytes. Returns where it
/// stopped and how many characters it passed.
///
/// It stops at the first character whose lead byte is in the set and begins
/// below `from + max_bytes`. If there is none, it stops at the last character
/// boundary at or below `from + max_bytes` (and the end of `hay`): a
/// character that would be cut by the cap is **not** passed, and not counted.
///
/// `hay` must be UTF-8 and `from` a character boundary of it, so the answer is
/// one too, and lies in `from..=hay.len()`.
///
/// ```text
/// hay = "xx é y"   set = {y}   from = 0
/// max_bytes = 100  -> (6, 5)    the y at byte 6 is found; x x _ é _ passed
/// max_bytes = 4    -> (3, 3)    byte 4 is inside é, so é is not passed
/// ```
pub(crate) fn scan(hay: &[u8], from: usize, max_bytes: usize, set: &LeadSet) -> (usize, u64) {
    let end = from.saturating_add(max_bytes).min(hay.len());
    let mut scalars = 0_u64;
    for (i, &byte) in hay.get(from..end).unwrap_or(&[]).iter().enumerate() {
        if set.contains(byte) {
            return (from + i, scalars);
        }
        scalars += u64::from(!is_continuation(byte));
    }
    let mut to = end.max(from);
    let inside = |at: usize| hay.get(at).is_some_and(|&b| is_continuation(b));
    if inside(to) {
        while to > from && inside(to) {
            to -= 1;
        }
        // Its lead byte was counted above, but the character was not passed.
        scalars = scalars.saturating_sub(1);
    }
    (to, scalars)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same answer, found by walking `char`s. A replacement for [`scan`]
    /// must agree with it.
    fn reference(text: &str, from: usize, max_bytes: usize, set: &LeadSet) -> (usize, u64) {
        let end = from.saturating_add(max_bytes).min(text.len());
        let mut scalars = 0;
        for (i, c) in text[from..].char_indices() {
            let at = from + i;
            let candidate = at < end && set.contains(text.as_bytes()[at]);
            if candidate || at + c.len_utf8() > end {
                return (at, scalars);
            }
            scalars += 1;
        }
        (text.len(), scalars)
    }

    fn set_of(chars: &str) -> LeadSet {
        let mut set = LeadSet::default();
        for c in chars.chars() {
            let mut buffer = [0; 4];
            set.insert(c.encode_utf8(&mut buffer).as_bytes()[0]);
        }
        set
    }

    fn check(text: &str, from: usize, max_bytes: usize, set: &LeadSet) -> (usize, u64) {
        let got = scan(text.as_bytes(), from, max_bytes, set);
        assert_eq!(
            got,
            reference(text, from, max_bytes, set),
            "{text:?} from {from} max {max_bytes} set {set:?}"
        );
        assert!(text.is_char_boundary(got.0));
        got
    }

    #[test]
    fn an_ascii_set() {
        let set = set_of("xy");
        assert_eq!(check("aaaaxaa", 0, usize::MAX, &set), (4, 4));
        assert_eq!(check("aaaaxaa", 5, usize::MAX, &set), (7, 2));
        assert_eq!(check("x", 0, usize::MAX, &set), (0, 0));
        assert_eq!(check("", 0, usize::MAX, &set), (0, 0));
    }

    #[test]
    fn multi_byte_lead_bytes() {
        for (wanted, at) in [("é", 4), ("€", 6), ("😀", 9)] {
            let set = set_of(wanted);
            assert_eq!(check("abcdé€😀", 0, usize::MAX, &set).0, at, "{wanted}");
        }
        // The same lead byte as é: the scan may stop at a character that is
        // not the one, never pass the one.
        assert_eq!(check("aaè", 0, usize::MAX, &set_of("é")), (2, 2));
    }

    #[test]
    fn a_landing_on_the_last_byte() {
        let text = "éééz";
        assert_eq!(
            check(text, 0, usize::MAX, &set_of("z")),
            (text.len() - 1, 3)
        );
        assert_eq!(
            check(text, 0, text.len(), &set_of("z")),
            (text.len() - 1, 3)
        );
    }

    #[test]
    fn max_bytes_stopping_mid_text() {
        let set = set_of("z");
        assert_eq!(check("aaaaaaz", 0, 3, &set), (3, 3));
        // The candidate is at the cap, so it is not looked at.
        assert_eq!(check("aaz", 0, 2, &set), (2, 2));
        assert_eq!(check("aaz", 0, 0, &set), (0, 0));
    }

    #[test]
    fn max_bytes_stopping_inside_a_scalar_keeps_the_count_exact() {
        let set = set_of("z");
        for (text, width) in [("aéz", 2), ("a€z", 3), ("a😀z", 4)] {
            for cut in 1..width {
                assert_eq!(check(text, 0, 1 + cut, &set), (1, 1), "{text} {cut}");
            }
            assert_eq!(check(text, 0, 1 + width, &set), (1 + width, 2), "{text}");
        }
    }

    /// Every text of up to five characters of one to four bytes, from every
    /// boundary, with every cap.
    #[test]
    fn agrees_with_the_reference_on_every_short_input() {
        const LETTERS: [char; 5] = ['a', 'b', 'é', '€', '😀'];
        let sets = ["", "a", "b", "é", "€", "😀", "bé", "ab€😀"].map(set_of);
        let mut texts = vec![String::new()];
        let mut shorter = texts.clone();
        for _ in 0..5 {
            shorter = shorter
                .iter()
                .flat_map(|t| LETTERS.iter().map(move |&c| format!("{t}{c}")))
                .collect();
            texts.extend_from_slice(&shorter);
        }
        for text in &texts {
            for set in &sets {
                for from in (0..=text.len()).filter(|&i| text.is_char_boundary(i)) {
                    for max_bytes in 0..=text.len() - from + 1 {
                        check(text, from, max_bytes, set);
                    }
                }
            }
        }
    }

    #[test]
    fn a_set_knows_its_size_and_its_few_bytes() {
        let mut set = LeadSet::default();
        assert_eq!((set.len(), set.few()), (0, Some(&[][..])));
        for byte in [b'x', b'a', b'x', 0x80, 0xBF] {
            set.insert(byte);
        }
        assert_eq!((set.len(), set.few()), (2, Some(&b"xa"[..])));
        assert!(!set.contains(0x80));
        set.insert(0xC3);
        assert_eq!(set.few(), Some(&[b'x', b'a', 0xC3][..]));
        set.insert(0xF0);
        assert_eq!((set.len(), set.few()), (4, None));
        set.forget_highest();
        assert!(!set.contains(0xF0) && set.contains(0xC3));
    }
}
