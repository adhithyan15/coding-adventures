//! # UI97 brick 26: the Code 39 parity corpus
//!
//! The Code 39 page is being rebuilt on the Rust stack. Before the React page is
//! deleted we want to know that the new logic shows what the old one showed.
//! `code/specs/data/ui97-parity/code39-parity.tsv` records what the old page
//! did for a fixed set of input values. It was generated once, from the page
//! itself, and these tests hold the Rust crate to it. The README beside the
//! file describes every field.
//!
//! * **P1**: the scene (bar positions and widths, in modules) is the same.
//! * **P2**: the normalized value, the statistics and the character table are
//!   the same. The *status text* is the screen's sentence, not the encoder's, so
//!   it is pinned in the file for UI97 brick 28 and only the facts behind it are
//!   checked here: accepted or refused, and which character was refused.
//!
//! There is one **approved divergence** from P1: the old page has no length
//! limit, while the Rust layout refuses more than 4096 characters. The corpus
//! marks that case with a `divergence` record, and the test at the bottom holds
//! both sides of it.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;

use barcode_layout_1d::{layout_barcode_1d, Barcode1DError};
use code39::{
    encode_code39, encode_code39_char, expand_code39_runs, layout_code39, normalize_code39,
    PaintBarcode1DOptions, RunColor,
};
use paint_instructions::{PaintInstruction, PaintScene};

/// The committed file is about 120 KiB. Anything far larger is not our fixture.
const MAX_FIXTURE_BYTES: u64 = 512 * 1024;

/// The case names where Rust is meant to differ from the old page. The fixture
/// may mark no others: adding a name needs the owner's decision, not a
/// developer's.
const APPROVED_DIVERGENCES: [&str; 1] = ["one-past-rust-cap"];

/// Every case the generator wrote, sorted by name, each with the outcome the old
/// page showed (the fixture's `status` kind: `ok` accepted, `error` refused).
/// A count alone would let one case be renamed or swapped for another. The
/// file's own `eof` record cannot guard this either: whoever edits a record can
/// edit that too. Regenerate the list only when the generator has been re-run,
/// and review every line that changes.
const EXPECTED_CASE_NAMES: [(&str, &str); 76] = [
    ("alphabet", "ok"),
    ("alphabet-reversed", "ok"),
    ("backslash", "error"),
    ("char-20", "ok"),
    ("char-24", "ok"),
    ("char-25", "ok"),
    ("char-2b", "ok"),
    ("char-2d", "ok"),
    ("char-2e", "ok"),
    ("char-2f", "ok"),
    ("char-30", "ok"),
    ("char-31", "ok"),
    ("char-32", "ok"),
    ("char-33", "ok"),
    ("char-34", "ok"),
    ("char-35", "ok"),
    ("char-36", "ok"),
    ("char-37", "ok"),
    ("char-38", "ok"),
    ("char-39", "ok"),
    ("char-41", "ok"),
    ("char-42", "ok"),
    ("char-43", "ok"),
    ("char-44", "ok"),
    ("char-45", "ok"),
    ("char-46", "ok"),
    ("char-47", "ok"),
    ("char-48", "ok"),
    ("char-49", "ok"),
    ("char-4a", "ok"),
    ("char-4b", "ok"),
    ("char-4c", "ok"),
    ("char-4d", "ok"),
    ("char-4e", "ok"),
    ("char-4f", "ok"),
    ("char-50", "ok"),
    ("char-51", "ok"),
    ("char-52", "ok"),
    ("char-53", "ok"),
    ("char-54", "ok"),
    ("char-55", "ok"),
    ("char-56", "ok"),
    ("char-57", "ok"),
    ("char-58", "ok"),
    ("char-59", "ok"),
    ("char-5a", "ok"),
    ("default", "ok"),
    ("dotless-i", "ok"),
    ("dotted-capital-i", "error"),
    ("e-acute", "error"),
    ("emoji", "error"),
    ("empty", "ok"),
    ("fullwidth-a", "error"),
    ("hash", "error"),
    ("kelvin-sign", "error"),
    ("ligature-fi", "ok"),
    ("ligature-st", "ok"),
    ("long-s", "ok"),
    ("longest-accepted", "ok"),
    ("lowercase", "ok"),
    ("micro-sign", "error"),
    ("mixed-case", "ok"),
    ("no-break-space", "error"),
    ("nul", "error"),
    ("one-past-rust-cap", "ok"),
    ("quote", "error"),
    ("sharp-s", "ok"),
    ("spaces-around", "ok"),
    ("spaces-only", "ok"),
    ("star", "error"),
    ("star-after-lowercase", "error"),
    ("star-inside", "error"),
    ("star-then-underscore", "error"),
    ("tab", "error"),
    ("underscore", "error"),
    ("underscore-then-star", "error"),
];
const CORPUS_CASES: usize = EXPECTED_CASE_NAMES.len();

