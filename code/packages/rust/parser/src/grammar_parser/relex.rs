//! # F12: re-lexing on mismatch, inside `GrammarParser`
//!
//! A parser built with [`GrammarParser::with_lexer`] pulls tokens lazily
//! from a lexer. When the grammar expects token `T`, finds `U`, and a relex
//! rule says `T from U in mode M`, the parser reads that token again in
//! mode `M`; if that gives a `T` the parse goes on, and the tokens after it
//! are re-read as the parser reaches them
//! ([F12](../../../../../specs/F12-parser-driven-lexical-goals.md)).
//!
//! Three pieces of bookkeeping keep that sound:
//!
//! ```text
//!   undo log     every accepted re-read, newest last; a backtrack undoes
//!                the ones made after its checkpoint, newest first
//!   memo         each entry records the highest token index it looked at
//!                (max_examined). Accepting a re-read of token p moves the
//!                entries that looked at p or later into the undo record;
//!                undoing it drops the entries computed from the new tokens
//!                and puts those back
//!   work         one counter for everything done after the first re-read,
//!                capped by the budget below; past it the parse fails
//! ```
//!
//! The budget is `16 x rules x tokens seen + 8 x characters seen + 2^20`
//! (F12 §7). Every element match, memo hit, skipped newline, token lexed
//! (plus its characters), reading reused, override moved, memo bucket
//! visited and memo entry moved is charged. Charging every step, not the
//! steps one review found expensive, is what bounds paths nobody has
//! found yet; the TypeScript port's five security reviews each found one.
//!
//! The `>>` splitter keeps its own undo log. A re-read and a split never
//! touch the same token (a re-read is refused at a split position), so
//! undoing all splits first, then all re-reads, gives the same tokens as
//! undoing them in time order; the split's memo invalidation runs last so
//! it also covers entries a re-read's undo put back.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use grammar_tools::parser_grammar::ParserGrammar;
use grammar_tools::relex::RelexRule;
use lexer::grammar_lexer::LEX_ERROR;
use lexer::token::{Token, TokenType};

use super::{token_has_type, Built, GrammarParseError, GrammarParser, MemoEntry};
use crate::token_source::{LexerTokenSource, RelexUndo, ResumableLexer, TokenSource};

/// Re-read attempts are capped at `RELEX_CAP_FACTOR x (relexable tokens
/// seen) + RELEX_CAP_BASE`; going over fails the parse, never guesses.
pub const RELEX_CAP_FACTOR: usize = 4;
/// See [`RELEX_CAP_FACTOR`].
pub const RELEX_CAP_BASE: usize = 64;
/// Work budget: `RELEX_WORK_FACTOR x rules x tokens seen + RELEX_CHAR_FACTOR
/// x characters seen + RELEX_WORK_BASE`. Ordinary code costs a small
/// multiple of rules x tokens (about 1.2 for ES2025 in the TypeScript port),
/// so the factor leaves a wide margin.
pub const RELEX_WORK_FACTOR: u64 = 16;
/// See [`RELEX_WORK_FACTOR`]. Keeps a file with one huge comment parseable
/// now that re-lexing is charged by the character.
pub const RELEX_CHAR_FACTOR: u64 = 8;
/// See [`RELEX_WORK_FACTOR`].
pub const RELEX_WORK_BASE: u64 = 1 << 20;

/// Refusal: more re-read attempts than the cap allows.
pub const RELEX_LIMIT_MESSAGE: &str = "re-lex limit exceeded; the input is too ambiguous to parse";
/// Refusal: re-reading cost more than the work budget allows.
pub const RELEX_BUDGET_MESSAGE: &str = "re-lex work budget exceeded; the input is too ambiguous to parse";
/// Refusal: the lexer itself failed (an E8 refusal, a broken contract).
pub const LEXER_FAILED_MESSAGE: &str = "the lexer failed";
/// Refusal: `parse()` twice on a parser built with `with_lexer`.
pub const LAZY_PARSER_REUSED_MESSAGE: &str =
    "this parser already ran; build a new one with GrammarParser::with_lexer";
/// Refusal: pre-parse hooks need the whole token list.
pub const LAZY_PRE_PARSE_HOOKS_MESSAGE: &str =
    "pre-parse hooks need the whole token list; a parser built with_lexer reads tokens lazily";
