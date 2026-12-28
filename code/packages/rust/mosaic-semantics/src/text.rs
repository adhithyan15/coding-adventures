//! Strings, who wrote them, and the one rule for what counts as a name.
//!
//! ## Provenance (UI96 section 5.1)
//!
//! | Provenance | Written by | How it gets in |
//! |---|---|---|
//! | `Authored` | the app's developer | [`authored_name!`](crate::authored_name) and [`authored_text!`](crate::authored_text), which take a literal |
//! | `User` | typed or loaded by the user | a run-time constructor with [`Origin::User`] |
//! | `Remote` | the network or a file | a run-time constructor with [`Origin::Remote`] |
//!
//! The run-time constructors cannot claim `Authored`: [`Origin`] has no such
//! member. The macros take only a literal written at the call. That stops
//! honest code from laundering a cached or downloaded string; it is not a
//! security boundary against code that calls the hidden functions behind the
//! macros.
//!
//! ## What a name may contain
//!
//! | Input | Verdict | Why |
//! |---|---|---|
//! | `Save` | accepted | |
//! | (empty) | [`TextError::Empty`] | a nameless element |
//! | only spaces or blank characters, combining marks | [`TextError::Invisible`] | looks and reads as nameless |
//! | a format character (zero-width space, byte-order mark, tag and annotation characters), bar ZWNJ and ZWJ after something visible | [`TextError::Forbidden`] | carries or hides text that no one sees |
//! | a private-use character | [`TextError::Forbidden`] | means what a font says, and can carry data |
//! | space or a blank letter at either end, or two spaces in a row | [`TextError::Forbidden`] | padding no one can see the extent of |
//! | U+FFFC | [`TextError::Forbidden`] | stands for something that is not there |
//! | a noncharacter such as U+FFFF | [`TextError::Forbidden`] | never valid text |
//! | a newline, NUL, ESC, any control | [`TextError::Forbidden`] | forges lines in logs and terminals (CWE-117, CWE-150) |
//! | U+2028, U+2029 | [`TextError::Forbidden`] | line breaks (CWE-117) |
//! | U+202A to U+202E, U+2066 to U+206F, U+200E, U+200F, U+061C | [`TextError::Forbidden`] | bidirectional overrides, isolates and marks reorder what a person reads (CWE-451) |
//! | more than [`NAME_MAX_BYTES`] bytes | [`TextError::TooLong`] | CWE-770 |
//!
//! [`Text`] (descriptions and values) is data, not a label. It is kept exactly
//! as given, control characters included, and only its size is limited. It is
//! never echoed by `Debug` or by any error.

use std::borrow::Cow;
use std::fmt;

use crate::__private::Literal;
use crate::marks::MARK;
use crate::tree::NodeId;

/// Longest accessible name, in bytes of UTF-8.
pub const NAME_MAX_BYTES: usize = 1024;
/// Longest description or text value, in bytes of UTF-8.
pub const TEXT_MAX_BYTES: usize = 1024 * 1024;
/// Longest [`ShownText`], in characters (Unicode scalar values).
pub const SHOWN_TEXT_MAX_CHARS: usize = 4096;
/// Longest [`ShownText`], in bytes: every character at its widest. It is only
/// a bound for buffers; the rule is [`SHOWN_TEXT_MAX_CHARS`].
pub const SHOWN_TEXT_MAX_BYTES: usize = 4 * SHOWN_TEXT_MAX_CHARS;

/// Who wrote a run of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provenance {
    /// Written by the app's developer.
    Authored,
    /// Typed or loaded by the user.
    User,
    /// From the network or a file.
    Remote,
}

/// The provenance a run-time string may claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Typed or loaded by the user.
    User,
    /// From the network or a file.
    Remote,
}

impl From<Origin> for Provenance {
    fn from(origin: Origin) -> Self {
        match origin {
            Origin::User => Provenance::User,
            Origin::Remote => Provenance::Remote,
        }
    }
}

