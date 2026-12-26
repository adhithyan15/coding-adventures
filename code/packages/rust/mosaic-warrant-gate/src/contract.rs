//! What a component's `.warrant` declares.
//!
//! Three things are read, each by the narrowest reader that can read it:
//!
//! 1. **The declarations**, by `warrant-grammar`: bounded admission, layout,
//!    parse and type check, the same four calls the repository's Warrant sweep
//!    makes. A misspelt constructor or field inside the file is the checker's
//!    error, not ours.
//! 2. **The `--| [VER04aa]` lines.** VER04aa will let Warrant write the
//!    component's own spellings (`n"#button"`, `n"selected-index"`). Until
//!    then they are comments, which the parser discards, so this module has a
//!    small strict reader for exactly the three forms they take. Anything else
//!    on such a line is an error: a line that cannot be read must not be
//!    skipped.
//! 3. **The text twins** (`-- [VER04l] t"..."`) and the section headings,
//!    also comments. Which byte literals a line holds is taken from the
//!    layout tokens, so a `--` inside a literal cannot confuse it.
//!
//! The forms of the proposed lines:
//!
//! ```text
//!   variant T of KEY[(n"x")] = n"a"[(f: Ty, ...)] | n"b" | ...
//!   record T of KEY (f: Ty, n"g-h": List<Ty>, ...)
//!   payload n"onX" of mosaic.payload(n"onX"): p, q
//! ```

use std::collections::BTreeMap;

use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits, LayoutTokenKind};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits, WarrantFile};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

use crate::diag::{Code, Diagnostic};

/// Largest contract the gate reads. The largest pilot is about 30 KiB.
pub const MAX_CONTRACT_BYTES: usize = 256 * 1024;

/// A name written `n"..."`, with where it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub text: String,
    pub line: usize,
    pub column: usize,
}

/// One `--| [VER04aa]` roster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposed {
    /// The Warrant type that stands for it: `Part`, `Slots`, ...
    pub type_name: String,
    /// `mosaic.part`, `mosaic.value(variant)`, ...
    pub key: String,
    pub members: Vec<Name>,
    /// `(field, type)` of each member that has fields (an event's parameters,
    /// or the whole `Slots` record).
    pub fields: BTreeMap<String, Vec<(String, String)>>,
    pub line: usize,
}

/// Everything the comment lines say.
#[derive(Debug, Clone, Default)]
pub struct Comments {
    pub rosters: Vec<Proposed>,
    /// Problems found while reading them.
    pub problems: Vec<(Code, usize, usize, String)>,
}

// ---------------------------------------------------------------------------
// The proposed-line reader
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Name(String),
    Punct(char),
}

/// Split one proposed line into tokens, each with its 1-based column.
fn lex(body: &str, first_column: usize) -> Result<Vec<(Tok, usize)>, usize> {
    let chars: Vec<char> = body.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let column = first_column + i;
        if c == ' ' {
            i += 1;
        } else if c == 'n' && chars.get(i + 1) == Some(&'"') {
            let mut j = i + 2;
            while j < chars.len() && chars[j] != '"' && chars[j] != '\\' {
                j += 1;
            }
            if chars.get(j) != Some(&'"') || j == i + 2 {
                return Err(column);
            }
            out.push((Tok::Name(chars[i + 2..j].iter().collect()), column));
            i = j + 1;
        } else if c.is_ascii_alphabetic() || c == '_' {
            let mut j = i;
            while j < chars.len() && (chars[j].is_ascii_alphanumeric() || "_.".contains(chars[j])) {
                j += 1;
            }
            out.push((Tok::Word(chars[i..j].iter().collect()), column));
            i = j;
        } else if "=()<>:,|".contains(c) {
            out.push((Tok::Punct(c), column));
            i += 1;
        } else {
            return Err(column);
        }
    }
    Ok(out)
}

/// A cursor over one line's tokens. Every method fails closed.
struct Line<'a> {
    toks: &'a [(Tok, usize)],
    at: usize,
    number: usize,
}

