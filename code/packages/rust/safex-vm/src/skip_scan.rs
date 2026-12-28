//! # Looking for the next place a match could begin
//!
//! This is the one loop of the start skip ([`crate::skip`]) that reads the
//! text. It is kept on its own, behind [`scan`], so that it can be replaced
//! by a faster version without the VM noticing: [`StartScan`] is the interface,
//! [`SafeScan`] the safe code used when nothing else is injected. What a scan
//! must do is written on the trait and checked by [`crate::conformance`].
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
//!
//! ## Many bytes at once, without `unsafe`
//!
//! A loop that stops at the first member looks at one byte at a time. A loop
//! over a fixed 32-byte chunk that only **asks whether any byte could be a
//! member**, with no exit inside, is one the compiler can turn into vector
//! instructions by itself:
//!
//! ```text
//! chunk of 32 bytes  ->  any |= (byte == n)   for each  ->  one bool
//!                                                no: next chunk
//!                                                yes: find the exact byte
//! ```
//!
//! What "could be a member" asks depends on the set's [`Shape`], worked out
//! once when the pattern is compiled: up to three bytes are compared one by
//! one; a larger set is covered by at most four **ranges**, which may also
//! take in bytes that are not members. That is why a flagged chunk is checked
//! against the exact set: a question that says yes too often costs time, and
//! only one that says no wrongly could lose a match.

/// A set of UTF-8 lead bytes: what a [`StartScan`] looks for. It never holds a
/// continuation byte.
///
/// Besides the 256 bits it keeps how many bytes are in it and, while they are
/// few, which: a vectorised search compares many bytes of text with a handful
/// of values at once, and can choose that path without walking the bits. The
/// shape the built-in scan uses is worked out once, when the set is complete.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeadSet {
    bits: [u64; 4],
    count: u16,
    first: [u8; LeadSet::FEW],
    shape: Shape,
}

/// How [`scan`] asks a chunk whether it could hold a member.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shape {
    /// Byte by byte against the bit set: always right, never fast. The empty
    /// set, and a set not yet classified.
    #[default]
    Table,
    /// Exactly these bytes.
    One(u8),
    Two(u8, u8),
    Three(u8, u8, u8),
    /// A **superset** of the set as four ranges `(low, high - low)`, some of
    /// them repeats.
    Ranges([(u8, u8); 4]),
}

/// A deliberately wrong scan, so that the tests can be shown to catch it.
/// Production only ever uses [`Fault::Sound`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    Sound,
    /// A landing one byte late.
    #[cfg(test)]
    LateLanding,
    /// Bytes counted as characters.
    #[cfg(test)]
    CountsBytes,
    /// The bytes after the last whole chunk are not looked at.
    #[cfg(test)]
    SkipsTail,
    /// A flagged chunk is answered with its first byte, unchecked.
    #[cfg(test)]
    ChunkStart,
    /// A range is dropped instead of merged ([`LeadSet::drop_a_range`]).
    #[cfg(test)]
    DropsRun,
}

/// Bytes asked about at once.
const CHUNK: usize = 32;
/// Bytes looked at one by one first, so that a member close by (the common case
/// in dense text) costs no setting up.
const HEAD: usize = 9;

/// Is `byte` the second, third or fourth byte of a character?
fn is_continuation(byte: u8) -> bool {
    byte & 0xC0 == 0x80
}

impl LeadSet {
    /// At most this many bytes are listed by [`Self::few`].
    pub(crate) const FEW: usize = 3;