/// How many `accepts` records the generator wrote. Update it only when the
/// generator has been re-run.
const CORPUS_ACCEPTS: usize = 79;

/// The longest value the Rust layout accepts.
const RUST_LONGEST: usize = 4096;

/// A 64-bit FNV-1a digest of the whole fixture, with any `\r\n` read as `\n`.
///
/// The counts and the pinned case names above catch a case that is added,
/// removed or renamed. They cannot catch a case whose *body* is swapped for
/// another case's: the names, outcomes and counts all still match, and the
/// input the old body tested silently drops out of the corpus. Pinning the
/// bytes closes that.
///
/// FNV-1a is not a cryptographic hash, and it does not need to be. The fixture
/// is a reviewed, committed file. The pin is here to make an *accidental* edit
/// fail loudly, not to resist a forger. It is a few lines of std-only code,
/// which keeps the crate free of a hashing dependency.
///
/// Update it only when the generator has been re-run, and review the fixture
/// diff that came with it. When the test fails, its message prints the new
/// digest to copy in here.
const FIXTURE_FNV1A_64: u64 = 0xcf17_2bc5_c0cb_a5b0;

const ALPHABET: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%";

/// Why the fixture could not be read. A test reader is still a reader of a file:
/// it is bounded, and it says what is wrong instead of panicking somewhere deep.
#[derive(Debug, PartialEq, Eq)]
enum FixtureError {
    Io(std::io::ErrorKind),
    TooLarge,
    NotUtf8,
    /// A line that does not belong where it is (1-based).
    UnexpectedLine(usize),
    /// A second case with a name already used, at this `case` line.
    DuplicateCase(usize),
    BadEscape(usize),
    BadNumber(usize),
    /// The file ends early, or its closing counts disagree with its contents.
    Truncated,
}

/// What the old page showed for an accepted value.
#[derive(Debug, Clone, PartialEq)]
struct Accepted {
    normalized: String,
    encoded: usize,
    runs: usize,
    bars: usize,
    spaces: usize,
    /// The "Scene" row, for example `844 x 120`.
    scene_text: String,
    scene: ExpectedScene,
    /// The scene's text alternative.
    label: String,
}

/// A scene in module units: see the README for the digit string.
#[derive(Debug, Clone, PartialEq)]
struct ExpectedScene {
    width_modules: u32,
    height_px: u32,
    first_bar: u32,
    elements: String,
}

#[derive(Debug)]
struct Case {
    name: String,
    value: String,
    /// `ok` or `error`, and the sentence the page showed.
    ok: bool,
    status: String,
    accepted: Option<Accepted>,
    /// Why Rust is not held to the old page's picture here, if it is not.
    divergence: Option<String>,
}

#[derive(Debug, Default)]
struct Corpus {
    /// `*` and the 43 characters, with their narrow/wide patterns.
    symbols: BTreeMap<String, String>,
    /// Every single code point the old package accepts, and what it becomes.
    accepts: BTreeMap<u32, String>,
    cases: Vec<Case>,
}