/// Why a string was refused. No variant carries any of the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextError {
    /// The name was empty.
    Empty,
    /// The name had no visible character.
    Invisible,
    /// The name held a control, line separator or bidirectional override.
    Forbidden {
        /// Byte offset of the first refused character.
        at: usize,
    },
    /// The string was longer than the limit.
    TooLong {
        /// The limit, in bytes.
        limit: usize,
    },
    /// The drawn text had more characters than the limit.
    TooManyChars {
        /// The limit, in characters.
        limit: usize,
    },
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TextError::Empty => f.write_str("a name cannot be empty"),
            TextError::Invisible => f.write_str("a name needs a visible character"),
            TextError::Forbidden { at } => {
                write!(f, "a name cannot hold a control or override (byte {at})")
            }
            TextError::TooLong { limit } => write!(f, "text is longer than {limit} bytes"),
            TextError::TooManyChars { limit } => {
                write!(f, "text is longer than {limit} characters")
            }
        }
    }
}

impl std::error::Error for TextError {}

/// Characters no name may hold: controls, line and paragraph separators,
/// noncharacters, every format character (Unicode Cf) except the two
/// joiners, which [`check_name`] places, and characters that draw nothing and
/// have no honest use in a name: the object replacement character, the
/// unassigned default-ignorables, the
/// combining grapheme joiner, the two inherent Khmer vowels and the Khitan
/// filler. Private-use characters are refused too:
/// an icon is named by its own label, never by a glyph from an icon font. `const` so that
/// [`authored_name!`](crate::authored_name) can check at compile time with the
/// very same rule.
///
/// Some format characters are visible signs: the Arabic number signs U+0600 to
/// U+0605, U+06DD, U+08E2, U+0890 and U+0891, the Syriac mark U+070F and the
/// Kaithi number signs U+110BD and U+110CD. They are refused with the rest, so
/// a name in those scripts that uses one is refused too.
const fn is_forbidden(c: u32) -> bool {
    matches!(
        c,
        0x00..=0x1F
            | 0x7F..=0x9F
            | 0xAD
            | 0x600..=0x605
            | 0x61C
            | 0x6DD
            | 0x70F
            | 0x890..=0x891
            | 0x8E2
            | 0x180E
            | 0x200B
            | 0x200E..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x2064
            | 0x2065..=0x206F
            | 0xFDD0..=0xFDEF
            | 0xFEFF
            | 0xFFF0..=0xFFFC
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0x34F
            | 0x17B4..=0x17B5
            | 0x16FE4
            | 0xE000..=0xF8FF
            | 0xE0000..=0xE00FF
            | 0xE01F0..=0xE0FFF
            | 0xF0000..=0xFFFFD
            | 0x100000..=0x10FFFD
    ) || (c & 0xFFFE) == 0xFFFE
}

/// ZWNJ and ZWJ.
const fn is_joiner(c: u32) -> bool {
    matches!(c, 0x200C..=0x200D)
}

/// A combining mark. It decorates a letter and is nothing on its own.
const fn is_mark(c: u32) -> bool {
    let (mut low, mut high) = (0, MARK.len());
    while low < high {
        let middle = (low + high) / 2;
        let (first, last) = MARK[middle];
        if c < first {
            high = middle;
        } else if c > last {
            low = middle + 1;
        } else {
            return true;
        }
    }
    false
}