impl Line<'_> {
    fn column(&self) -> usize {
        self.toks
            .get(self.at)
            .or_else(|| self.toks.last())
            .map_or(1, |t| t.1)
    }
    fn next(&mut self) -> Option<&Tok> {
        let t = self.toks.get(self.at).map(|t| &t.0);
        self.at += 1;
        t
    }
    fn eat(&mut self, c: char) -> bool {
        let found = self.toks.get(self.at).is_some_and(|t| t.0 == Tok::Punct(c));
        self.at += usize::from(found);
        found
    }
    fn punct(&mut self, c: char) -> Option<()> {
        self.eat(c).then_some(())
    }
    fn word(&mut self) -> Option<String> {
        match self.next()? {
            Tok::Word(w) => Some(w.clone()),
            _ => None,
        }
    }
    fn keyword(&mut self, k: &str) -> Option<()> {
        (self.word()? == k).then_some(())
    }
    fn name(&mut self) -> Option<Name> {
        let column = self.column();
        match self.next()? {
            Tok::Name(n) => Some(Name {
                text: n.clone(),
                line: self.number,
                column,
            }),
            _ => None,
        }
    }
    /// `Ty` or `List<Ty>` (nesting bounded by the line's own length).
    fn ty(&mut self) -> Option<String> {
        let mut text = self.word()?;
        let mut depth = 0;
        while self.eat('<') {
            depth += 1;
            text.push('<');
            text.push_str(&self.word()?);
        }
        for _ in 0..depth {
            self.punct('>')?;
            text.push('>');
        }
        Some(text)
    }
    /// `(f: Ty, ...)` after the `(`; a field is a word or an `n"..."`.
    fn fields(&mut self) -> Option<Vec<(Name, String)>> {
        let mut out = Vec::new();
        loop {
            let column = self.column();
            let name = match self.next()? {
                Tok::Word(w) | Tok::Name(w) => Name {
                    text: w.clone(),
                    line: self.number,
                    column,
                },
                _ => return None,
            };
            self.punct(':')?;
            out.push((name, self.ty()?));
            if self.eat(')') {
                return Some(out);
            }
            self.punct(',')?;
        }
    }
    fn done(&self) -> Option<()> {
        (self.at == self.toks.len()).then_some(())
    }
}

/// `mosaic.value` + `n"variant"` -> `mosaic.value(variant)`.
fn roster_key(kind: &str, of: Option<Name>) -> String {
    match of {
        Some(n) => format!("{kind}({})", n.text),
        None => kind.to_string(),
    }
}

fn parse_variant(line: &mut Line<'_>) -> Option<Proposed> {
    let type_name = line.word()?;
    line.keyword("of")?;
    let kind = line.word()?;
    let of = if line.eat('(') {
        let n = line.name()?;
        line.punct(')')?;
        Some(n)
    } else {
        None
    };
    line.punct('=')?;
    let mut members = Vec::new();
    let mut fields = BTreeMap::new();
    loop {
        let member = line.name()?;
        if line.eat('(') {
            let list = line.fields()?;
            fields.insert(
                member.text.clone(),
                list.into_iter().map(|(n, t)| (n.text, t)).collect(),
            );
        }
        members.push(member);
        if !line.eat('|') {
            break;
        }
    }
    line.done()?;
    Some(Proposed {
        type_name,
        key: roster_key(&kind, of),
        members,
        fields,
        line: line.number,
    })
}

fn parse_record(line: &mut Line<'_>) -> Option<Proposed> {
    let type_name = line.word()?;
    line.keyword("of")?;
    let key = line.word()?;
    line.punct('(')?;
    let list = line.fields()?;
    line.done()?;
    let members = list.iter().map(|(n, _)| n.clone()).collect();
    let typed = list.into_iter().map(|(n, t)| (n.text, t)).collect();
    Some(Proposed {
        fields: BTreeMap::from([(type_name.clone(), typed)]),
        type_name,
        key,
        members,
        line: line.number,
    })
}

fn parse_payload(line: &mut Line<'_>) -> Option<(Proposed, bool)> {
    let event = line.name()?;
    line.keyword("of")?;
    line.keyword("mosaic.payload")?;
    line.punct('(')?;
    let of = line.name()?;
    line.punct(')')?;
    line.punct(':')?;
    let mut members = Vec::new();
    loop {
        let column = line.column();
        members.push(Name {
            text: line.word()?,
            line: line.number,
            column,
        });
        if !line.eat(',') {
            break;
        }
    }
    line.done()?;
    let agrees = event.text == of.text;
    Some((
        Proposed {
            type_name: "payload".to_string(),
            key: roster_key("mosaic.payload", Some(of)),
            members,
            fields: BTreeMap::new(),
            line: line.number,
        },
        agrees,
    ))
}