impl Corpus {
    fn case(&self, name: &str) -> &Case {
        self.cases
            .iter()
            .find(|case| case.name == name)
            .unwrap_or_else(|| panic!("the corpus has no case {name}"))
    }
}

/// Undo the generator's escaping: `\u{hex}` is the only escape.
fn unescape(field: &str, line: usize) -> Result<String, FixtureError> {
    let bad = || FixtureError::BadEscape(line);
    let mut out = String::with_capacity(field.len());
    let mut rest = field;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        let body = rest[at..].strip_prefix("\\u{").ok_or_else(bad)?;
        let close = body.find('}').ok_or_else(bad)?;
        let code = u32::from_str_radix(&body[..close], 16).map_err(|_| bad())?;
        out.push(char::from_u32(code).ok_or_else(bad)?);
        rest = &body[close + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The lines of the file, split into unescaped fields, one at a time.
struct Lines<'a> {
    lines: std::iter::Enumerate<std::str::Split<'a, char>>,
}

impl Lines<'_> {
    /// The next line that is not a comment or blank, as `(number, fields)`.
    fn next(&mut self) -> Result<Option<(usize, Vec<String>)>, FixtureError> {
        for (index, raw) in self.lines.by_ref() {
            // A Windows checkout may hand us CRLF; it means the same as LF. A
            // CR inside a value is always escaped, so this cannot eat data.
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let number = index + 1;
            let fields = line
                .split('\t')
                .map(|field| unescape(field, number))
                .collect::<Result<_, _>>()?;
            return Ok(Some((number, fields)));
        }
        Ok(None)
    }

    /// The next line, which must be `key` followed by exactly `N` fields.
    fn expect<const N: usize>(&mut self, key: &str) -> Result<(usize, [String; N]), FixtureError> {
        let (number, mut fields) = self.next()?.ok_or(FixtureError::Truncated)?;
        if fields.first().map(String::as_str) != Some(key) {
            return Err(FixtureError::UnexpectedLine(number));
        }
        fields.remove(0);
        let fields = fields
            .try_into()
            .map_err(|_| FixtureError::UnexpectedLine(number))?;
        Ok((number, fields))
    }
}

fn number<T: std::str::FromStr>(text: &str, line: usize) -> Result<T, FixtureError> {
    text.parse().map_err(|_| FixtureError::BadNumber(line))
}

fn parse_case(lines: &mut Lines<'_>, name: String) -> Result<Case, FixtureError> {
    let (_, [value]) = lines.expect("value")?;
    let (line, [kind, status]) = lines.expect("status")?;
    let ok = match kind.as_str() {
        "ok" => true,
        "error" => false,
        _ => return Err(FixtureError::UnexpectedLine(line)),
    };
    let accepted = if ok {
        let (_, [normalized]) = lines.expect("normalized")?;
        let (at, [encoded, runs, bars, spaces, scene_text]) = lines.expect("stats")?;
        let (on, [width, height, first, elements]) = lines.expect("scene")?;
        let (_, [label]) = lines.expect("label")?;
        Some(Accepted {
            normalized,
            encoded: number(&encoded, at)?,
            runs: number(&runs, at)?,
            bars: number(&bars, at)?,
            spaces: number(&spaces, at)?,
            scene_text,
            scene: ExpectedScene {
                width_modules: number(&width, on)?,
                height_px: number(&height, on)?,
                first_bar: number(&first, on)?,
                elements,
            },
            label,
        })
    } else {
        None
    };
    // An accepted case may say, before `end`, that Rust diverges from it.
    let (line, fields) = lines.next()?.ok_or(FixtureError::Truncated)?;
    let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
    let divergence = match fields.as_slice() {
        ["end"] => None,
        ["divergence", reason] if ok && !reason.is_empty() => {
            let reason = reason.to_string();
            lines.expect::<0>("end")?;
            Some(reason)
        }
        _ => return Err(FixtureError::UnexpectedLine(line)),
    };
    Ok(Case {
        name,
        value,
        ok,
        status,
        accepted,
        divergence,
    })
}