/// Refusal: the stream ended at text that does not lex, not at EOF.
pub const INPUT_DOES_NOT_LEX_MESSAGE: &str = "the input does not lex to its end";

/// F12 accounting so far, from [`GrammarParser::relex_stats`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RelexStats {
    pub attempts: usize,
    pub work: u64,
    pub budget: u64,
}

type MemoKey = (usize, usize);

/// The packrat cache, optionally indexed by how far each entry looked.
///
/// "Every entry that looked at token p or later" is a scan of the whole
/// cache without an index: O(rules x tokens) per re-read, which made a file
/// with one correction per statement quadratic (16 s for 16,000 statements
/// in the TypeScript port's first draft). Here entries are also filed in
/// buckets by `max_examined`, and only buckets at or past p are visited:
///
/// ```text
///   max_examined:  0    1    2      3    4
///   bucket:       {a}  {}   {b,c}  {}   {d}      take_from(3) visits 4, 3
/// ```
///
/// A bucket may hold stale keys (an entry removed or re-filed elsewhere);
/// they are skipped, and visiting them is charged. Parsers built from a
/// token vector never index.
pub(super) struct Memo {
    entries: HashMap<MemoKey, MemoEntry>,
    by_examined: Option<Vec<Vec<MemoKey>>>,
}

impl Memo {
    pub(super) fn new(indexed: bool) -> Self {
        Memo { entries: HashMap::new(), by_examined: indexed.then(Vec::new) }
    }

    pub(super) fn get(&self, key: &MemoKey) -> Option<&MemoEntry> {
        self.entries.get(key)
    }

    pub(super) fn insert(&mut self, key: MemoKey, entry: MemoEntry) {
        if let Some(buckets) = &mut self.by_examined {
            let at = entry.max_examined;
            if buckets.len() <= at {
                buckets.resize_with(at + 1, Vec::new);
            }
            buckets[at].push(key);
        }
        self.entries.insert(key, entry);
    }

    /// The token-vector rule for a `>>` split: keep entries that ended
    /// before `pos` (unchanged from before F12).
    pub(super) fn retain_end_before(&mut self, pos: usize) {
        self.entries.retain(|_, entry| entry.end_pos < pos);
    }

    /// Remove and return the entries with `max_examined >= index`, and the
    /// work done (buckets and keys visited). Indexed memos only.
    pub(super) fn take_from(&mut self, index: usize) -> (Vec<(MemoKey, MemoEntry)>, u64) {
        let Some(buckets) = &mut self.by_examined else { return (Vec::new(), 0) };
        let mut taken = Vec::new();
        let mut work = 0;
        for at in (index..buckets.len()).rev() {
            work += 1;
            for key in buckets[at].drain(..) {
                work += 1;
                if self.entries.get(&key).is_some_and(|e| e.max_examined == at) {
                    let entry = self.entries.remove(&key).expect("checked present");
                    taken.push((key, entry));
                }
            }
        }
        buckets.truncate(index);
        (taken, work)
    }
}

// The pre-F12 unit tests inspect the memo as the `HashMap` it used to be.
#[cfg(test)]
impl Memo {
    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
impl std::ops::Index<&MemoKey> for Memo {
    type Output = MemoEntry;
    fn index(&self, key: &MemoKey) -> &MemoEntry {
        &self.entries[key]
    }
}

/// One accepted re-read: how to undo it in the source, and the memo
/// entries it made stale, to put back when it is undone.
pub(super) struct RelexEntry {
    undo: RelexUndo,
    stash: Vec<(MemoKey, MemoEntry)>,
}

/// Everything a parser built with [`GrammarParser::with_lexer`] adds.
pub(super) struct Lazy {
    source: Box<dyn TokenSource>,
    /// Expected token -> [(found kind, mode)], from the relex rules.
    modes: HashMap<String, Vec<(String, Rc<str>)>>,
    pub(super) log: Vec<RelexEntry>,
    attempts: usize,
    work: u64,
    /// Source work before the first re-read: the ordinary packrat parse
    /// every token-vector parser does too, left out of the budget.
    work_before: u64,
    parsed: bool,
    /// Highest token index the computation in progress looked at.
    examined: usize,
    /// Sticky: once set, every element fails at once and `parse` returns it.
    pub(super) fatal: Option<GrammarParseError>,
    /// Read past the end once the parse has failed (a non-NEWLINE that no
    /// element matches, so every loop stops).
    pub(super) stand_in: Token,
}

impl Lazy {
    fn spent(&self) -> u64 {
        (self.work + self.source.work_count()).saturating_sub(self.work_before)
    }