    /// The set of `bytes`, ready to be scanned for, so that an implementation
    /// of [`StartScan`] can be tested with sets of its own. A continuation byte
    /// is not a lead byte and is left out.
    ///
    /// ```
    /// use safex_vm::LeadSet;
    ///
    /// let set = LeadSet::from_bytes(b"xy");
    /// assert!(set.contains(b'x') && !set.contains(b'z'));
    /// ```
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut set = Self::default();
        for &byte in bytes {
            set.insert(byte);
        }
        set.classify();
        set
    }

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
        // Stale: classify again.
        self.shape = Shape::Table;
    }

    /// Work out the set's [`Shape`]. Call once, after the last [`Self::insert`];
    /// a set that is not classified is still searched correctly, byte by byte.
    pub(crate) fn classify(&mut self) {
        self.shape = match self.few() {
            Some(&[]) => Shape::Table,
            Some(&[a]) => Shape::One(a),
            Some(&[a, b]) => Shape::Two(a, b),
            Some(&[a, b, c]) => Shape::Three(a, b, c),
            _ => self.ranges(),
        };
    }

    /// The set's runs of consecutive bytes, the closest two merged until at
    /// most four are left.
    fn ranges(&self) -> Shape {
        let mut runs: Vec<(u8, u8)> = Vec::new();
        for byte in (0..=u8::MAX).filter(|&b| self.contains(b)) {
            match runs.last_mut() {
                // `run.1 < byte`, so the sum cannot overflow.
                Some(run) if run.1 + 1 == byte => run.1 = byte,
                _ => runs.push((byte, byte)),
            }
        }
        while runs.len() > 4 {
            let closest = (0..runs.len() - 1)
                .min_by_key(|&i| runs[i + 1].0 - runs[i].1)
                .unwrap_or(0);
            runs[closest].1 = runs[closest + 1].1;
            runs.remove(closest + 1);
        }
        let first = runs.first().copied().unwrap_or_default();
        let range = |i: usize| {
            let (low, high) = runs.get(i).copied().unwrap_or(first);
            (low, high - low)
        };
        Shape::Ranges([range(0), range(1), range(2), range(3)])
    }

    /// Broken on purpose, for a negative control: forget the last range.
    #[cfg(test)]
    pub(crate) fn drop_a_range(&mut self) {
        if let Shape::Ranges(mut ranges) = self.shape {
            let first = ranges[0];
            if let Some(last) = ranges.iter_mut().rev().find(|r| **r != first) {
                *last = first;
            }
            self.shape = Shape::Ranges(ranges);
        }
    }

    /// Is `byte` in the set?
    #[inline]
    #[must_use]
    pub fn contains(&self, byte: u8) -> bool {
        self.bits[usize::from(byte >> 6)] >> (byte & 63) & 1 == 1
    }

    /// How many distinct bytes the set holds.
    #[must_use]
    pub fn len(&self) -> usize {
        usize::from(self.count)
    }

    /// Does the set hold no byte?
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The set as 256 bits: byte `b` is bit `b & 63` of word `b >> 6`. A
    /// vectorised scan can build its own tables from this.
    #[must_use]
    pub fn bits(&self) -> [u64; 4] {
        self.bits
    }

    /// The bytes of the set, in the order they were added, if there are at
    /// most three.
    #[must_use]
    pub fn few(&self) -> Option<&[u8]> {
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

/// Where a [`StartScan`] stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scanned {
    /// The offset to go on from.
    pub landing: usize,
    /// The characters between the offset the scan began at and `landing`.
    pub scalars: u64,
}

/// Pass over the characters that cannot begin a match.
///
/// `hay` is UTF-8 and `from` a character boundary of it. The VM hands the
/// built-in scan a **cut** text: it ends at a boundary within the search and at
/// most `from + max_bytes`. An injected scanner gets only the bytes from where
/// the search stands to that cut, often much sooner, with `from = 0`. An
/// implementation must still handle any `from`, and honour `max_bytes` when the
/// text is longer, as the conformance suite checks.
///
/// A scanner's work is **not metered**: what bounds it is the bytes handed
/// over. An injected one is handed a growing window, so that all it is given,
/// over all of a call, is linear in what the call runs and passes. Stopping
/// early means being asked again, so do not read far past where you land.
///
/// A call passes from `from` towards the first character whose lead byte is in
/// `set`, and no more than `max_bytes` bytes. It must answer with:
///
/// - a `landing` in `from..=hay.len()`, at most `from + max_bytes`, on a
///   character boundary;
/// - a `landing` **never past** the first such character. Stopping early is
///   allowed (it only costs time); stopping late is not;
/// - `scalars`, exactly the number of characters in `hay[from..landing]`.
///
/// The VM does not take all of this on trust: see
/// [`crate::CheckedPattern::with_start_scan`] and
/// [`crate::CheckedPattern::with_trusted_start_scan`] for what it checks, and
/// [`crate::conformance::check_start_scan`] to test an implementation. A panic
/// in an implementation is not caught.
pub trait StartScan: std::fmt::Debug + Sync + std::panic::RefUnwindSafe {
    /// Pass over the characters from `from`, as the trait describes.
    fn scan(&self, hay: &[u8], from: usize, max_bytes: usize, set: &LeadSet) -> Scanned;
}