fn parse(bytes: &[u8]) -> Result<Corpus, FixtureError> {
    if bytes.len() as u64 > MAX_FIXTURE_BYTES {
        return Err(FixtureError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| FixtureError::NotUtf8)?;
    let mut lines = Lines {
        lines: text.split('\n').enumerate(),
    };
    let (line, [format, version]) = lines.expect("format")?;
    if format != "ui97-code39-parity" || version != "1" {
        return Err(FixtureError::UnexpectedLine(line));
    }
    let mut corpus = Corpus::default();
    loop {
        let (line, fields) = lines.next()?.ok_or(FixtureError::Truncated)?;
        let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
        match fields.as_slice() {
            ["symbol", ch, pattern] => {
                corpus.symbols.insert(ch.to_string(), pattern.to_string());
            }
            ["accepts", code, normalized] => {
                let code =
                    u32::from_str_radix(code, 16).map_err(|_| FixtureError::BadNumber(line))?;
                corpus.accepts.insert(code, normalized.to_string());
            }
            ["case", name] => {
                // Cases are looked up by name, so a second one would be hidden.
                if corpus.cases.iter().any(|case| case.name == *name) {
                    return Err(FixtureError::DuplicateCase(line));
                }
                let case = parse_case(&mut lines, name.to_string())?;
                corpus.cases.push(case);
            }
            ["eof", symbols, accepts, cases] => {
                let counts = [
                    number::<usize>(symbols, line)?,
                    number::<usize>(accepts, line)?,
                    number::<usize>(cases, line)?,
                ];
                let found = [
                    corpus.symbols.len(),
                    corpus.accepts.len(),
                    corpus.cases.len(),
                ];
                if counts != found || lines.next()?.is_some() {
                    return Err(FixtureError::Truncated);
                }
                return Ok(corpus);
            }
            _ => return Err(FixtureError::UnexpectedLine(line)),
        }
    }
}

/// Where the fixture lives, built one path component at a time so that it is
/// right on every operating system.
fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("specs")
        .join("data")
        .join("ui97-parity")
        .join("code39-parity.tsv")
}

/// The fixture's bytes, read with the size cap. One byte past the cap is
/// enough for `parse` to know the file is too big.
fn fixture_bytes() -> Result<Vec<u8>, FixtureError> {
    let file = File::open(fixture_path()).map_err(|error| FixtureError::Io(error.kind()))?;
    let mut bytes = Vec::new();
    file.take(MAX_FIXTURE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| FixtureError::Io(error.kind()))?;
    Ok(bytes)
}

fn load() -> Corpus {
    fixture_bytes()
        .and_then(|bytes| parse(&bytes))
        .unwrap_or_else(|error| panic!("cannot read the parity corpus: {error:?}"))
}

/// FNV-1a, 64-bit, over `bytes` with each `\r\n` read as `\n`, so a checkout
/// that turned line endings into CRLF still matches.
///
/// | step | value |
/// |---|---|
/// | start | `0xcbf2_9ce4_8422_2325` (the 64-bit offset basis) |
/// | per byte | XOR the byte in, then multiply by `0x0000_0100_0000_01b3`, wrapping |
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        index += 1;
        // A `\r` that is followed by `\n` is not part of the content.
        if byte == b'\r' && bytes.get(index) == Some(&b'\n') {
            continue;
        }
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// The scene the new screen will draw: bars only, default sizes.
fn rust_scene(value: &str) -> Result<PaintScene, String> {
    layout_code39(value, &PaintBarcode1DOptions::default(), None)
}

/// A pixel length as a whole number of modules.
fn in_modules(pixels: f64, what: &str) -> Result<u32, String> {
    let module = code39::default_render_config().module_width;
    let count = pixels / module;
    if count.fract() != 0.0 || !(0.0..=f64::from(u32::MAX)).contains(&count) {
        return Err(format!("{what} of {pixels}px is not a whole module count"));
    }
    Ok(count as u32)
}