/// The proposed rosters in `text`, and every line that could not be read.
pub fn read_proposed(text: &str) -> Comments {
    const MARK: &str = "--| [VER04aa]";
    let mut out = Comments::default();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let trimmed = line.trim_start();
        if !trimmed.starts_with("--|") {
            continue;
        }
        let Some(body) = trimmed.strip_prefix(MARK) else {
            out.problems.push((
                Code::C101,
                number,
                1,
                "a `--|` line must be a `--| [VER04aa]` line".to_string(),
            ));
            continue;
        };
        let first_column = line.chars().count() - body.chars().count() + 1;
        let parsed = lex(body, first_column).map_err(Some).and_then(|toks| {
            let mut cursor = Line {
                toks: &toks,
                at: 0,
                number,
            };
            let roster = match cursor.word().as_deref() {
                Some("variant") => parse_variant(&mut cursor).map(|p| (p, true)),
                Some("record") => parse_record(&mut cursor).map(|p| (p, true)),
                Some("payload") => parse_payload(&mut cursor),
                _ => None,
            };
            roster.ok_or_else(|| Some(cursor.column()))
        });
        match parsed {
            Ok((roster, agrees)) => {
                if !agrees {
                    out.problems.push((
                        Code::C101,
                        number,
                        first_column,
                        format!(
                            "a payload row names a different event than `{}`",
                            roster.key
                        ),
                    ));
                }
                out.rosters.push(roster);
            }
            Err(column) => out.problems.push((
                Code::C101,
                number,
                column.unwrap_or(1),
                "unreadable `--| [VER04aa]` line".to_string(),
            )),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Text twins (interim, until VER04l)
// ---------------------------------------------------------------------------

/// Decode the inside of a `t"..."`: `\\ \" \n \r \t \0 \u{h}`.
fn decode_escape(chars: &mut std::str::Chars<'_>) -> Option<char> {
    match chars.next()? {
        'n' => Some('\n'),
        'r' => Some('\r'),
        't' => Some('\t'),
        '0' => Some('\0'),
        '\\' => Some('\\'),
        '"' => Some('"'),
        'u' => {
            if chars.next()? != '{' {
                return None;
            }
            let mut value = 0u32;
            for digits in 0..=6 {
                let c = chars.next()?;
                if c == '}' && digits > 0 {
                    return char::from_u32(value);
                }
                value = value * 16 + c.to_digit(16)?;
            }
            None
        }
        _ => None,
    }
}

/// `t"a", t"b"` -> `["a", "b"]`, or `None` if it is anything else.
pub fn read_twins(rest: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut chars = rest.trim().chars();
    loop {
        if chars.next()? != 't' || chars.next()? != '"' {
            return None;
        }
        let mut text = String::new();
        loop {
            match chars.next()? {
                '"' => break,
                '\\' => text.push(decode_escape(&mut chars)?),
                c => text.push(c),
            }
        }
        out.push(text);
        let after = chars.as_str().trim_start();
        if after.is_empty() {
            return Some(out);
        }
        chars = after.strip_prefix(',')?.trim_start().chars();
    }
}

/// The bytes a `b"..."` literal holds, from its source spelling.
fn literal_bytes(raw: &str) -> Option<Vec<u8>> {
    let inner = raw.strip_prefix("b\"")?.strip_suffix('"')?;
    if inner.len() % 2 != 0 || !inner.is_ascii() {
        return None;
    }
    (0..inner.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&inner[i..i + 2], 16).ok())
        .collect()
}

/// Check each line's twins against the byte literals on it. `literals` maps a
/// line number to its literals and the byte offset just past its last token.
fn check_twins(
    text: &str,
    literals: &BTreeMap<usize, (Vec<String>, usize)>,
    path: &str,
    out: &mut Vec<Diagnostic>,
) {
    const MARK: &str = "-- [VER04l]";
    let mut offset = 0;
    for (index, line) in text.split('\n').enumerate() {
        let number = index + 1;
        let start = offset;
        offset += line.len() + 1;
        let (hex, end) = literals
            .get(&number)
            .map_or((&[][..], start), |(h, end)| (h.as_slice(), *end));
        // Only what follows the last token can be this line's comment.
        let comment = line
            .get(end.saturating_sub(start)..)
            .unwrap_or("")
            .trim_start();
        let bytes: Vec<Option<Vec<u8>>> = hex.iter().map(|h| literal_bytes(h)).collect();
        let mut fail = |message: &str| {
            out.push(Diagnostic::new(Code::C106, path, number, 1, message));
        };
        if bytes.iter().any(Option::is_none) {
            fail("a byte literal is not an even number of hex digits");
            continue;
        }
        let bytes: Vec<Vec<u8>> = bytes.into_iter().flatten().collect();
        let non_empty: Vec<&Vec<u8>> = bytes.iter().filter(|b| !b.is_empty()).collect();
        let Some(rest) = comment.strip_prefix(MARK) else {
            // A full-line comment may quote the marker; code may not omit it.
            if !non_empty.is_empty() {
                fail("a non-empty b\"...\" has no `-- [VER04l] t\"...\"` twin");
            }
            continue;
        };
        if end == start {
            continue;
        }
        let Some(twins) = read_twins(rest) else {
            fail("unreadable `-- [VER04l]` twin");
            continue;
        };
        // Empty literals may be written plainly, without a twin.
        let marked: Vec<&Vec<u8>> = if twins.len() == bytes.len() {
            bytes.iter().collect()
        } else {
            non_empty
        };
        if marked.len() != twins.len() {
            fail(&format!(
                "{} byte literals and {} twins",
                bytes.len(),
                twins.len()
            ));
            continue;
        }
        for (b, t) in marked.iter().zip(&twins) {
            if b.as_slice() != t.as_bytes() {
                fail(&format!("a byte literal is not t\"{t}\""));
            }
        }
    }
}

/// A `--|` line is read only when it stands alone. After code it would look
/// like a declaration of names and be silently ignored, so it is refused. The
/// comment starts where the line's last layout token ends.
fn check_trailing_marks(
    text: &str,
    literals: &BTreeMap<usize, (Vec<String>, usize)>,
    path: &str,
    out: &mut Vec<Diagnostic>,
) {
    let mut start = 0;
    for (index, line) in text.split('\n').enumerate() {
        if let Some((_, end)) = literals.get(&(index + 1)) {
            let after = line.get(end.saturating_sub(start)..).unwrap_or("");
            if after.trim_start().starts_with("--|") {
                out.push(Diagnostic::new(
                    Code::C101,
                    path,
                    index + 1,
                    1,
                    "`--|` after code is not read; give it a line of its own",
                ));
            }
        }
        start += line.len() + 1;
    }
}

// ---------------------------------------------------------------------------
// The whole contract
// ---------------------------------------------------------------------------

/// A parsed and type-checked contract, lent to `run`.
pub struct Contract<'a> {
    pub path: &'a str,
    pub text: &'a str,
    pub file: &'a WarrantFile<'a>,
    pub comments: Comments,
    /// 1-based line of the `warrant` header.
    pub header_line: usize,
    /// Whether the Warrant checker accepted the file. When it did not, the
    /// names are still compared (so a misspelt stand-in gets a `C105` and not
    /// only the checker's error), but nothing is evaluated.
    pub typed: bool,
}