/// A variation selector picks a glyph for the character before it.
const fn is_selector(c: u32) -> bool {
    matches!(c, 0x180B..=0x180D | 0x180F | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}

/// The Hangul fillers, the blank braille cell and the blank note head: blank,
/// yet not spaces.
const fn is_blank_letter(c: u32) -> bool {
    matches!(c, 0x115F..=0x1160 | 0x2800 | 0x3164 | 0xFFA0 | 0x1D159)
}

/// White space, as `char::is_whitespace` has it, less the controls and line
/// separators that are forbidden anyway.
const fn is_space(c: u32) -> bool {
    matches!(
        c,
        0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000
    )
}

/// What pads a name without being seen: a space or a blank letter. A name may
/// neither start nor end with one.
const fn is_padding(c: u32) -> bool {
    is_space(c) || is_blank_letter(c)
}

/// Combining marks allowed in a row.
const MARK_RUN_MAX: usize = 8;

/// Whether `c` cannot stand where it does. `previous` is the character just
/// before it, `base` the last one before it that is not a mark, and `marks`
/// the length of the run of marks that `c` ends (0 if it is not a mark).
///
/// | Refused | Why |
/// |---|---|
/// | a mark first | it has nothing to decorate |
/// | a ninth mark in a row | it buries the text, and can carry data |
/// | a selector not directly after a visible non-mark | a second selector, or one after a space, only carries data |
/// | a blank letter beside another blank, marks aside | the run reads as nothing |
/// | two spaces in a row, marks aside | the second says nothing |
///
/// A space or blank letter at either end is refused too, by [`check_name`].
const fn is_misplaced(previous: Option<u32>, base: Option<u32>, c: u32, marks: usize) -> bool {
    let Some(previous) = previous else {
        return is_mark(c);
    };
    if marks > MARK_RUN_MAX {
        return true;
    }
    if is_selector(c) && (is_mark(previous) || is_invisible(previous)) {
        return true;
    }
    // A mark belongs to the character before it, so it separates nothing.
    let Some(base) = base else {
        return false;
    };
    !is_mark(c)
        && ((is_space(c) && is_space(base))
            || (is_blank_letter(c) && is_invisible(base))
            || (is_blank_letter(base) && is_invisible(c)))
}

/// Characters that show or say nothing, though they are not forbidden: white
/// space, the joiners, other default-ignorables, and blank glyphs.
const fn is_invisible(c: u32) -> bool {
    matches!(
        c,
        0x20 | 0xA0
            | 0x115F..=0x1160
            | 0x1680
            | 0x180B..=0x180D
            | 0x180F
            | 0x2000..=0x200A
            | 0x200C..=0x200D
            | 0x202F
            | 0x205F
            | 0x2800
            | 0x3000
            | 0x3164
            | 0xFE00..=0xFE0F
            | 0xFFA0
            | 0x1D159
            | 0xE0100..=0xE01EF
    )
}

/// The name rule, written over bytes so it can run in a `const` context.
/// The input is a `str`, so the UTF-8 decoding below is always well formed.
///
/// A joiner needs a visible character before it. A combining mark or
/// variation selector belongs to the character before it, so it is stepped
/// over when looking for that character. Nothing is asked of what follows,
/// because words end in joiners (Malayalam chillu, Bengali khanda-ta, a
/// virama kept visible by ZWNJ):
///
/// ```text
///   mi <ZWNJ> khaham    heart <VS16> <ZWJ> fire    na <virama> <ZWJ>    allowed
///   <ZWJ> ab            ab <space> <ZWJ>           a <ZWJ><ZWJ> b       refused
/// ```
///
/// Where a mark, selector or blank letter may stand is [`is_misplaced`].
///
/// **What a name can still carry unseen.** Each place where a joiner is
/// allowed has three states (none, ZWJ or ZWNJ), and its position within a
/// run of marks is a further choice. Each visible character may carry one
/// variation selector (up to eight bits) and up to eight marks. One blank
/// letter, unassigned code points and the widths of a single space are
/// accepted too, only between visible characters. Narrowing these to
/// particular scripts would refuse honest names, so a name is not proof that
/// nothing is hidden in it.
pub(crate) const fn check_name(text: &str) -> Result<(), TextError> {
    check_bounded(text, NAME_MAX_BYTES)
}

/// [`check_name`] with another length cap. The character rules do not change.
const fn check_bounded(text: &str, max: usize) -> Result<(), TextError> {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return Err(TextError::Empty);
    }
    if bytes.len() > max {
        return Err(TextError::TooLong { limit: max });
    }
    let mut at = 0;
    let mut visible = false;
    // Whether the last character that was not a mark can be seen, and where
    // the first misplaced character stood.
    let mut after_visible = false;
    let mut stray: Option<usize> = None;
    // Where the padding stands, if nothing but marks has followed it.
    let mut ends_in_padding: Option<usize> = None;
    let mut previous: Option<u32> = None;
    // The last character that was not a mark.
    let mut base: Option<u32> = None;
    // Marks since the last character that was neither a mark nor a joiner.
    let mut marks = 0;
    while at < bytes.len() {
        let lead = bytes[at] as u32;
        let (width, mut c) = match lead {
            0x00..=0x7F => (1, lead),
            0xC0..=0xDF => (2, lead & 0x1F),
            0xE0..=0xEF => (3, lead & 0x0F),
            _ => (4, lead & 0x07),
        };
        let mut i = 1;
        while i < width {
            c = (c << 6) | (bytes[at + i] as u32 & 0x3F);
            i += 1;
        }
        if is_forbidden(c) {
            return Err(TextError::Forbidden { at });
        }
        if is_mark(c) {
            marks += 1;
        } else if !is_joiner(c) {
            marks = 0;
        }
        let run = if is_mark(c) { marks } else { 0 };
        if (is_misplaced(previous, base, c, run) || (at == 0 && is_padding(c))) && stray.is_none() {
            stray = Some(at);
        }
        previous = Some(c);
        if !is_mark(c) {
            base = Some(c);
            ends_in_padding = if is_padding(c) { Some(at) } else { None };
            let seen = !is_invisible(c);
            visible = visible || seen;
            if is_joiner(c) && !after_visible && stray.is_none() {
                stray = Some(at);
            }
            after_visible = seen;
        }
        at += width;
    }
    if !visible {
        return Err(TextError::Invisible);
    }
    match if stray.is_some() {
        stray
    } else {
        ends_in_padding
    } {
        Some(at) => Err(TextError::Forbidden { at }),
        None => Ok(()),
    }
}

