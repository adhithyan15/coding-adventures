//! # Token source — tokens on demand, re-readable in another lexer mode (F12)
//!
//! The classic pipeline lexes the whole file, then parses the token vector.
//! That forces the lexer to guess, before the parser has seen anything, how
//! to read tokens whose meaning depends on the grammar's position. In
//! ECMAScript `/` after `)` is usually division, but in
//!
//! ```text
//! if (ok) /re/.test(s)
//! ```
//!
//! it starts a regular expression. F12 lets the parser correct the guess: a
//! token source hands the parser one token at a time, and when the grammar
//! expects a token the guess did not produce, the parser asks the source to
//! read that token again in another lexer mode
//! ([F12 §3](../../../../specs/F12-parser-driven-lexical-goals.md)).
//!
//! ## The model
//!
//! The token stream is a pure function of the source text and an
//! **override map** from token index to lexer mode:
//!
//! ```text
//! token[i] = lex one token from the state after token[i-1],
//!            in mode override[i] (or the active mode when unset)
//! ```
//!
//! The parser's token vector is only a cache of that function, filled
//! lazily as the parser reads. Re-reading token `i` in mode `M` is:
//!
//! 1. set `override[i] = M` and drop the overrides after `i` (they named
//!    tokens of the old stream, which no longer exists);
//! 2. rewind the lexer to its state before token `i`;
//! 3. drop the cached tokens from `i` on; they refill lazily.
//!
//! Undoing a re-read puts the old override entries back and does 2 and 3
//! again. Lexing is deterministic, so the old tokens come back exactly and
//! are never stored: an undo record holds only override entries.
//!
//! ## Where the stream ends
//!
//! The stream ends at the first EOF **or `LEX_ERROR`**. Text the lexer
//! cannot read becomes a `LEX_ERROR` token, and the lexer then answers EOF
//! forever (F12 phase 1). That EOF is not the end of the input, so this
//! source never hands it out: past a `LEX_ERROR`, every index reads as the
//! `LEX_ERROR` itself, which no grammar element consumes. A parse can
//! therefore never finish on the stopped EOF.
//!
//! ## Memory and work
//!
//! Rewinding needs the lexer's state from before token `i`. Snapshots are
//! kept only for tokens that may be re-read (a kind named in some rule's
//! `from` list) and for tokens that already were. Each reading of such a
//! token is cached by mode, with the lexer state after it, so retrying a
//! position never redoes the lexer's work there. Everything the source
//! does that grows with the input is counted in [`TokenSource::work_count`]
//! for the parser's work budget.

use std::rc::Rc;

use lexer::grammar_lexer::{GrammarLexer, LexerSnapshot, LEX_ERROR};
use lexer::token::{LexerError, Token, TokenType};

use crate::grammar_parser::token_has_type;

/// The lexer contract a lazy parser needs. [`GrammarLexer`] satisfies it;
/// tests can inject anything else.
pub trait ResumableLexer {
    /// Everything the next token depends on.
    type State: Clone;
    /// Record the current state.
    fn snapshot(&mut self) -> Result<Self::State, LexerError>;
    /// Return to a state `snapshot` produced.
    fn restore(&mut self, state: &Self::State) -> Result<(), LexerError>;
    /// Lex one token, in `mode` instead of the active one when given.
    fn next_token_in_mode(&mut self, mode: Option<&str>) -> Result<Token, LexerError>;
    /// Source characters consumed so far. Lexing must not move it
    /// backwards; the source charges each token by how far it moved.
    ///
    /// That charge is the true cost only if lexing a token after a
    /// `restore` does no more hidden work than lexing it the first time
    /// did. A regex can read far past what it matches (a string pattern
    /// that scans a long run and fails), and the source re-lexes the
    /// tokens after every re-read, so an implementation must not repeat
    /// such scans on a rewind: `GrammarLexer` caches each scan's outcome
    /// by position and mode.
    fn offset(&self) -> usize;
}

impl ResumableLexer for GrammarLexer<'_> {
    type State = LexerSnapshot;
    fn snapshot(&mut self) -> Result<LexerSnapshot, LexerError> {
        GrammarLexer::snapshot(self)
    }
    fn restore(&mut self, state: &LexerSnapshot) -> Result<(), LexerError> {
        GrammarLexer::restore(self, state)
    }
    fn next_token_in_mode(&mut self, mode: Option<&str>) -> Result<Token, LexerError> {
        GrammarLexer::next_token_in_mode(self, mode)
    }
    fn offset(&self) -> usize {
        GrammarLexer::offset(self)
    }
}