    fn budget(&self, rules: usize) -> u64 {
        RELEX_WORK_FACTOR
            .saturating_mul(rules.max(1) as u64)
            .saturating_mul(self.source.tokens_seen() as u64)
            .saturating_add(RELEX_CHAR_FACTOR.saturating_mul(self.source.chars_seen() as u64))
            .saturating_add(RELEX_WORK_BASE)
    }

    fn fail(&mut self, message: String, tokens: &[Token]) {
        if self.fatal.is_none() {
            let token = tokens.last().cloned().unwrap_or_else(|| self.stand_in.clone());
            self.fatal = Some(GrammarParseError { message, token, depth_exceeded: false });
        }
    }

    /// After any call into the source: a lexer failure is fatal, and once
    /// anything was re-read, so is going over the budget.
    fn check(&mut self, rules: usize, tokens: &[Token]) {
        if let Some(error) = self.source.failure() {
            let message = format!("{LEXER_FAILED_MESSAGE}: {}", error.message);
            self.fail(message, tokens);
        }
        if self.attempts > 0 {
            let (spent, budget) = (self.spent(), self.budget(rules));
            if spent > budget {
                self.fail(format!("{RELEX_BUDGET_MESSAGE} ({spent} > {budget})"), tokens);
            }
        }
    }
}

impl GrammarParser {
    /// A parser that pulls tokens from `lexer` as it goes (F12), so the
    /// grammar's relex rules can correct the lexer's first guess.
    ///
    /// ```
    /// use grammar_tools::parser_grammar::parse_parser_grammar_with_relex;
    /// use grammar_tools::token_grammar::parse_token_grammar;
    /// use lexer::grammar_lexer::GrammarLexer;
    /// use parser::grammar_parser::GrammarParser;
    ///
    /// let tokens = parse_token_grammar(
    ///     "NAME = /[a-z]+/\nREGEX = /\\/[a-z]+\\//\nSLASH = \"/\"\nskip:\n  WS = / /\ngroup div:\n  SLASH = \"/\"\n",
    /// ).unwrap();
    /// let (grammar, relex) = parse_parser_grammar_with_relex(
    ///     "relex:\n  SLASH from REGEX in mode div\nexpr = NAME { SLASH NAME } ;",
    /// ).unwrap();
    /// // The lexer's first guess reads `/ b /` as a REGEX; the grammar
    /// // wants SLASH there, so the parser re-reads it in mode `div`.
    /// let lexer = GrammarLexer::new_owned("a / b / c".to_string(), &tokens);
    /// let ast = GrammarParser::with_lexer(lexer, grammar, &relex.unwrap()).parse();
    /// assert!(ast.is_ok());
    /// ```
    ///
    /// The relex rules come beside the grammar (see `grammar_tools::relex`
    /// for why). With no rules it parses exactly as the token-vector
    /// parser does on `tokenize()` output. A lazy parser is single-use and
    /// refuses pre-parse hooks.
    pub fn with_lexer<L>(lexer: L, grammar: ParserGrammar, relex: &[RelexRule]) -> Self
    where
        L: ResumableLexer + 'static,
    {
        let mut modes: HashMap<String, Vec<(String, Rc<str>)>> = HashMap::new();
        let mut relexable: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for rule in relex {
            let mode: Rc<str> = Rc::from(rule.mode.as_str());
            for from in &rule.from {
                modes.entry(rule.target.clone()).or_default().push((from.clone(), Rc::clone(&mode)));
                if seen.insert(from.clone()) {
                    relexable.push(from.clone());
                }
            }
        }
        let mut parser = GrammarParser::new(Vec::new(), grammar);
        parser.memo = Memo::new(true);
        parser.lazy = Some(Box::new(Lazy {
            source: Box::new(LexerTokenSource::new(lexer, relexable)),
            modes,
            log: Vec::new(),
            attempts: 0,
            work: 0,
            work_before: 0,
            parsed: false,
            examined: 0,
            fatal: None,
            stand_in: Token {
                cv: None,
                type_: TokenType::Name,
                value: String::new(),
                line: 1,
                column: 1,
                type_name: Some(LEX_ERROR.to_string()),
                flags: None,
            },
        }));
        parser
    }