/// The scan used when nothing else is injected: safe code only.
#[derive(Clone, Copy, Debug, Default)]
pub struct SafeScan;

impl StartScan for SafeScan {
    fn scan(&self, hay: &[u8], from: usize, max_bytes: usize, set: &LeadSet) -> Scanned {
        let (landing, scalars) = scan(hay, from, max_bytes, set);
        Scanned { landing, scalars }
    }
}

/// Ask an injected scanner, and believe only what can be checked. `None` if
/// its answer breaks the contract.
///
/// Always checked: the landing lies within the cap and on a boundary, and the
/// count, which is taken again here, agrees. So what is charged is what was
/// passed, and never more than the budget pays for. Unless `trusted`, the
/// passed bytes are also read for a member of `set`, so that a late landing
/// cannot lose a match; that costs what scanning them does.
pub(crate) fn scan_injected(
    scanner: &dyn StartScan,
    trusted: bool,
    hay: &[u8],
    from: usize,
    max_bytes: usize,
    set: &LeadSet,
) -> Option<(usize, u64)> {
    let Scanned { landing, scalars } = scanner.scan(hay, from, max_bytes, set);
    if landing < from || landing - from > max_bytes {
        return None;
    }
    if hay.get(landing).is_some_and(|&b| is_continuation(b)) {
        return None;
    }
    // `None` past the end of `hay`.
    let passed = hay.get(from..landing)?;
    if !trusted && find(passed, set, Fault::Sound).is_some() {
        return None;
    }
    (count(passed) == scalars).then_some((landing, scalars))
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
    scan_with(hay, from, max_bytes, set, Fault::Sound)
}

/// [`scan`], with the fault of a negative control.
pub(crate) fn scan_with(
    hay: &[u8],
    from: usize,
    max_bytes: usize,
    set: &LeadSet,
    fault: Fault,
) -> (usize, u64) {
    let end = from.saturating_add(max_bytes).min(hay.len()).max(from);
    let window = hay.get(from..end).unwrap_or(&[]);
    let found = find(window, set, fault);
    #[cfg(test)]
    let found = if fault == Fault::LateLanding {
        found.map(|i| (i + 1).min(window.len()))
    } else {
        found
    };
    let to = match found {
        Some(i) => from + i,
        // No member below the cap: back to a character boundary, so that a
        // character the cap cuts is neither passed nor counted.
        None => {
            let mut to = end;
            while to > from && hay.get(to).is_some_and(|&b| is_continuation(b)) {
                to -= 1;
            }
            to
        }
    };
    let passed = hay.get(from..to).unwrap_or(&[]);
    #[cfg(test)]
    if fault == Fault::CountsBytes {
        return (to, passed.len() as u64);
    }
    (to, count(passed))
}

/// The characters that begin in `bytes`: every byte that does not continue one.
/// It is counted on its own, after the search, so the count is exact however
/// the search looked.
pub(crate) fn count(bytes: &[u8]) -> u64 {
    if bytes.is_ascii() {
        bytes.len() as u64
    } else {
        bytes.iter().filter(|&&b| !is_continuation(b)).count() as u64
    }
}