/// Reduce a Rust scene to the fixture's module form. Everything that could make
/// two different pictures look the same here is an error instead.
fn scene_in_modules(scene: &PaintScene) -> Result<ExpectedScene, String> {
    let config = code39::default_render_config();
    if scene.background != config.background {
        return Err(format!("background is {}", scene.background));
    }
    let mut elements = String::new();
    let mut first_bar = 0;
    let mut end = 0;
    for (index, instruction) in scene.instructions.iter().enumerate() {
        let PaintInstruction::Rect(rect) = instruction else {
            return Err(format!("instruction {index} is not a rectangle"));
        };
        if rect.y != 0.0
            || rect.height != config.bar_height
            || rect.fill.as_deref() != Some(config.foreground.as_str())
        {
            return Err(format!("bar {index} has the wrong y, height or fill"));
        }
        let start = in_modules(rect.x, "x")?;
        let width = in_modules(rect.width, "width")?;
        if index == 0 {
            first_bar = start;
        } else {
            match start.checked_sub(end) {
                Some(gap @ 1..=9) => elements.push_str(&gap.to_string()),
                _ => return Err(format!("the gap before bar {index} is not 1 to 9")),
            }
        }
        if !(1..=9).contains(&width) {
            return Err(format!("bar {index} is {width} modules wide"));
        }
        elements.push_str(&width.to_string());
        end = start + width;
    }
    Ok(ExpectedScene {
        width_modules: in_modules(scene.width, "scene width")?,
        height_px: scene.height as u32,
        first_bar,
        elements,
    })
}

/// The P1 comparison. The error says where the first difference is.
fn compare_scene(expected: &ExpectedScene, scene: &PaintScene) -> Result<(), String> {
    let actual = scene_in_modules(scene)?;
    if scene.height != f64::from(expected.height_px) {
        return Err(format!("height {} != {}", scene.height, expected.height_px));
    }
    if actual.width_modules != expected.width_modules {
        return Err(format!(
            "width {} != {} modules",
            actual.width_modules, expected.width_modules
        ));
    }
    if actual.first_bar != expected.first_bar {
        return Err(format!(
            "first bar at module {} != {}",
            actual.first_bar, expected.first_bar
        ));
    }
    if actual.elements != expected.elements {
        let at = actual
            .elements
            .bytes()
            .zip(expected.elements.bytes())
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| actual.elements.len().min(expected.elements.len()));
        return Err(format!("bars and gaps differ from element {at}"));
    }
    Ok(())
}

/// P1 for one accepted case: the picture and its text alternative.
fn check_scene(case: &Case, accepted: &Accepted) -> Result<(), String> {
    let scene = rust_scene(&case.value)?;
    compare_scene(&accepted.scene, &scene)?;
    let shown = format!("{} x {}", scene.width, scene.height);
    if shown != accepted.scene_text {
        return Err(format!("Scene row {shown} != {}", accepted.scene_text));
    }
    let metadata = scene.metadata.as_ref().ok_or("the scene has no metadata")?;
    if metadata.get("label") != Some(&accepted.label) {
        return Err("the scene's label differs".into());
    }
    if metadata.get("encodedText") != Some(&accepted.normalized) {
        return Err("the scene's encodedText differs".into());
    }
    Ok(())
}

/// Any change to the fixture's bytes, apart from CRLF line endings, fails here
/// until the pin is updated on purpose.
#[test]
fn the_fixture_is_the_reviewed_one() {
    let bytes = fixture_bytes().unwrap_or_else(|error| panic!("cannot read: {error:?}"));
    let digest = fnv1a_64(&bytes);
    assert_eq!(
        digest, FIXTURE_FNV1A_64,
        "the parity fixture changed: its digest is now {digest:#018x}. \
         Re-run the generator, review the fixture diff, then update the pin."
    );
}