/// The refusal a lexer gets when its `offset` moves backwards while lexing,
/// which would break the work accounting.
pub const OFFSET_BACKWARDS_MESSAGE: &str = "ResumableLexer::offset moved backwards while lexing";

/// What undoing one accepted re-read needs: the index and the overrides
/// that were live at or after it.
pub(crate) struct RelexUndo {
    pub(crate) index: usize,
    saved: Vec<(usize, Rc<str>)>,
}

/// Tokens for a parser, on demand, with re-reading. The parser owns the
/// token vector (`buffer`) and passes it in; only these methods change its
/// length, and only the `>>` split (which the parser undoes before any
/// re-read that could reach it) changes a token in place.
pub(crate) trait TokenSource {
    /// Lex until `buffer` holds `index` or the stream has ended.
    fn fill(&mut self, buffer: &mut Vec<Token>, index: usize);
    /// What [`relex_at`](Self::relex_at) would produce at `index`, without
    /// changing anything. `None` if `index` cannot be re-read.
    fn peek_at(&mut self, buffer: &mut Vec<Token>, index: usize, mode: &Rc<str>) -> Option<Token>;
    /// Read token `index` again in `mode`; later tokens refill lazily.
    fn relex_at(&mut self, buffer: &mut Vec<Token>, index: usize, mode: &Rc<str>) -> Option<RelexUndo>;
    /// Undo a `relex_at`. Records must be undone newest first.
    fn undo(&mut self, buffer: &mut Vec<Token>, record: RelexUndo);
    /// Distinct tokens seen whose kind may be re-read (sizes the cap).
    fn relexable_count(&self) -> usize;
    /// One past the highest token index ever lexed (sizes the budget).
    fn tokens_seen(&self) -> usize;
    /// The furthest source offset lexed (sizes the budget too).
    fn chars_seen(&self) -> usize;
    /// Work so far: tokens lexed plus the characters they consumed,
    /// readings reused and override entries moved.
    fn work_count(&self) -> u64;
    /// The first lexer error, if any. Sticky: the parse must fail.
    fn failure(&self) -> Option<&LexerError>;
}

/// One cached reading of a token: its mode, the token, the state after it.
type Reading<S> = (Option<Rc<str>>, Token, S);

/// A [`TokenSource`] that lexes lazily with a [`ResumableLexer`].
pub(crate) struct LexerTokenSource<L: ResumableLexer> {
    lexer: L,
    /// Token kinds some relex rule may re-read.
    relexable: Vec<String>,
    /// Lexer state before token `i`, for tokens that may be re-read.
    snapshots: Vec<Option<L::State>>,
    /// The override map, sorted by index, so "the overrides from `i` on"
    /// is a binary search and a truncation, not a scan.
    overrides: Vec<(usize, Rc<str>)>,
    /// Readings already lexed at index `i`, by mode. A reading depends only
    /// on the state before `i`, which changes only when an override before
    /// `i` does, so entries survive a truncation at `i`.
    readings: Vec<Vec<Reading<L::State>>>,
    /// Index of the token that ends the stream (EOF or `LEX_ERROR`).
    terminal: Option<usize>,
    work: u64,
    char_high: usize,
    high_water: usize,
    relexable_seen: usize,
    failed: Option<LexerError>,
}

impl<L: ResumableLexer> LexerTokenSource<L> {
    /// `lexer` must be at the start of its input; `relexable` is the union
    /// of every relex rule's `from` list.
    pub(crate) fn new(lexer: L, relexable: Vec<String>) -> Self {
        LexerTokenSource {
            lexer,
            relexable,
            snapshots: Vec::new(),
            overrides: Vec::new(),
            readings: Vec::new(),
            terminal: None,
            work: 0,
            char_high: 0,
            high_water: 0,
            relexable_seen: 0,
            failed: None,
        }
    }

    fn is_relexable(&self, token: &Token) -> bool {
        self.relexable.iter().any(|kind| token_has_type(token, kind))
    }