/// The rule for [`ShownText`]: at most [`SHOWN_TEXT_MAX_CHARS`] characters,
/// and the character rules of a name. `const` for
/// [`authored_shown!`](crate::authored_shown).
pub(crate) const fn check_shown(text: &str) -> Result<(), TextError> {
    let limit = SHOWN_TEXT_MAX_CHARS;
    let bytes = text.as_bytes();
    // The byte test comes first, so a huge string is not walked.
    if bytes.len() > SHOWN_TEXT_MAX_BYTES {
        return Err(TextError::TooManyChars { limit });
    }
    let (mut at, mut chars) = (0, 0);
    while at < bytes.len() {
        // Every byte that does not continue a character starts one.
        if bytes[at] & 0xC0 != 0x80 {
            chars += 1;
        }
        at += 1;
    }
    if chars > limit {
        return Err(TextError::TooManyChars { limit });
    }
    check_bounded(text, SHOWN_TEXT_MAX_BYTES)
}

/// Whether `text` may be an accessible name, without building one.
///
/// This is the single name rule. Other crates that must judge a name (the
/// vector parser, for one) call this and keep no copy of their own, so the
/// rules cannot drift apart.
///
/// ```
/// use mosaic_semantics::{check_accessible_name, TextError};
/// assert_eq!(check_accessible_name("Save"), Ok(()));
/// assert_eq!(check_accessible_name(""), Err(TextError::Empty));
/// ```
pub fn check_accessible_name(text: &str) -> Result<(), TextError> {
    check_name(text)
}

/// The character rules of a name, with the caller's own length cap. For text
/// that is *built from* a name, such as a line of a reader transcript (the
/// name, then its role and states), which may be longer than any name.
///
/// ```
/// use mosaic_semantics::{check_spoken_line, NAME_MAX_BYTES};
/// let line = format!("{}, button", "a".repeat(NAME_MAX_BYTES));
/// assert!(check_spoken_line(&line, NAME_MAX_BYTES + 8).is_ok());
/// assert!(check_spoken_line(&line, NAME_MAX_BYTES).is_err());
/// ```
pub fn check_spoken_line(text: &str, max_bytes: usize) -> Result<(), TextError> {
    check_bounded(text, max_bytes)
}