#[test]
fn the_digest_reads_crlf_as_lf_and_sees_every_other_byte() {
    // FNV-1a of the empty input is the offset basis.
    assert_eq!(fnv1a_64(b""), 0xcbf2_9ce4_8422_2325);
    // A published FNV-1a 64 test vector.
    assert_eq!(fnv1a_64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a_64(b"x\r\ny\n"), fnv1a_64(b"x\ny\n"));
    // A lone `\r` is content, and so is a swap of two bytes.
    assert_ne!(fnv1a_64(b"x\ry"), fnv1a_64(b"xy"));
    assert_ne!(fnv1a_64(b"ab"), fnv1a_64(b"ba"));
}

/// A gutted or half-generated corpus must not pass by having nothing to check.
#[test]
fn the_corpus_covers_what_p1_names() {
    let corpus = load();
    assert_eq!(corpus.symbols.len(), 44);
    assert_eq!(corpus.cases.len(), CORPUS_CASES);
    assert_eq!(corpus.accepts.len(), CORPUS_ACCEPTS);
    let mut found: Vec<(&str, &str)> = corpus
        .cases
        .iter()
        .map(|case| (case.name.as_str(), if case.ok { "ok" } else { "error" }))
        .collect();
    found.sort_unstable();
    assert_eq!(found, EXPECTED_CASE_NAMES);
    for ch in ALPHABET.chars() {
        assert!(
            corpus
                .cases
                .iter()
                .any(|case| case.ok && case.value == ch.to_string()),
            "no single-character case for {ch:?}"
        );
    }
    assert_eq!(corpus.case("empty").value, "");
    assert!(corpus.case("empty").ok);
    assert!(corpus.cases.iter().any(|case| !case.ok));
    let longest = corpus.case("longest-accepted");
    assert_eq!(longest.value.chars().count(), RUST_LONGEST);
    assert!(longest.ok);
    assert_eq!(
        corpus.case("one-past-rust-cap").value.chars().count(),
        RUST_LONGEST + 1
    );
    let marked: Vec<&str> = corpus
        .cases
        .iter()
        .filter(|case| case.divergence.is_some())
        .map(|case| case.name.as_str())
        .collect();
    assert_eq!(marked, APPROVED_DIVERGENCES);
}

#[test]
fn the_symbol_table_matches() {
    for (ch, pattern) in &load().symbols {
        let encoded = encode_code39_char(ch).unwrap();
        assert_eq!(&encoded.pattern, pattern, "pattern of {ch:?}");
        assert_eq!(encoded.is_start_stop, ch == "*");
    }
}

/// Exhaustive over every Unicode scalar value: JavaScript's `toUpperCase` and
/// Rust's `to_uppercase` must let exactly the same characters in.
#[test]
fn every_single_character_is_accepted_or_refused_alike() {
    let corpus = load();
    let mut buffer = [0u8; 4];
    for ch in (0..=u32::from(char::MAX)).filter_map(char::from_u32) {
        let rust = normalize_code39(ch.encode_utf8(&mut buffer)).ok();
        assert_eq!(
            rust.as_ref(),
            corpus.accepts.get(&u32::from(ch)),
            "U+{:04X}",
            u32::from(ch)
        );
    }
}

#[test]
fn p1_scenes_match_the_old_page() {
    for case in &load().cases {
        let Some(accepted) = &case.accepted else {
            assert!(rust_scene(&case.value).is_err(), "{}", case.name);
            continue;
        };
        // Held to the other side by the divergence test at the bottom.
        if case.divergence.is_some() {
            // Only an approved case may be skipped here.
            assert!(
                APPROVED_DIVERGENCES.contains(&case.name.as_str()),
                "case {}: unapproved divergence",
                case.name
            );
            continue;
        }
        if let Err(difference) = check_scene(case, accepted) {
            panic!("case {}: {difference}", case.name);
        }
    }
}