    /// Lex token `at` in `mode` from the lexer's current state, which must
    /// be the state before token `at`. A cached reading costs one unit;
    /// lexing costs one unit plus the characters consumed.
    fn lex(&mut self, at: usize, mode: Option<&Rc<str>>, cache: bool) -> Result<Token, LexerError> {
        if let Some((_, token, after)) = self
            .readings
            .get(at)
            .and_then(|r| r.iter().find(|(m, _, _)| m.as_ref() == mode))
        {
            let (token, after) = (token.clone(), after.clone());
            self.lexer.restore(&after)?;
            self.work += 1;
            return Ok(token);
        }
        let start = self.lexer.offset();
        let token = self.lexer.next_token_in_mode(mode.map(|m| &**m))?;
        let end = self.lexer.offset();
        if end < start {
            return Err(LexerError {
                message: OFFSET_BACKWARDS_MESSAGE.to_string(),
                line: token.line,
                column: token.column,
            });
        }
        // Charged by characters consumed. A scan that read further and
        // failed is not visible here; the lexer's scan cache makes it a
        // one-off per position and mode, so re-lexing stays this cheap.
        self.work += 1 + (end - start) as u64;
        self.char_high = self.char_high.max(end);
        if cache || self.is_relexable(&token) {
            let after = self.lexer.snapshot()?;
            if self.readings.len() <= at {
                self.readings.resize_with(at + 1, Vec::new);
            }
            self.readings[at].push((mode.cloned(), token.clone(), after));
        }
        Ok(token)
    }

    /// Record a lexer failure and end the stream with a `LEX_ERROR`
    /// stand-in, so every later read terminates.
    fn fail(&mut self, buffer: &mut Vec<Token>, error: LexerError) {
        let token = Token {
            cv: None,
            type_: TokenType::Name,
            value: String::new(),
            line: error.line,
            column: error.column,
            type_name: Some(LEX_ERROR.to_string()),
            flags: None,
        };
        self.failed.get_or_insert(error);
        self.terminal = Some(buffer.len());
        buffer.push(token);
    }

    /// Lex one more token onto `buffer`.
    fn fill_one(&mut self, buffer: &mut Vec<Token>) -> Result<(), LexerError> {
        let at = buffer.len();
        let before = self.lexer.snapshot()?;
        let mode = self.mode_at(at);
        let token = self.lex(at, mode.as_ref(), mode.is_some())?;
        let relexable = self.is_relexable(&token);
        if relexable || mode.is_some() {
            if self.snapshots.len() <= at {
                self.snapshots.resize_with(at + 1, || None);
            }
            self.snapshots[at] = Some(before);
        }
        if at >= self.high_water {
            self.high_water = at + 1;
            self.relexable_seen += usize::from(relexable);
        }
        // EOF ends the stream, and so does a LEX_ERROR: what the lexer
        // returns after one is a stopped EOF, not the end of the input.
        if token.type_ == TokenType::Eof || token.type_name.as_deref() == Some(LEX_ERROR) {
            self.terminal = Some(at);
        }
        buffer.push(token);
        Ok(())
    }

    /// The state before a token that may be re-read.
    fn snapshot_before(&self, buffer: &[Token], index: usize) -> Option<L::State> {
        if index >= buffer.len() {
            return None;
        }
        self.snapshots.get(index).cloned().flatten()
    }

    /// Rewind to the state before token `index` and drop the tokens from
    /// there on. Readings at `index` stay valid; those past it do not.
    fn truncate(&mut self, buffer: &mut Vec<Token>, index: usize) {
        self.fill(buffer, index);
        let Some(before) = self.snapshot_before(buffer, index) else {
            // Only reachable through a broken invariant; fail closed.
            let line = buffer.last().map_or(1, |t| t.line);
            self.fail(buffer, LexerError { message: "relex: no lexer state before the token".into(), line, column: 1 });
            return;
        };
        if let Err(error) = self.lexer.restore(&before) {
            self.fail(buffer, error);
            return;
        }
        buffer.truncate(index);
        self.snapshots.truncate(index);
        self.readings.truncate(index + 1);
        if self.terminal.is_some_and(|t| t >= index) {
            self.terminal = None;
        }
    }

    /// Position in `overrides` of the first entry at or after `index`.
    fn override_search(&self, index: usize) -> usize {
        self.overrides.partition_point(|(i, _)| *i < index)
    }