/// Parse, type check and read the comment lines of `bytes`, then hand the
/// result to `run`. (The syntax tree borrows from buffers that live only
/// here, hence the callback.) Twin mismatches are appended to `out`.
pub fn with_contract<R>(
    path: &str,
    bytes: &[u8],
    out: &mut Vec<Diagnostic>,
    run: impl FnOnce(&Contract<'_>, &mut Vec<Diagnostic>) -> R,
) -> Option<R> {
    let note = |out: &mut Vec<Diagnostic>, stage: &str, detail: String| {
        out.push(Diagnostic::file(
            Code::C100,
            path,
            &format!("the contract does not {stage}: {detail}"),
        ));
    };
    let fail = |out: &mut Vec<Diagnostic>, stage: &str, detail: String| {
        note(out, stage, detail);
        None
    };
    if bytes.len() > MAX_CONTRACT_BYTES {
        return fail(out, "load", "file is larger than the limit".to_string());
    }
    let doc = match SourceDocument::admit(bytes, SourceLimits::default()) {
        Ok(doc) => doc,
        Err(e) => return fail(out, "load", e.code().to_string()),
    };
    let tokens = match capture_layout(&doc, LayoutLimits::default()) {
        Ok(tokens) => tokens,
        Err(e) => return fail(out, "lex", e.to_string()),
    };
    let file = match parse_document(&tokens, &doc, ParserLimits::default()) {
        Ok(file) => file,
        Err(e) => return fail(out, "parse", format!("{e:?}")),
    };
    let typed = match check_warrant(&file) {
        Ok(_) => true,
        Err(e) => {
            note(out, "type check", format!("{e:?}"));
            false
        }
    };
    // Admission normalizes line endings; every line number below is in the
    // normalized text, and so is every literal.
    let text = doc.normalized();
    let mut literals: BTreeMap<usize, (Vec<String>, usize)> = BTreeMap::new();
    let mut header_line = 0;
    let mut line_starts = vec![0usize];
    line_starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    let line_of = |offset: usize| line_starts.partition_point(|&s| s <= offset);
    for token in &tokens {
        let coding_adventures_warrant_grammar::layout::TokenSpan::Real { start, end } = token.span
        else {
            continue;
        };
        if header_line == 0 {
            header_line = line_of(start);
        }
        let entry = literals.entry(line_of(start)).or_default();
        if let LayoutTokenKind::Bytes(raw) = token.kind {
            entry.0.push(raw.to_string());
        }
        entry.1 = entry.1.max(end);
    }
    check_twins(text, &literals, path, out);
    check_trailing_marks(text, &literals, path, out);
    let contract = Contract {
        path,
        text,
        file: &file,
        comments: read_proposed(text),
        header_line,
        typed,
    };
    for (code, line, column, message) in &contract.comments.problems {
        out.push(Diagnostic::new(*code, path, *line, *column, message));
    }
    Some(run(&contract, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(line: &str) -> Proposed {
        let c = read_proposed(line);
        assert!(c.problems.is_empty(), "{:?}", c.problems);
        c.rosters.into_iter().next().unwrap()
    }

    #[test]
    fn the_three_forms_are_read() {
        let v =
            one("  --| [VER04aa] variant State of mosaic.state(n\"#button\") = n\"sm\" | n\"md\"");
        assert_eq!(
            (v.type_name.as_str(), v.key.as_str()),
            ("State", "mosaic.state(#button)")
        );
        assert_eq!(v.members[1].text, "md");
        assert_eq!(v.members[0].column, 61);
        let e = one("--| [VER04aa] variant Event of mosaic.event = n\"onSelect\"(index: Int)");
        assert_eq!(
            e.fields["onSelect"],
            [("index".to_string(), "Int".to_string())]
        );
        let r = one(
            "--| [VER04aa] record Slots of mosaic.slot (options: List<Text>, n\"open-index\": Int)",
        );
        assert_eq!(r.members.len(), 2);
        assert_eq!(r.fields["Slots"][0].1, "List<Text>");
        let p =
            one("--| [VER04aa]   payload n\"onToggle\" of mosaic.payload(n\"onToggle\"): index");
        assert_eq!(p.key, "mosaic.payload(onToggle)");
    }

    #[test]
    fn anything_else_on_a_proposed_line_is_refused() {
        for line in [
            "--| [VER04ab] variant Part of mosaic.part = n\"#a\"",
            "--| [VER04aa] variant Part of mosaic.part = n\"#a\" |",
            "--| [VER04aa] variant Part of mosaic.part = n\"#a\" n\"#b\"",
            "--| [VER04aa] variant Part of mosaic.part = n\"#a",
            "--| [VER04aa] variant Part of mosaic.part = n\"\"",
            "--| [VER04aa] variant Part off mosaic.part = n\"#a\"",
            "--| [VER04aa] variant Part of mosaic.part = #a",
            "--| [VER04aa] record Slots of mosaic.slot (a: )",
            "--| [VER04aa] record Slots of mosaic.slot (a: List<Text)",
            "--| [VER04aa] payload n\"a\" of mosaic.payload(n\"b\"): x",
            "--| [VER04aa]",
            "--| note",
        ] {
            assert!(!read_proposed(line).problems.is_empty(), "{line}");
        }
    }

    #[test]
    fn twins_decode_their_escapes() {
        assert_eq!(
            read_twins(r#" t"a\0b\r\n", t"\u{202e}\\\"""#),
            Some(vec!["a\0b\r\n".to_string(), "\u{202e}\\\"".to_string()])
        );
        for bad in [
            "",
            "t\"a",
            "t\"a\",",
            "x",
            r#"t"\q""#,
            r#"t"\u{}""#,
            r#"t"\u{1234567}""#,
            r#"t"\u{d800}""#,
            "t\"a\" x",
        ] {
            assert_eq!(read_twins(bad), None, "{bad}");
        }
    }
}