#[test]
fn p2_values_and_statistics_match_the_old_page() {
    let corpus = load();
    for case in &corpus.cases {
        let name = &case.name;
        let Some(accepted) = &case.accepted else {
            continue;
        };
        assert_eq!(
            normalize_code39(&case.value).as_deref(),
            Ok(accepted.normalized.as_str()),
            "{name}"
        );

        // The character table: `*`, the value, `*`.
        let encoded = encode_code39(&case.value).unwrap();
        let shown: String = encoded.iter().map(|symbol| symbol.ch.as_str()).collect();
        assert_eq!(shown, format!("*{}*", accepted.normalized), "{name}");
        for symbol in &encoded {
            assert_eq!(corpus.symbols.get(&symbol.ch), Some(&symbol.pattern));
        }

        let runs = expand_code39_runs(&case.value).unwrap();
        let bars = runs.iter().filter(|run| run.color == RunColor::Bar).count();
        assert_eq!(
            (encoded.len(), runs.len(), bars, runs.len() - bars),
            (
                accepted.encoded,
                accepted.runs,
                accepted.bars,
                accepted.spaces
            ),
            "{name}: encoded chars, runs, bars, spaces"
        );
    }
}

/// The status sentence belongs to the screen (brick 28). What the encoder owns
/// is the verdict: refused, and because of which character.
#[test]
fn p2_refused_values_are_refused_for_the_same_character() {
    let corpus = load();
    let mut refused = 0;
    for case in corpus.cases.iter().filter(|case| !case.ok) {
        let name = &case.name;
        let culprit = case
            .status
            .strip_prefix("Invalid character: \"")
            .and_then(|rest| rest.strip_suffix("\" is not supported by Code 39"));
        let culprit = culprit.unwrap_or_else(|| {
            assert!(
                case.status.starts_with("Input must not contain \"*\""),
                "{name}: unknown status {:?}",
                case.status
            );
            "*"
        });
        let expected = if culprit == "*" {
            "must not contain \"*\"".to_string()
        } else {
            format!("invalid character: {culprit:?} ")
        };
        for error in [
            normalize_code39(&case.value).unwrap_err(),
            encode_code39(&case.value).unwrap_err(),
            expand_code39_runs(&case.value).unwrap_err(),
            rust_scene(&case.value).unwrap_err(),
        ] {
            assert!(error.contains(&expected), "{name}: {error}");
        }
        refused += 1;
    }
    assert!(refused > 0);
}

/// Negative control: a comparison that cannot fail proves nothing. One module of
/// difference, in the expectation or in the picture, must be caught.
#[test]
fn a_one_module_difference_is_caught() {
    let corpus = load();
    let case = corpus.case("default");
    let expected = &case.accepted.as_ref().unwrap().scene;
    let scene = rust_scene(&case.value).unwrap();
    assert_eq!(compare_scene(expected, &scene), Ok(()));
    let module = code39::default_render_config().module_width;

    // One bar moved one module to the right.
    let mut moved = scene.clone();
    let PaintInstruction::Rect(rect) = &mut moved.instructions[7] else {
        panic!("bar 7 is a rectangle");
    };
    rect.x += module;
    assert!(compare_scene(expected, &moved).is_err());

    // One bar one module wider.
    let mut wider = scene.clone();
    let PaintInstruction::Rect(rect) = wider.instructions.last_mut().unwrap() else {
        panic!("the last bar is a rectangle");
    };
    rect.width += module;
    assert!(compare_scene(expected, &wider).is_err());

    // One digit of the expectation changed.
    let mut altered = expected.clone();
    assert_eq!(altered.elements.pop(), Some('1'));
    altered.elements.push('2');
    assert!(compare_scene(&altered, &scene).is_err());

    // The same picture shifted as a whole.
    let mut shifted = expected.clone();
    shifted.first_bar += 1;
    assert!(compare_scene(&shifted, &scene).is_err());
}

#[test]
fn the_reader_reads_crlf_as_lf() {
    let lf = std::fs::read_to_string(fixture_path())
        .unwrap()
        .replace("\r\n", "\n");
    let crlf = lf.replace('\n', "\r\n");
    let (a, b) = (
        parse(lf.as_bytes()).unwrap(),
        parse(crlf.as_bytes()).unwrap(),
    );
    assert_eq!(a.symbols, b.symbols);
    assert_eq!(a.accepts, b.accepts);
    assert_eq!(format!("{:?}", a.cases), format!("{:?}", b.cases));
}