    fn mode_at(&self, index: usize) -> Option<Rc<str>> {
        let k = self.override_search(index);
        self.overrides.get(k).filter(|(i, _)| *i == index).map(|(_, m)| Rc::clone(m))
    }

    /// Remove and return the overrides at `index` and after, in order.
    /// Charged: uncharged, a walk that tried a re-read at every token below
    /// n live overrides cost O(n²) (the TypeScript port's fourth review).
    fn cut_overrides_from(&mut self, index: usize) -> Vec<(usize, Rc<str>)> {
        let k = self.override_search(index);
        let cut = self.overrides.split_off(k);
        self.work += cut.len() as u64;
        cut
    }
}

impl<L: ResumableLexer> TokenSource for LexerTokenSource<L> {
    fn fill(&mut self, buffer: &mut Vec<Token>, index: usize) {
        while buffer.len() <= index && self.terminal.is_none() {
            if let Err(error) = self.fill_one(buffer) {
                self.fail(buffer, error);
            }
        }
    }

    fn peek_at(&mut self, buffer: &mut Vec<Token>, index: usize, mode: &Rc<str>) -> Option<Token> {
        self.fill(buffer, index);
        let before = self.snapshot_before(buffer, index)?;
        // Lex the one token from the state before it, then put the lexer
        // back where filling left it.
        let result = (|| {
            let resume = self.lexer.snapshot()?;
            self.lexer.restore(&before)?;
            let token = self.lex(index, Some(mode), true)?;
            self.lexer.restore(&resume)?;
            Ok(token)
        })();
        result.map_err(|error| self.fail(buffer, error)).ok()
    }

    fn relex_at(&mut self, buffer: &mut Vec<Token>, index: usize, mode: &Rc<str>) -> Option<RelexUndo> {
        self.fill(buffer, index);
        self.snapshot_before(buffer, index)?;
        let saved = self.cut_overrides_from(index);
        self.overrides.push((index, Rc::clone(mode)));
        self.truncate(buffer, index);
        self.fill(buffer, index);
        Some(RelexUndo { index, saved })
    }

    fn undo(&mut self, buffer: &mut Vec<Token>, record: RelexUndo) {
        self.cut_overrides_from(record.index);
        self.work += record.saved.len() as u64;
        self.overrides.extend(record.saved);
        self.truncate(buffer, record.index);
    }

    fn relexable_count(&self) -> usize {
        self.relexable_seen
    }
    fn tokens_seen(&self) -> usize {
        self.high_water
    }
    fn chars_seen(&self) -> usize {
        self.char_high
    }
    fn work_count(&self) -> u64 {
        self.work
    }
    fn failure(&self) -> Option<&LexerError> {
        self.failed.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammar_tools::token_grammar::{parse_token_grammar, TokenGrammar};

    fn grammar() -> TokenGrammar {
        parse_token_grammar(
            "NAME = /[a-z]+/\nREGEX = /\\/[^\\/\\n]+\\//\nSLASH = /\\//\nskip:\n  WS = /[ ]+/\ngroup div:\n  SLASH = /\\//\n",
        )
        .unwrap()
    }

    fn source(text: &str) -> LexerTokenSource<GrammarLexer<'static>> {
        LexerTokenSource::new(GrammarLexer::new_owned(text.to_string(), &grammar()), vec!["REGEX".into()])
    }

    fn kinds(buffer: &[Token]) -> Vec<String> {
        buffer
            .iter()
            .map(|t| match (&t.type_name, t.type_) {
                (Some(name), _) => name.clone(),
                (None, TokenType::Eof) => "EOF".to_string(),
                (None, other) => other.to_string().to_uppercase(),
            })
            .collect()
    }

    fn all(s: &mut impl TokenSource, buffer: &mut Vec<Token>) -> Vec<String> {
        s.fill(buffer, usize::MAX - 1);
        kinds(buffer)
    }