/// Whether `c` changes the character written before it: a combining mark, a
/// variation selector or a joiner. Code that removes characters from a string
/// must not let one of these move onto a new neighbour.
pub fn attaches_to_previous(c: char) -> bool {
    let c = c as u32;
    is_mark(c) || is_selector(c) || is_joiner(c)
}

/// A [`Name`] from a literal, checked while compiling: an empty or invisible
/// literal is a build error. Only a literal is taken:
///
/// ```
/// use mosaic_semantics::authored_name;
/// let name = authored_name!("Save");
/// ```
///
/// ```compile_fail
/// use mosaic_semantics::authored_name;
/// const CACHED: &str = "from somewhere else";
/// let name = authored_name!(CACHED);
/// ```
///
/// A run-time string held in a `static` cannot claim to be authored:
///
/// ```compile_fail
/// use mosaic_semantics::Name;
/// static CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
/// let name = Name::authored(CACHE.get_or_init(|| String::from("downloaded")));
/// ```
///
/// ```compile_fail
/// use mosaic_semantics::Text;
/// static CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
/// let text = Text::authored(CACHE.get_or_init(|| String::from("downloaded")));
/// ```
#[macro_export]
macro_rules! authored_name {
    ($text:literal) => {{
        // Checked here as well as in `__from`, so that `cargo check` sees it.
        const _: () = ::core::assert!(
            $crate::__private::is_name($text),
            "not a valid accessible name"
        );
        struct L;
        impl $crate::__private::Literal for L {
            const TEXT: &'static str = $text;
        }
        $crate::Name::__from::<L>()
    }};
}

/// Developer [`Text`] from a literal.
///
/// ```
/// use mosaic_semantics::authored_text;
/// let hint = authored_text!("Search");
/// ```
///
/// ```compile_fail
/// use mosaic_semantics::authored_text;
/// const CACHED: &str = "from somewhere else";
/// let hint = authored_text!(CACHED);
/// ```
#[macro_export]
macro_rules! authored_text {
    ($text:literal) => {{
        const _: () = ::core::assert!($crate::__private::is_text($text), "text is too long");
        struct L;
        impl $crate::__private::Literal for L {
            const TEXT: &'static str = $text;
        }
        $crate::Text::__from::<L>()
    }};
}

/// Developer [`ShownText`] from a literal, checked while compiling.
///
/// ```
/// use mosaic_semantics::authored_shown;
/// let title = authored_shown!("Code 39 Visualizer");
/// ```
///
/// ```compile_fail,E0080
/// use mosaic_semantics::authored_shown;
/// let nothing = authored_shown!("");
/// ```
///
/// ```compile_fail
/// use mosaic_semantics::authored_shown;
/// const CACHED: &str = "from somewhere else";
/// let title = authored_shown!(CACHED);
/// ```
#[macro_export]
macro_rules! authored_shown {
    ($text:literal) => {{
        const _: () = ::core::assert!($crate::__private::is_shown($text), "not valid text to show");
        struct L;
        impl $crate::__private::Literal for L {
            const TEXT: &'static str = $text;
        }
        $crate::ShownText::__from::<L>()
    }};
}

/// Text that is **drawn**, and is its own accessible name: the content of a
/// `Text` or a `Heading`.
///
/// ```text
///   authored_shown!("Title")        static: a constant of the program
///   NameSlot::shown(value, origin)  bound:  read while running
/// ```
///
/// It follows the character rules of a [`Name`], so it cannot be empty,
/// invisible, or hold a control or a bidirectional override. Its cap is its
/// own: [`SHOWN_TEXT_MAX_CHARS`], longer than any other name. It is a type of
/// its own so that the longer cap does not reach a button or a field:
///
/// ```compile_fail,E0308
/// use mosaic_semantics::{authored_shown, Node};
/// let button = Node::button(authored_shown!("Save"));
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct ShownText(Name);

impl ShownText {
    /// For [`authored_shown!`](crate::authored_shown).
    #[doc(hidden)]
    pub fn __from<L: Literal>() -> ShownText {
        const { assert!(check_shown(L::TEXT).is_ok(), "not valid text to show") };
        ShownText(Name(NameRepr::Authored(Text::__from::<L>())))
    }