#[test]
fn the_reader_refuses_bad_input_with_a_typed_error() {
    let error = |text: &str| parse(text.as_bytes()).unwrap_err();
    let head = "format\tui97-code39-parity\t1\n";

    let huge = vec![b'#'; MAX_FIXTURE_BYTES as usize + 1];
    assert_eq!(parse(&huge).unwrap_err(), FixtureError::TooLarge);
    assert_eq!(parse(&[0xff]).unwrap_err(), FixtureError::NotUtf8);
    assert_eq!(error(""), FixtureError::Truncated);
    assert_eq!(error(head), FixtureError::Truncated);
    assert_eq!(error("format\tother\t1\n"), FixtureError::UnexpectedLine(1));
    assert_eq!(
        error(&format!("{head}surprise\n")),
        FixtureError::UnexpectedLine(2)
    );
    assert_eq!(
        error(&format!("{head}case\tx\nvalue\t\\q\n")),
        FixtureError::BadEscape(3)
    );
    assert_eq!(
        error(&format!("{head}accepts\tzz\tA\n")),
        FixtureError::BadNumber(2)
    );
    assert_eq!(
        error(&format!("{head}case\tx\nvalue\tA\n")),
        FixtureError::Truncated
    );
    // A case name may be used only once.
    let one = "case\tx\nvalue\t*\nstatus\terror\tno\nend\n";
    assert_eq!(
        error(&format!("{head}{one}{one}")),
        FixtureError::DuplicateCase(6)
    );
    // A refused case has no picture to diverge from, and a reason is required.
    let refused = format!("{head}case\tx\nvalue\t*\nstatus\terror\tno\n");
    assert_eq!(
        error(&format!("{refused}divergence\twhy\nend\n")),
        FixtureError::UnexpectedLine(5)
    );
    assert_eq!(
        error(&format!("{head}eof\t0\t0\t1\n")),
        FixtureError::Truncated
    );
}

/// APPROVED DIVERGENCE (owner, 2026-12-29): the old page draws a value of any
/// length, and the Rust layout refuses more than 4096 characters. Real scanners
/// read a few dozen, and the limit bounds the scene built from untrusted input.
/// Both sides are held here, so neither can change unnoticed.
#[test]
fn p1_divergence_one_past_the_cap_is_refused_where_the_old_page_drew_it() {
    let corpus = load();

    // At the limit there is no difference at all.
    let longest = corpus.case("longest-accepted");
    let at_the_cap = longest.accepted.as_ref().unwrap();
    assert_eq!(check_scene(longest, at_the_cap), Ok(()));

    // One past it, the old page still drew every symbol: five bars each, for
    // the value and the two `*`.
    let case = corpus.case("one-past-rust-cap");
    assert!(case.divergence.is_some());
    assert!(case.ok);
    let old = case.accepted.as_ref().expect("the old page's scene");
    assert_eq!(old.bars, 5 * (RUST_LONGEST + 1 + 2));
    assert_eq!(old.scene.elements.len(), 2 * old.bars - 1);
    assert!(old.scene.width_modules > at_the_cap.scene.width_modules);

    // Rust refuses it with the layout's typed error ...
    let runs = expand_code39_runs(&case.value).unwrap();
    let options = PaintBarcode1DOptions {
        human_readable_text: Some(old.normalized.clone()),
        ..PaintBarcode1DOptions::default()
    };
    assert_eq!(
        layout_barcode_1d(&runs, &options, None).err(),
        Some(Barcode1DError::LabelTooLong)
    );
    // ... which `code39`, whose errors are strings, passes on unchanged.
    assert_eq!(
        rust_scene(&case.value).err(),
        Some(Barcode1DError::LabelTooLong.to_string())
    );
}