/// The first byte of `bytes` that is in `set`.
pub(crate) fn find(bytes: &[u8], set: &LeadSet, fault: Fault) -> Option<usize> {
    #[cfg(not(test))]
    let _ = fault;
    let head = bytes.len().min(HEAD);
    let (near, rest) = bytes.split_at(head);
    if let Some(i) = exact(near, set) {
        return Some(i);
    }
    let found = match set.shape {
        Shape::Table => exact(rest, set),
        Shape::One(a) => chunks(rest, set, fault, |x| x == a),
        Shape::Two(a, b) => chunks(rest, set, fault, |x| (x == a) | (x == b)),
        Shape::Three(a, b, c) => chunks(rest, set, fault, |x| (x == a) | (x == b) | (x == c)),
        // `x - low <= width`, wrapping, is `low <= x <= low + width`.
        Shape::Ranges([(a, i), (b, j), (c, k), (d, l)]) => chunks(rest, set, fault, |x| {
            (x.wrapping_sub(a) <= i)
                | (x.wrapping_sub(b) <= j)
                | (x.wrapping_sub(c) <= k)
                | (x.wrapping_sub(d) <= l)
        }),
    };
    found.map(|i| head + i)
}

/// The exact test, one byte at a time.
fn exact(bytes: &[u8], set: &LeadSet) -> Option<usize> {
    bytes.iter().position(|&b| set.contains(b))
}