    /// The content: what is drawn, and what is heard.
    pub fn as_str(&self) -> &str {
        self.text().as_str()
    }

    /// Who wrote it.
    pub fn provenance(&self) -> Provenance {
        self.text().provenance()
    }

    fn text(&self) -> &Text {
        match &(self.0).0 {
            NameRepr::Authored(text) | NameRepr::Slot { text, .. } => text,
            // Neither constructor makes a label.
            NameRepr::LabelledBy(_) => unreachable!("shown text is never a label"),
        }
    }

    pub(crate) fn into_name(self) -> Name {
        self.0
    }
}

/// The content is never printed.
impl fmt::Debug for ShownText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ShownText({:?}, <redacted>)", self.provenance())
    }
}

/// A string and who wrote it.
#[derive(Clone, PartialEq, Eq)]
pub struct Text {
    content: Cow<'static, str>,
    provenance: Provenance,
}

impl Text {
    /// For [`authored_text!`](crate::authored_text). The argument is a type,
    /// so the content can only be a constant of the program.
    #[doc(hidden)]
    pub const fn __from<L: Literal>() -> Text {
        const { assert!(L::TEXT.len() <= TEXT_MAX_BYTES, "text is too long") };
        Text {
            content: Cow::Borrowed(L::TEXT),
            provenance: Provenance::Authored,
        }
    }

    /// Run-time text. The size is checked before anything is copied.
    pub fn untrusted(content: &str, origin: Origin) -> Result<Text, TextError> {
        if content.len() > TEXT_MAX_BYTES {
            return Err(TextError::TooLong {
                limit: TEXT_MAX_BYTES,
            });
        }
        Ok(Text {
            content: Cow::Owned(content.to_owned()),
            provenance: origin.into(),
        })
    }

    /// The content, for trusted readers (drawing, platform accessibility).
    /// An agent never holds a `Text`; it gets an [`crate::AgentNode`].
    pub fn as_str(&self) -> &str {
        &self.content
    }

    /// Who wrote it.
    pub fn provenance(&self) -> Provenance {
        self.provenance
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Text({:?}, <redacted>)", self.provenance)
    }
}

/// A slot that a component declares as a source of names (UI96 section 5.2).
/// Run-time names enter through one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameSlot(&'static str);

impl NameSlot {
    /// Declare the slot called `slot`.
    ///
    /// This is public and takes any `&'static str`. Declaring with a literal
    /// only is a convention that `mosaic_kit::name_slot!` follows for
    /// generated code, not something this function enforces.
    pub const fn declare(slot: &'static str) -> NameSlot {
        NameSlot(slot)
    }

