//! Every size limit this crate places on page-controlled input.
//!
//! A web page chooses its stylesheets, its `style` attributes and the shape of
//! its document, so each of those is a way to ask for unbounded memory, stack
//! or time. CSS lets a user agent limit all of them. The rule followed here is
//! the CSS one:
//!
//! - an out-of-range **number** is clamped (the declaration stays valid);
//! - a **construct** that is too complex is invalid, and is dropped the way a
//!   syntax error would drop it: it never matches something it did not match
//!   before;
//! - a whole **input** that is too big is refused with an
//!   [`HtmlStyleError`](crate::HtmlStyleError) that names the limit.
//!
//! The same numbers are stated in `code/specs/html-to-layout.warrant`.

/// Largest stylesheet [`HtmlAuthorStylesheet::parse`](crate::HtmlAuthorStylesheet::parse)
/// accepts, in bytes. Parsing holds roughly 560 bytes of heap per source byte
/// (#23272), so this bounds one parse at about 600 MB.
pub const MAX_STYLESHEET_BYTES: usize = 1 << 20;

/// Largest `style` attribute that is read, in bytes. A longer one is ignored.
pub const MAX_INLINE_STYLE_BYTES: usize = 64 * 1024;

/// Most style rules one stylesheet may hold.
pub const MAX_STYLE_RULES: usize = 16_384;

/// Most author stylesheets that take part in one cascade.
pub const MAX_AUTHOR_STYLESHEETS: usize = 256;

/// Most compound selectors (`a b > c` has three) in one selector.
pub const MAX_SELECTOR_COMPOUNDS: usize = 128;

/// Most simple selectors (tags, classes, ids, attributes, pseudos) in one
/// selector. Specificity is counted from these, so it cannot overflow.
pub const MAX_SELECTOR_PARTS: usize = 1024;

/// Most tokens in one declaration value, before and after `var()`.
pub const MAX_VALUE_TOKENS: usize = 4096;

/// Deepest nesting of `var()` inside values that `var()` produced.
pub const MAX_VAR_DEPTH: usize = 16;

/// Most `var()` substitutions while resolving one declaration.
pub const MAX_VAR_SUBSTITUTIONS: usize = 1024;

/// Most parts in one `content` value.
pub const MAX_CONTENT_PARTS: usize = 256;

/// Longest generated (`::before`, `::after`, `::marker`) text, in bytes.
pub const MAX_GENERATED_TEXT_BYTES: usize = 64 * 1024;

/// Deepest element nesting converted as a tree. Anything deeper is flattened
/// into its ancestor at this depth, in document order, as browser HTML parsers
/// do (Blink and Gecko use 512; this crate's recursion has larger frames).
pub const MAX_TREE_DEPTH: usize = 128;

/// Most explicit grid tracks in one direction. Grid lines are numbered
/// `1..=MAX_GRID_TRACKS + 1`; spans and lines past that are clamped, as
/// [CSS Grid section 5.4](https://www.w3.org/TR/css-grid-1/#overlarge-grids) allows.
///
/// Chromium and WebKit used 1,000 for years. A larger figure such as
/// Gecko's 10,000 would let one item cover 100,000,000 cells, and the shared
/// grid engine records occupancy per cell.
pub const MAX_GRID_TRACKS: usize = 1_000;

/// Largest magnitude of any CSS length, in pixels (about what browsers can
/// represent in their fixed-point layout units).
pub const MAX_LENGTH: f64 = 33_554_432.0;

/// Largest computed font size, in pixels (the Gecko and Blink figure).
pub const MAX_FONT_SIZE: f64 = 10_000.0;

/// Largest unitless `line-height` multiplier.
pub const MAX_LINE_HEIGHT: f64 = 1_000.0;

/// Selector-matching work for one document.
pub const MAX_MATCH_WORK: u64 = 1 << 27;
/// Image-map area records emitted for one document.
pub const MAX_IMAGE_MAP_AREAS: usize = 16_384;
/// Bytes of area strings emitted for one document.
pub const MAX_IMAGE_MAP_BYTES: usize = 4 << 20;
/// Total size of the custom properties one element can inherit.
pub const MAX_CUSTOM_PROPERTY_BYTES: usize = 128 * 1024;
/// Bytes `var()` may copy into one value.
pub const MAX_VAR_EXPANSION_BYTES: usize = 128 * 1024;