    /// Re-read attempts, work charged since the first one, and the budget
    /// at the input size seen so far. All zero for a token-vector parser.
    pub fn relex_stats(&self) -> RelexStats {
        let Some(lazy) = &self.lazy else { return RelexStats::default() };
        RelexStats {
            attempts: lazy.attempts,
            work: if lazy.attempts == 0 { 0 } else { lazy.spent() },
            budget: lazy.budget(self.rules.len()),
        }
    }

    /// Lex up to token `index` (lazy parsers), recording that the
    /// computation in progress looked at it.
    pub(super) fn fill(&mut self, index: usize) {
        let rules = self.rules.len();
        let Some(lazy) = self.lazy.as_deref_mut() else { return };
        lazy.examined = lazy.examined.max(index);
        if lazy.fatal.is_none() && index >= self.tokens.len() {
            lazy.source.fill(&mut self.tokens, index);
            lazy.check(rules, &self.tokens);
        }
    }

    /// Charge `units` of work once anything was re-read, and check the budget.
    pub(super) fn charge(&mut self, units: u64) {
        let rules = self.rules.len();
        if let Some(lazy) = self.lazy.as_deref_mut().filter(|l| l.attempts > 0) {
            lazy.work += units;
            lazy.check(rules, &self.tokens);
        }
    }

    /// Whether a lazy parse has failed for good (budget, cap, lexer).
    pub(super) fn is_fatal(&self) -> bool {
        self.lazy.as_ref().is_some_and(|l| l.fatal.is_some())
    }

    /// The undo-log length, for checkpoints (always 0 for token vectors).
    pub(super) fn relex_log_len(&self) -> usize {
        self.lazy.as_ref().map_or(0, |l| l.log.len())
    }

    /// Start tracking how far the computation at `start` looks; returns
    /// the caller's high-water mark for [`Self::end_examine`].
    pub(super) fn begin_examine(&mut self, start: usize) -> usize {
        self.lazy.as_deref_mut().map_or(0, |l| std::mem::replace(&mut l.examined, start))
    }

    /// Finish a computation begun with [`Self::begin_examine`]: returns how
    /// far it looked and folds that into the caller's mark.
    pub(super) fn end_examine(&mut self, outer: usize) -> usize {
        self.lazy.as_deref_mut().map_or(0, |l| {
            let mine = l.examined;
            l.examined = mine.max(outer);
            mine
        })
    }

    /// A memo hit looked as far as the entry did.
    pub(super) fn note_examined(&mut self, max_examined: usize) {
        if let Some(lazy) = self.lazy.as_deref_mut() {
            lazy.examined = lazy.examined.max(max_examined);
        }
    }

    /// Drop the memo entries a `>>` split at `pos` made stale: the
    /// token-vector rule (ended at or past `pos`) as before, or, lazily,
    /// the entries that looked at `pos` or later (charged).
    pub(super) fn invalidate_split(&mut self, pos: usize) {
        if self.lazy.is_some() {
            let (_, work) = self.memo.take_from(pos);
            self.charge(work);
        } else {
            self.memo.retain_end_before(pos);
        }
    }

    /// Checks before a lazy parse: single use, no pre-parse hooks.
    pub(super) fn lazy_prelude(&mut self) -> Result<(), GrammarParseError> {
        let hooks = !self.pre_parse_hooks.is_empty();
        let Some(lazy) = self.lazy.as_deref_mut() else { return Ok(()) };
        let refuse = |message: &str, lazy: &Lazy| GrammarParseError {
            message: message.to_string(),
            token: lazy.stand_in.clone(),
            depth_exceeded: false,
        };
        if lazy.parsed {
            return Err(refuse(LAZY_PARSER_REUSED_MESSAGE, lazy));
        }
        lazy.parsed = true;
        if hooks {
            return Err(refuse(LAZY_PRE_PARSE_HOOKS_MESSAGE, lazy));
        }
        Ok(())
    }

    /// The sticky failure of a lazy parse, if any.
    pub(super) fn lazy_failure(&self) -> Option<GrammarParseError> {
        self.lazy.as_ref().and_then(|l| l.fatal.clone())
    }