    /// The slot's declared identifier.
    pub const fn slot(self) -> &'static str {
        self.0
    }

    /// The name this slot holds now. Empty or hostile values are refused,
    /// and nothing is copied unless the value is accepted.
    pub fn name(self, value: &str, origin: Origin) -> Result<Name, TextError> {
        check_name(value)?;
        Ok(self.named(value, origin))
    }

    /// The text this slot shows now. Empty, hostile or over-long values are
    /// refused, and nothing is copied unless the value is accepted.
    pub fn shown(self, value: &str, origin: Origin) -> Result<ShownText, TextError> {
        check_shown(value)?;
        Ok(ShownText(self.named(value, origin)))
    }

    /// Only after a check.
    fn named(self, value: &str, origin: Origin) -> Name {
        Name(NameRepr::Slot {
            slot: self,
            text: Text {
                content: Cow::Owned(value.to_owned()),
                provenance: origin.into(),
            },
        })
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum NameRepr {
    Authored(Text),
    Slot { slot: NameSlot, text: Text },
    LabelledBy(NodeId),
}

/// An accessible name. It has no empty value and no `Default`; it comes from
/// authored text, a declared slot, or another node.
#[derive(Clone, PartialEq, Eq)]
pub struct Name(pub(crate) NameRepr);

impl Name {
    /// For [`authored_name!`](crate::authored_name). The literal is checked
    /// while this is compiled for `L`.
    #[doc(hidden)]
    pub fn __from<L: Literal>() -> Name {
        const { assert!(check_name(L::TEXT).is_ok(), "not a valid accessible name") };
        Name(NameRepr::Authored(Text::__from::<L>()))
    }

    /// Named by another node. The tree checks on insert that the node is live
    /// and has a text name of its own.
    pub fn labelled_by(label: NodeId) -> Name {
        Name(NameRepr::LabelledBy(label))
    }

    /// The text, or `None` when another node supplies it (ask
    /// [`crate::SemanticTree::resolve_name`]).
    pub fn text(&self) -> Option<&Text> {
        match &self.0 {
            NameRepr::Authored(text) | NameRepr::Slot { text, .. } => Some(text),
            NameRepr::LabelledBy(_) => None,
        }
    }

    /// The labelling node, when the name comes from one.
    pub fn label(&self) -> Option<NodeId> {
        match self.0 {
            NameRepr::LabelledBy(id) => Some(id),
            _ => None,
        }
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            NameRepr::Authored(text) => write!(f, "Name::Authored({text:?})"),
            NameRepr::Slot { slot, text } => write!(f, "Name::Slot({:?}, {text:?})", slot.0),
            NameRepr::LabelledBy(id) => write!(f, "Name::LabelledBy({id:?})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The binary search needs sorted, separate ranges, and agrees with a
    /// linear scan of them on every scalar value.
    #[test]
    fn the_mark_search_matches_the_table() {
        assert!(MARK.windows(2).all(|w| w[0].1 < w[1].0));
        assert!(MARK.iter().all(|&(first, last)| first <= last));
        for code in 0..=0x10_FFFF {
            let listed = MARK.iter().any(|&(a, b)| (a..=b).contains(&code));
            assert_eq!(is_mark(code), listed, "U+{code:04X}");
        }
    }

    /// `marks.rs` is a copy. This fails if it and `unicode-normalize` ever
    /// disagree about any scalar value.
    #[test]
    fn the_mark_table_agrees_with_unicode_normalize() {
        for c in (0..=0x10_FFFF).filter_map(char::from_u32) {
            assert_eq!(
                is_mark(u32::from(c)),
                unicode_normalize::char::is_combining_mark(c),
                "U+{:04X}",
                u32::from(c)
            );
        }
    }

    /// Exhaustive: every Unicode scalar value, after a visible letter and on
    /// its own. The byte-level `const` decoder must agree with `char`.
    #[test]
    fn every_scalar_value_is_classified_as_its_char_says() {
        let mut buffer = String::new();
        for c in (0..=0x10_FFFF).filter_map(char::from_u32) {
            let code = u32::from(c);
            buffer.clear();
            buffer.push('a');
            buffer.push(c);
            assert_eq!(
                is_space(code),
                c.is_whitespace() && !is_forbidden(code),
                "U+{code:04X}"
            );
            // Here `c` comes last, so padding is refused.
            let expected = if is_forbidden(code) || is_padding(code) {
                Err(TextError::Forbidden { at: 1 })
            } else {
                Ok(())
            };
            assert_eq!(check_name(&buffer), expected, "U+{code:04X}");

            let alone = check_name(&buffer[1..]);
            if is_forbidden(code) {
                assert_eq!(alone, Err(TextError::Forbidden { at: 0 }), "U+{code:04X}");
            } else if is_invisible(code) || is_mark(code) {
                assert_eq!(alone, Err(TextError::Invisible), "U+{code:04X}");
            } else {
                assert_eq!(alone, Ok(()), "U+{code:04X}");
            }
            // Independent cross-check against the standard library.
            if c.is_control() {
                assert!(is_forbidden(code), "U+{code:04X} is a control");
            }
            if c.is_whitespace() {
                assert!(
                    is_forbidden(code) || is_invisible(code),
                    "U+{code:04X} is white space"
                );
            }
        }
    }
}