/// Search `bytes` a chunk at a time: `may` must be true of every member of
/// `set`, and may be true of others.
fn chunks(bytes: &[u8], set: &LeadSet, fault: Fault, may: impl Fn(u8) -> bool) -> Option<usize> {
    #[cfg(not(test))]
    let _ = fault;
    let mut base = 0;
    // Whole chunks, each an array of known length, and the bytes left over.
    let (whole, rest) = bytes.as_chunks::<CHUNK>();
    for chunk in whole {
        // No early exit, on purpose: that is what lets the compiler ask about
        // many bytes at once.
        if chunk.iter().fold(false, |any, &b| any | may(b)) {
            #[cfg(test)]
            if fault == Fault::ChunkStart {
                return Some(base);
            }
            if let Some(i) = exact(chunk, set) {
                return Some(base + i);
            }
        }
        base += CHUNK;
    }
    #[cfg(test)]
    if fault == Fault::SkipsTail {
        return None;
    }
    exact(rest, set).map(|i| base + i)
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

    /// The first version of [`scan`], one byte at a time, kept as a second
    /// reference that works on bytes.
    fn scan_scalar(hay: &[u8], from: usize, max_bytes: usize, set: &LeadSet) -> (usize, u64) {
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
            scalars = scalars.saturating_sub(1);
        }
        (to, scalars)
    }

    fn set_of(chars: &str) -> LeadSet {
        let mut set = LeadSet::default();
        for c in chars.chars() {
            let mut buffer = [0; 4];
            set.insert(c.encode_utf8(&mut buffer).as_bytes()[0]);
        }
        set.classify();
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
        assert_eq!(got, scan_scalar(text.as_bytes(), from, max_bytes, set));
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

    /// One set of every shape; the last two need merging, or are empty.
    fn shaped() -> Vec<LeadSet> {
        [
            "x",
            "xy",
            "xyé",
            "0123456789",
            "0123456789x",
            "acegikmoqsuwy€😀é",
            "",
        ]
        .map(set_of)
        .to_vec()
    }

    #[test]
    fn every_shape_is_made() {
        let shapes: Vec<Shape> = shaped().iter().map(|s| s.shape).collect();
        assert!(matches!(
            shapes[..],
            [
                Shape::One(_),
                Shape::Two(..),
                Shape::Three(..),
                Shape::Ranges(_),
                Shape::Ranges(_),
                Shape::Ranges(_),
                Shape::Table
            ]
        ));
    }

    fn superset(set: &LeadSet) {
        if let Shape::Ranges(ranges) = set.shape {
            for byte in (0..=u8::MAX).filter(|&b| set.contains(b)) {
                assert!(
                    ranges.iter().any(|&(low, w)| byte.wrapping_sub(low) <= w),
                    "{byte:#x} in {set:?}"
                );
            }
        }
    }

    /// Seeded choices, with no dependency.
    struct Random(u64);

    impl Random {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }
    }

    /// Inputs long enough for the chunk loops: (text, from, max_bytes, set).
    /// Candidates at every position across the head, three chunks and the tail,
    /// from every alignment; caps inside multi-byte characters; and random
    /// texts and sets.
    fn long_inputs(mut visit: impl FnMut(&str, usize, usize, &LeadSet)) {
        for set in shaped() {
            let member = ['x', 'y', '7', 'a', 'é', '€']
                .into_iter()
                .find(|c| set.contains(c.to_string().as_bytes()[0]));
            for length in 0..=110 {
                let filler = "-".repeat(length);
                visit(&filler, 0, usize::MAX, &set);
                let Some(member) = member else {
                    continue;
                };
                for at in 0..=length {
                    let text = format!("{}{member}{}", &filler[..at], &filler[at..]);
                    visit(&text, 0, usize::MAX, &set);
                    visit(&text, at.min(length % 41), usize::MAX, &set);
                    visit(&text, 0, at, &set);
                    visit(&text, 0, at + 1, &set);
                }
            }
            for wide in ["é", "€", "😀"] {
                let text = wide.repeat(60);
                for max_bytes in 0..=text.len() {
                    visit(&text, 0, max_bytes, &set);
                    visit(&text, wide.len(), max_bytes, &set);
                }
            }
        }
        const LETTERS: [char; 8] = ['a', 'b', 'x', '7', ' ', 'é', '€', '😀'];
        let mut random = Random(0x5AFE_2100_0052);
        for _ in 0..10_000 {
            let mut set = LeadSet::default();
            for _ in 0..random.below(12) {
                // Lead bytes of the letters, and any ASCII byte.
                let byte = match random.below(3) {
                    0 => random.below(128) as u8,
                    _ => {
                        let c = LETTERS[random.below(8) as usize];
                        c.to_string().as_bytes()[0]
                    }
                };
                set.insert(byte);
            }
            set.classify();
            superset(&set);
            // Mostly filler, so that runs are long.
            let text: String = (0..random.below(300))
                .map(|_| match random.below(40) {
                    0 => LETTERS[random.below(8) as usize],
                    1..=8 => 'é',
                    _ => '.',
                })
                .collect();
            let mut from = random.below(text.len() as u64 + 1) as usize;
            while !text.is_char_boundary(from) {
                from -= 1;
            }
            let max_bytes = if random.below(2) == 0 {
                usize::MAX
            } else {
                random.below(320) as usize
            };
            visit(&text, from, max_bytes, &set);
        }
    }

    #[test]
    fn agrees_with_the_reference_across_chunks() {
        for set in shaped() {
            superset(&set);
        }
        long_inputs(|text, from, max_bytes, set| {
            check(text, from, max_bytes, set);
        });
    }

    /// Is `fault` told apart from the reference on any long input?
    fn told_apart(fault: Fault) -> bool {
        let mut apart = false;
        long_inputs(|text, from, max_bytes, set| {
            let mut set = *set;
            if fault == Fault::DropsRun {
                set.drop_a_range();
            }
            apart |= scan_with(text.as_bytes(), from, max_bytes, &set, fault)
                != reference(text, from, max_bytes, &set);
        });
        apart
    }

    #[test]
    fn broken_scans_are_caught() {
        assert!(!told_apart(Fault::Sound));
        for fault in [
            Fault::LateLanding,
            Fault::CountsBytes,
            Fault::SkipsTail,
            Fault::ChunkStart,
            Fault::DropsRun,
        ] {
            assert!(told_apart(fault), "{fault:?} is not caught");
        }
    }
}