    /// A lazy parse may only succeed on a stream that ended at a real EOF.
    /// (The source already stops at a `LEX_ERROR` and never returns the
    /// lexer's stopped EOF after it; this is the second, independent check.)
    pub(super) fn lazy_ended_at_eof(&self) -> Result<(), GrammarParseError> {
        let Some(lazy) = &self.lazy else { return Ok(()) };
        match self.tokens.last() {
            Some(t) if t.type_ == TokenType::Eof && t.type_name.as_deref() != Some(LEX_ERROR) => Ok(()),
            last => Err(GrammarParseError {
                message: INPUT_DOES_NOT_LEX_MESSAGE.to_string(),
                token: last.cloned().unwrap_or_else(|| lazy.stand_in.clone()),
                depth_exceeded: false,
            }),
        }
    }

    /// Try to re-read the token at the cursor as `expected`, per the relex
    /// rules. On success the re-read is logged for undo, the stale memo
    /// entries are moved into the log, and the new token is consumed.
    pub(super) fn try_relex(&mut self, expected: &str) -> Option<Vec<Built>> {
        let pos = self.pos;
        // A `>>` split rewrote this token in place; re-lexing from the
        // snapshot before it would re-read the half already consumed.
        if self.split_undo_log.last().is_some_and(|(p, _)| *p >= pos) {
            return None;
        }
        self.fill(pos);
        let rules = self.rules.len();
        let lazy = self.lazy.as_deref_mut()?;
        let found = self.tokens.get(pos)?;
        if lazy.fatal.is_some() {
            return None;
        }
        let mode = lazy
            .modes
            .get(expected)?
            .iter()
            .find(|(from, _)| token_has_type(found, from))
            .map(|(_, mode)| Rc::clone(mode))?;

        let cap = RELEX_CAP_FACTOR * lazy.source.relexable_count() + RELEX_CAP_BASE;
        if lazy.attempts >= cap {
            lazy.fail(format!("{RELEX_LIMIT_MESSAGE} ({cap} attempts)"), &self.tokens[..=pos]);
            return None;
        }
        if lazy.attempts == 0 {
            lazy.work_before = lazy.source.work_count();
        }
        lazy.attempts += 1;

        // Look before committing: a reading that does not fit changes
        // nothing and costs one token.
        let peeked = lazy.source.peek_at(&mut self.tokens, pos, &mode);
        lazy.check(rules, &self.tokens);
        if lazy.fatal.is_some() || !peeked.is_some_and(|t| token_has_type(&t, expected)) {
            return None;
        }
        let undo = lazy.source.relex_at(&mut self.tokens, pos, &mode)?;
        lazy.check(rules, &self.tokens);
        if lazy.fatal.is_some() || !self.tokens.get(pos).is_some_and(|t| token_has_type(t, expected)) {
            // A source whose peek and commit disagree; never keep it.
            lazy.source.undo(&mut self.tokens, undo);
            return None;
        }
        let (stash, work) = self.memo.take_from(pos);
        lazy.work += work + stash.len() as u64;
        lazy.log.push(RelexEntry { undo, stash });
        if self.furthest_pos >= pos {
            self.furthest_pos = 0;
            self.furthest_expected.clear();
        }
        lazy.check(rules, &self.tokens);
        let token = self.tokens[pos].clone();
        self.pos = pos + 1;
        Some(vec![Built::Token(token)])
    }

    /// Undo re-reads newer than `mark`, newest first.
    ///
    /// For a re-read of token p: accepting it moved the entries that looked
    /// at p or later (computed from the old tokens) into its record; now
    /// the entries that looked at p or later were computed from the new
    /// tokens, so they go, and the recorded ones come back, because the old
    /// tokens are back exactly. Backtracking therefore never recomputes, or
    /// re-reads, what it had already worked out for the original tokens.
    pub(super) fn rollback(&mut self, mark: usize) {
        let rules = self.rules.len();
        let Some(lazy) = self.lazy.as_deref_mut() else { return };
        while lazy.log.len() > mark {
            let RelexEntry { undo, stash } = lazy.log.pop().expect("log longer than mark");
            let index = undo.index;
            lazy.source.undo(&mut self.tokens, undo);
            let (_, work) = self.memo.take_from(index);
            lazy.work += work + stash.len() as u64;
            for (key, entry) in stash {
                self.memo.insert(key, entry);
            }
            if self.furthest_pos >= index {
                self.furthest_pos = 0;
                self.furthest_expected.clear();
            }
            lazy.check(rules, &self.tokens);
        }
    }
}