    #[test]
    fn re_reads_and_undoes_deterministically() {
        let mut s = source("a /b/ c");
        let mut buf = Vec::new();
        assert_eq!(all(&mut s, &mut buf), ["NAME", "REGEX", "NAME", "EOF"]);
        let div: Rc<str> = Rc::from("div");
        assert_eq!(s.peek_at(&mut buf, 1, &div).unwrap().value, "/");
        assert_eq!(buf.len(), 4, "a peek changes nothing");
        let undo = s.relex_at(&mut buf, 1, &div).unwrap();
        assert_eq!(all(&mut s, &mut buf), ["NAME", "SLASH", "NAME", "SLASH", "NAME", "EOF"]);
        s.undo(&mut buf, undo);
        assert_eq!(all(&mut s, &mut buf), ["NAME", "REGEX", "NAME", "EOF"]);
        // A token that may not be re-read has no state to rewind to.
        assert!(s.relex_at(&mut buf, 0, &div).is_none());
        assert!(s.peek_at(&mut buf, 0, &div).is_none());
        assert_eq!(s.relexable_count(), 1, "counted once, however often re-lexed");
    }

    #[test]
    fn restores_later_re_reads_when_an_earlier_one_is_undone() {
        let mut s = source("/a/ /b/");
        let mut buf = Vec::new();
        let div: Rc<str> = Rc::from("div");
        all(&mut s, &mut buf);
        let first = s.relex_at(&mut buf, 1, &div).unwrap();
        assert_eq!(all(&mut s, &mut buf), ["REGEX", "SLASH", "NAME", "SLASH", "EOF"]);
        let second = s.relex_at(&mut buf, 0, &div).unwrap();
        assert_eq!(all(&mut s, &mut buf), ["SLASH", "NAME", "REGEX", "NAME", "SLASH", "EOF"]);
        s.undo(&mut buf, second);
        assert_eq!(all(&mut s, &mut buf), ["REGEX", "SLASH", "NAME", "SLASH", "EOF"]);
        s.undo(&mut buf, first);
        assert_eq!(all(&mut s, &mut buf), ["REGEX", "REGEX", "EOF"]);
    }

    /// The stream stops at a LEX_ERROR: the lexer's EOF after it is never
    /// handed out, so a parse cannot end on it.
    #[test]
    fn a_lex_error_ends_the_stream_and_the_stopped_eof_is_never_returned() {
        let mut s = source("a @ b");
        let mut buf = Vec::new();
        assert_eq!(all(&mut s, &mut buf), ["NAME", LEX_ERROR]);
        assert!(s.failure().is_none(), "a LEX_ERROR is not a lexer failure");
    }

    #[test]
    fn counts_reused_readings_and_moved_overrides_as_work() {
        let mut s = source("/a/");
        let mut buf = Vec::new();
        let div: Rc<str> = Rc::from("div");
        all(&mut s, &mut buf);
        let lexed = s.work_count();
        s.peek_at(&mut buf, 0, &div);
        let peeked = s.work_count();
        assert!(peeked > lexed);
        // Committing reuses the peeked reading: one unit, no lexing.
        let undo = s.relex_at(&mut buf, 0, &div).unwrap();
        assert_eq!(s.work_count(), peeked + 1);
        s.undo(&mut buf, undo);
        // Undo moves the one live override out (1) and puts none back.
        assert_eq!(s.work_count(), peeked + 2);
    }

    /// A lexer whose offset runs backwards is refused, closing the stream.
    #[test]
    fn a_lexer_whose_offset_runs_backwards_fails_closed() {
        struct Backwards(GrammarLexer<'static>, usize);
        impl ResumableLexer for Backwards {
            type State = LexerSnapshot;
            fn snapshot(&mut self) -> Result<LexerSnapshot, LexerError> {
                self.0.snapshot()
            }
            fn restore(&mut self, state: &LexerSnapshot) -> Result<(), LexerError> {
                self.0.restore(state)
            }
            fn next_token_in_mode(&mut self, mode: Option<&str>) -> Result<Token, LexerError> {
                self.1 = 0;
                self.0.next_token_in_mode(mode)
            }
            fn offset(&self) -> usize {
                self.1
            }
        }
        let lexer = Backwards(GrammarLexer::new_owned("a".into(), &grammar()), 5);
        let mut s = LexerTokenSource::new(lexer, vec![]);
        let mut buf = Vec::new();
        assert_eq!(all(&mut s, &mut buf), [LEX_ERROR]);
        assert_eq!(s.failure().unwrap().message, OFFSET_BACKWARDS_MESSAGE);
    }
}
