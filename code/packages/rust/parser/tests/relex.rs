//! F12 phase 2: parser-driven lexical goals (`GrammarParser::with_lexer`).
//!
//! The toy language has the classic ambiguity: `/` may start a regular
//! expression or be division. The toy lexer has no F10 transitions, so its
//! first guess is always "regular expression" where one fits; the grammar's
//! relex rule `SLASH from REGEX in mode div` corrects it. Each property has
//! a negative control: the same input without the rule, or from a token
//! vector, fails. Ported from the TypeScript T2 suite where the engines
//! agree (the Rust engine has no left-recursion growth, so those cases are
//! left out).

// The helper returns the library's own `GrammarParseError` unboxed.
#![allow(clippy::result_large_err)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use grammar_tools::parser_grammar::{parse_parser_grammar, parse_parser_grammar_with_relex, ParserGrammar};
use grammar_tools::relex::RelexRule;
use grammar_tools::token_grammar::{parse_token_grammar, TokenGrammar};
use lexer::grammar_lexer::{GrammarLexer, LexerSnapshot, LEX_ERROR};
use lexer::token::{LexerError, Token, TokenType};
use parser::grammar_parser::{
    collect_tokens, GrammarASTNode, GrammarParseError, GrammarParser, INPUT_DOES_NOT_LEX_MESSAGE,
    LAZY_PARSER_REUSED_MESSAGE, LAZY_PRE_PARSE_HOOKS_MESSAGE, RELEX_BUDGET_MESSAGE, RELEX_CAP_BASE,
    RELEX_CAP_FACTOR, RELEX_LIMIT_MESSAGE, RELEX_WORK_FACTOR,
};
use parser::ResumableLexer;

const TOKENS: &str = "NAME = /[a-z]+/\nNUMBER = /[0-9]+/\nREGEX = /\\/[^\\/\\n]+\\//\nSLASH = /\\//\nLPAREN = /\\(/\nRPAREN = /\\)/\nSEMI = /;/\nskip:\n  WS = /[ \\t\\n]+/\ngroup div:\n  SLASH = /\\//\n";

const RULES: &str = "program = { stmt } ;\nstmt = expr SEMI ;\nexpr = term { SLASH term } ;\nterm = NAME | NUMBER | REGEX | LPAREN expr RPAREN ;";

const DIV: &str = "relex:\n  SLASH from REGEX in mode div\n";

fn tokens() -> TokenGrammar {
    parse_token_grammar(TOKENS).unwrap()
}

/// A grammar and its relex rules (empty when the text has no section).
fn grammar(text: &str) -> (ParserGrammar, Vec<RelexRule>) {
    let (g, relex) = parse_parser_grammar_with_relex(text).unwrap();
    (g, relex.unwrap_or_default())
}

fn lazy_with(source: &str, tokens: &TokenGrammar, text: &str) -> GrammarParser {
    let (g, relex) = grammar(text);
    GrammarParser::with_lexer(GrammarLexer::new_owned(source.to_string(), tokens), g, &relex)
}

fn parse_lazily(source: &str, text: &str) -> Result<GrammarASTNode, GrammarParseError> {
    lazy_with(source, &tokens(), text).parse()
}

fn kind(t: &Token) -> String {
    match (&t.type_name, t.type_) {
        (Some(name), _) => name.clone(),
        (None, other) => other.to_string().to_uppercase(),
    }
}

/// `KIND:value` for every token in the tree.
fn leaves(ast: &GrammarASTNode) -> Vec<String> {
    collect_tokens(ast, None).iter().map(|t| format!("{}:{}", kind(t), t.value)).collect()
}

/// Run `f` on a thread with a big stack: some inputs below recurse deeply,
/// and a debug build's frames are large.
fn big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new().stack_size(256 << 20).spawn(f).unwrap().join().unwrap()
}

// ---------------------------------------------------------------------------
// Re-reading on mismatch
// ---------------------------------------------------------------------------

#[test]
fn re_reads_a_regex_guess_as_division_where_the_grammar_needs_slash() {
    let ast = parse_lazily("a / b / c;", &format!("{DIV}{RULES}")).unwrap();
    assert_eq!(leaves(&ast), ["NAME:a", "SLASH:/", "NAME:b", "SLASH:/", "NAME:c", "SEMI:;"]);
}

#[test]
fn keeps_the_regex_where_the_grammar_wants_one() {
    let ast = parse_lazily("/re/; a / b;", &format!("{DIV}{RULES}")).unwrap();
    assert_eq!(leaves(&ast), ["REGEX:/re/", "SEMI:;", "NAME:a", "SLASH:/", "NAME:b", "SEMI:;"]);
}

#[test]
fn negative_controls_fail_without_the_rule_or_from_a_token_vector() {
    assert!(parse_lazily("a / b / c;", RULES).is_err());
    let vector = GrammarLexer::new("a / b / c;", &tokens()).tokenize().unwrap();
    assert!(GrammarParser::new(vector, grammar(&format!("{DIV}{RULES}")).0).parse().is_err());
}

#[test]
fn parses_like_the_token_vector_parser_when_nothing_needs_re_reading() {
    let outcome = |r: Result<GrammarASTNode, GrammarParseError>| match r {
        Ok(ast) => format!("{:?}", leaves(&ast)),
        Err(e) => format!("error: {e}"),
    };
    for source in ["a;", "(a);", "/re/; 1;", "(a) /re/;", "a b", "", "a;\n\n"] {
        let vector = GrammarLexer::new(source, &tokens()).tokenize().unwrap();
        let eager = GrammarParser::new(vector, parse_parser_grammar(RULES).unwrap()).parse();
        assert_eq!(outcome(parse_lazily(source, RULES)), outcome(eager), "{source:?}");
    }
}

#[test]
fn is_single_use_and_refuses_pre_parse_hooks() {
    let mut parser = lazy_with("a;", &tokens(), RULES);
    parser.parse().unwrap();
    assert_eq!(parser.parse().unwrap_err().message, LAZY_PARSER_REUSED_MESSAGE);
    let mut hooked = lazy_with("a;", &tokens(), RULES);
    hooked.add_pre_parse(Box::new(|t| t));
    assert_eq!(hooked.parse().unwrap_err().message, LAZY_PRE_PARSE_HOOKS_MESSAGE);
    assert_eq!(GrammarParser::new(vec![], parse_parser_grammar(RULES).unwrap()).relex_stats().budget, 0);
}

// ---------------------------------------------------------------------------
// Undo on backtrack
// ---------------------------------------------------------------------------

#[test]
fn restores_the_original_tokens_for_the_next_alternative() {
    // Alternative 1 re-reads `/b/` as SLASH NAME SLASH, then fails at `;`.
    // Alternative 2 needs the original REGEX.
    let text = format!("{DIV}program = NAME SLASH NAME SLASH NAME SEMI | NAME REGEX SEMI ;");
    assert_eq!(leaves(&parse_lazily("a /b/ ;", &text).unwrap()), ["NAME:a", "REGEX:/b/", "SEMI:;"]);
}

#[test]
fn undoes_re_reads_made_inside_lookaheads() {
    for body in ["NAME & ( SLASH NAME ) REGEX SEMI", "NAME ! ( SLASH NUMBER ) REGEX SEMI"] {
        let text = format!("{DIV}program = {body} ;");
        let ast = parse_lazily("a /b/ ;", &text).unwrap();
        assert_eq!(leaves(&ast), ["NAME:a", "REGEX:/b/", "SEMI:;"], "{body}");
    }
}

#[test]
fn undoes_a_separators_re_read_when_no_element_follows_it() {
    // On `a /1/;` the separator re-reads `/1/` as SLASH, then `1` is no
    // NAME, so the repetition stops; `rest` must see the original REGEX.
    let text = format!(
        "{DIV}program = list rest ;\nlist = {{ NAME // SLASH }}+ ;\nrest = REGEX SEMI | SLASH NUMBER SLASH SEMI ;"
    );
    let vector = GrammarLexer::new("a /1/;", &tokens()).tokenize().unwrap();
    let eager = leaves(&GrammarParser::new(vector, grammar(&text).0).parse().unwrap());
    assert_eq!(eager, ["NAME:a", "REGEX:/1/", "SEMI:;"]);
    assert_eq!(leaves(&parse_lazily("a /1/;", &text).unwrap()), eager);
}

// ---------------------------------------------------------------------------
// Memo invalidation
// ---------------------------------------------------------------------------

#[test]
fn does_not_reuse_a_result_computed_from_the_tokens_a_re_read_replaced() {
    // Alternative 1 memoizes `w` at token 2 as NAME c (first guess: NAME a,
    // REGEX /b/, NAME c). Alternative 2 re-reads token 1, which makes token
    // 2 NAME b. A stale memo entry would put `c` there.
    let text = format!("{DIV}program = NAME REGEX w NUMBER | NAME SLASH w SLASH w ;\nw = NAME ;");
    let ast = parse_lazily("a /b/ c", &text).unwrap();
    assert_eq!(leaves(&ast), ["NAME:a", "SLASH:/", "NAME:b", "SLASH:/", "NAME:c"]);
}

#[test]
fn puts_back_what_an_undone_re_read_made_stale_so_nothing_is_re_read_twice() {
    // `e` at 0 is memoized (it looked at tokens 1 and 2 while trying its
    // optional part). alt1's re-read of token 1 moves that entry aside;
    // undoing the re-read must put it back, or alt2 and the last
    // alternative recompute `e` and re-read token 1 again (5 attempts).
    let text = format!(
        "{DIV}program = alt1 | alt2 | e REGEX ;\nalt1 = e SLASH NUMBER ;\nalt2 = e SLASH NUMBER NUMBER ;\ne = NAME [ SLASH NUMBER ] ;"
    );
    let mut parser = lazy_with("x /b/", &tokens(), &text);
    assert_eq!(leaves(&parser.parse().unwrap()), ["NAME:x", "REGEX:/b/"]);
    assert_eq!(parser.relex_stats().attempts, 3);
}

/// A lexer that counts the tokens it lexes in mode `div`.
struct Counting(GrammarLexer<'static>, Rc<Cell<usize>>);

impl ResumableLexer for Counting {
    type State = LexerSnapshot;
    fn snapshot(&mut self) -> Result<LexerSnapshot, LexerError> {
        self.0.snapshot()
    }
    fn restore(&mut self, state: &LexerSnapshot) -> Result<(), LexerError> {
        self.0.restore(state)
    }
    fn next_token_in_mode(&mut self, mode: Option<&str>) -> Result<Token, LexerError> {
        if mode == Some("div") {
            self.1.set(self.1.get() + 1);
        }
        self.0.next_token_in_mode(mode)
    }
    fn offset(&self) -> usize {
        self.0.offset()
    }
}

#[test]
fn re_reads_each_failed_alternative_once_and_lexes_the_reading_once() {
    // Each of 30 alternatives re-reads token 0 and fails; the div reading
    // is lexed once and every later peek and commit reuses it.
    let names: Vec<String> = (0..30).map(|i| format!("r{i}")).collect();
    let text = format!(
        "{DIV}program = {} | REGEX ;\n{}",
        names.join(" | "),
        names.iter().map(|n| format!("{n} = SLASH NUMBER ;\n")).collect::<String>()
    );
    let (g, relex) = grammar(&text);
    let lexed = Rc::new(Cell::new(0));
    let lexer = Counting(GrammarLexer::new_owned("/b/".into(), &tokens()), Rc::clone(&lexed));
    let mut parser = GrammarParser::with_lexer(lexer, g, &relex);
    assert_eq!(leaves(&parser.parse().unwrap()), ["REGEX:/b/"]);
    assert_eq!(parser.relex_stats().attempts, 30);
    assert_eq!(lexed.get(), 1);
}

// ---------------------------------------------------------------------------
// Deferred lexing errors and the stopped stream
// ---------------------------------------------------------------------------

#[test]
fn never_matches_a_lex_error_by_type_or_by_literal() {
    assert!(parse_lazily("a @ b", "program = NAME \"@\" NAME ;").is_err());
    assert!(parse_lazily("a @ b", &format!("program = NAME {LEX_ERROR} NAME ;")).is_err());
}

#[test]
fn the_stream_stops_at_a_lex_error_and_never_ends_successfully_there() {
    // The lexer answers EOF after `@`; a parse that reached that EOF would
    // accept `a b` and ignore the rest. It must fail at the LEX_ERROR.
    for text in ["program = NAME { NAME } ;", "program = NAME { NAME } [ EOF ] ;", "program = { NAME } @asi(SEMI) ;"] {
        let error = parse_lazily("a b @ c", text).unwrap_err();
        assert_eq!(error.token.type_name.as_deref(), Some(LEX_ERROR), "{text}: {error}");
    }
}

/// A lexer whose end of input is marked as a stopped stream: an EOF token
/// that carries the `LEX_ERROR` name.
struct StoppedEof(GrammarLexer<'static>);

impl ResumableLexer for StoppedEof {
    type State = LexerSnapshot;
    fn snapshot(&mut self) -> Result<LexerSnapshot, LexerError> {
        self.0.snapshot()
    }
    fn restore(&mut self, state: &LexerSnapshot) -> Result<(), LexerError> {
        self.0.restore(state)
    }
    fn next_token_in_mode(&mut self, mode: Option<&str>) -> Result<Token, LexerError> {
        let mut token = self.0.next_token_in_mode(mode)?;
        if token.type_ == TokenType::Eof {
            token.type_name = Some(LEX_ERROR.to_string());
        }
        Ok(token)
    }
    fn offset(&self) -> usize {
        self.0.offset()
    }
}

#[test]
fn an_eof_marking_a_stopped_stream_is_not_a_successful_end() {
    let (g, relex) = grammar(RULES);
    let lexer = StoppedEof(GrammarLexer::new_owned("a;".into(), &tokens()));
    let error = GrammarParser::with_lexer(lexer, g, &relex).parse().unwrap_err();
    assert_eq!(error.message, INPUT_DOES_NOT_LEX_MESSAGE);
    // Control: the same input from the plain lexer parses.
    assert!(parse_lazily("a;", RULES).is_ok());
}

#[test]
fn recovers_from_text_that_only_lexes_under_the_right_reading() {
    // First guess: NAME a, REGEX "/'/", NAME b, then `'` cannot close a
    // STRING: LEX_ERROR. Re-read as division: SLASH, STRING "'/ b '".
    let tokens = parse_token_grammar(
        "NAME = /[a-z]+/\nREGEX = /\\/[^\\/\\n]+\\//\nSLASH = /\\//\nSTRING = /'[^'\\n]*'/\nskip:\n  WS = /[ ]+/\ngroup div:\n  SLASH = /\\//\n",
    )
    .unwrap();
    let ast = lazy_with("a /'/ b '", &tokens, &format!("{DIV}program = NAME SLASH STRING ;")).parse().unwrap();
    assert_eq!(leaves(&ast)[..2], ["NAME:a", "SLASH:/"]);
    assert_eq!(kind(&collect_tokens(&ast, None)[2]), "STRING");
}

#[test]
fn never_re_reads_a_token_the_angle_bracket_splitter_rewrote() {
    // `>>` is split for the first GREATER_THAN; the remainder `>` sits at
    // the same index. Re-lexing there would start from before the whole
    // `>>` and read the consumed `>` a second time.
    let tokens = parse_token_grammar(
        "NAME = /[a-z]+/\nRIGHT_SHIFT = \">>\"\nGREATER_THAN = \">\"\nX = \"!\"\nskip:\n  WS = /[ ]+/\ngroup m:\n  X = \">\"\n",
    )
    .unwrap();
    let text = "relex:\n  X from GREATER_THAN | RIGHT_SHIFT in mode m\nprogram = NAME GREATER_THAN X { GREATER_THAN } ;";
    assert!(lazy_with("a >>", &tokens, text).parse().is_err());
    // Control: without the split, the rule applies.
    let ast = lazy_with("a > >", &tokens, "relex:\n  X from GREATER_THAN in mode m\nprogram = NAME GREATER_THAN X ;").parse();
    assert_eq!(leaves(&ast.unwrap()), ["NAME:a", "GREATER_THAN:>", "X:>"]);
}

// ---------------------------------------------------------------------------
// Caps and cost
// ---------------------------------------------------------------------------

fn alternatives(n: usize) -> String {
    let names: Vec<String> = (0..n).map(|i| format!("r{i}")).collect();
    format!(
        "{DIV}program = {} | REGEX ;\n{}",
        names.join(" | "),
        names.iter().map(|n| format!("{n} = SLASH NUMBER ;\n")).collect::<String>()
    )
}

#[test]
fn fails_closed_once_attempts_exceed_the_cap() {
    // One relexable token gives a cap of 4 x 1 + 64 = 68.
    assert_eq!(RELEX_CAP_FACTOR + RELEX_CAP_BASE, 68);
    let error = parse_lazily("/b/", &alternatives(80)).unwrap_err();
    assert_eq!(error.message, format!("{RELEX_LIMIT_MESSAGE} (68 attempts)"));
    // Negative control: 60 alternatives stay under the cap and parse.
    assert_eq!(leaves(&parse_lazily("/b/", &alternatives(60)).unwrap()), ["REGEX:/b/"]);
}

fn timed<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let out = f();
    (out, start.elapsed())
}

#[test]
fn stays_linear_with_one_correction_per_statement() {
    // Each `/ b /` is first lexed as REGEX and corrected, so n statements
    // make n re-reads. Linear: 8x the input costs about 8x. Quadratic: 64x.
    //
    // Two checks. The charged work is deterministic and must grow exactly
    // like the input. Wall-clock time also catches costs the meter does
    // not see (the packrat cache's index, the lexer's scans), but a shared
    // CI runner is noisy: a loaded macOS runner once measured 12.5x for a
    // 4x input that is 4.1x on a quiet machine. So the timed sizes are 8x
    // apart and the bound, 24x, sits 3x above linear and well under 64x.
    let run = |n: usize| {
        let source = "a / b / c;\n".repeat(n);
        let mut parser = lazy_with(&source, &tokens(), &format!("{DIV}{RULES}"));
        let (ast, time) = timed(|| parser.parse().unwrap());
        assert_eq!(collect_tokens(&ast, Some("SLASH")).len(), 2 * n);
        (parser.relex_stats(), time)
    };
    run(100);
    let (small_stats, _) = run(500);
    let (large_stats, _) = run(4000);
    eprintln!("linear work: 500 statements {small_stats:?}, 4000 statements {large_stats:?}");
    assert_eq!(small_stats.attempts * 8, large_stats.attempts, "{small_stats:?} -> {large_stats:?}");
    assert!(large_stats.work <= small_stats.work * 9, "{small_stats:?} -> {large_stats:?}");
    let best = |n| (0..3).map(|_| run(n).1).min().unwrap();
    let (small, large) = (best(500), best(4000));
    eprintln!("linear time: 500 statements {small:?}, 4000 statements {large:?}");
    assert!(large < small.max(Duration::from_millis(5)) * 24, "{small:?} -> {large:?}");
}

#[test]
fn charges_undo_and_the_re_lexing_after_it_against_the_budget() {
    // Descending stacks one accepted re-read per level (QA read as QB);
    // unwinding undoes them one by one, and at each level the fallback
    // reads the whole tail again. Work is levels x tail.
    let tokens = parse_token_grammar("QA = /q/\nNAME = /[a-z]+/\nBANG = /!/\nskip:\n  WS = /[ ]+/\ngroup m:\n  QB = /q/\n").unwrap();
    let text = "relex:\n  QB from QA in mode m\nprogram = level ;\nlevel = QB level | alt ;\nalt = rest BANG ;\nrest = item { item } ;\nitem = NAME | QA ;";
    let ((), time) = timed(|| {
        let error = big_stack(move || {
            let source = format!("{}{}", "q ".repeat(200), "z ".repeat(5000));
            lazy_with(&source, &tokens, text).parse().unwrap_err()
        });
        assert!(error.message.starts_with(RELEX_BUDGET_MESSAGE), "{error}");
    });
    eprintln!("undo budget: {time:?}");
    // About 1.6 s in a debug build; the bound leaves over 20x headroom.
    assert!(time < Duration::from_secs(40), "{time:?}");
    // Negative control: a short tail stays inside the budget and fails for
    // want of a BANG.
    let tokens = parse_token_grammar("QA = /q/\nNAME = /[a-z]+/\nBANG = /!/\nskip:\n  WS = /[ ]+/\ngroup m:\n  QB = /q/\n").unwrap();
    let error = lazy_with(&format!("{}z z", "q ".repeat(5)), &tokens, text).parse().unwrap_err();
    assert!(error.message.starts_with("Expected"), "{error}");
}

#[test]
fn re_lexing_never_rescans_text_the_lexer_already_scanned() {
    // `QS` scans the whole run of `a`s looking for a closing quote, fails,
    // and `Q` then takes one character: a long scan behind a one-char
    // token, which the token source charges as one char. Every accepted or
    // undone re-read of an `x` re-lexes the `"` after it, so without the
    // lexer's scan cache the parse would cost attempts x the run's length
    // (quadratic) while the attempt cap and the budget both see almost
    // nothing. The cache scans each position once per mode.
    //
    // Three variants: plain, behind a `TEMPLATE_HEAD` (the template
    // override then names a group this grammar does not define), and
    // behind a `push` to an undeclared mode. Undefined names used to skip
    // the cache.
    let base = "X = /x/\nQS = /\"[a-z]*\"/\nQ = /\"/\nNAME = /[a-z]+/\nBANG = /!/\nskip:\n  WS = /[ ]+/\ngroup m:\n  Y = /x/\n";
    let variants = [
        ("plain", String::new(), "", ""),
        ("template", "TEMPLATE_HEAD = /t/\n".to_string(), "t ", "TEMPLATE_HEAD"),
        ("push", "K = /k/\n".to_string(), "k ", "K"),
    ];
    for (name, extra, prefix, lead) in variants {
        let mut grammar = format!("{extra}{base}");
        if name == "push" {
            grammar.push_str("transitions:\n  on K -> push zz\n");
        }
        let tokens = parse_token_grammar(&grammar).unwrap();
        let lead = if lead.is_empty() { String::new() } else { format!("{lead} ") };
        let text = format!(
            "relex:\n  Y from X in mode m\ns = {lead}& ( {{ X | Q | NAME | BANG }} ) e ;\ne = X e | Y e | BANG ;"
        );
        let attack = |k: usize, run: usize, tail: usize| {
            format!("{prefix}{}\"{}!{}", "x ".repeat(k), "a".repeat(run), " x".repeat(tail))
        };
        let (source, t, txt) = (attack(16, 100_000, 1_000), tokens.clone(), text.clone());
        assert!(source.len() > 100_000);
        let (error, time) = timed(|| big_stack(move || lazy_with(&source, &t, &txt).parse().unwrap_err()));
        eprintln!("rescan, {name}: {time:?}");
        assert!(error.message.starts_with(RELEX_LIMIT_MESSAGE), "{name}: {error}");
        // About 0.15 s in a debug build with the cache, so the bound leaves
        // over 30x headroom; without it, about 9 s (and 47 s in a release
        // build for 300 KB).
        assert!(time < Duration::from_secs(5), "{name}: {time:?}");
        // Negative control: two levels stay inside the cap and fail for want
        // of a BANG where the quote is.
        let error = lazy_with(&attack(2, 50, 1), &tokens, &text).parse().unwrap_err();
        assert!(error.message.starts_with("Expected"), "{name}: {error}");
    }
}

#[test]
fn charges_re_walking_memoized_results_after_an_undo() {
    // Each undone re-read drops the memo entries computed above it, and
    // `lv` then re-walks a long, already-lexed span once per alternative
    // per level. No token is lexed and no re-read attempted, so only
    // charging every parser step can stop it.
    let tokens = parse_token_grammar(
        "A = /a/\nB = /b/\nLP = /\\(/\nRP = /\\)/\nBANG = /!/\nskip:\n  WS = /[ ]+/\ngroup m:\n  Y = /b/\n",
    )
    .unwrap();
    // `{ aa }` re-walks memo hits; `{ A }` re-walks bare element matches.
    for walk in ["{ aa }", "{ A }"] {
        let text = format!(
            "relex:\n  Y from B in mode m\ntop = {{ B }} lv ;\nlv = LP lv RP BANG | LP lv RP | mm ;\nmm = {walk} Y ;\naa = A ;"
        );
        let attack = |k: usize, depth: usize, n: usize| {
            format!("{}{}{}b {}", "b ".repeat(k), "( ".repeat(depth), "a ".repeat(n), ") ".repeat(depth))
        };
        let (source, t, txt) = (attack(2000, 14, 2000), tokens.clone(), text.clone());
        let (error, time) = timed(|| big_stack(move || lazy_with(&source, &t, &txt).parse().unwrap_err()));
        eprintln!("re-walk budget, {walk}: {time:?}");
        assert!(error.message.starts_with(RELEX_BUDGET_MESSAGE), "{error}");
        // About 0.5 s in a debug build; the bound leaves 30x headroom.
        assert!(time < Duration::from_secs(15), "{time:?}");
        // Negative control: shallow nesting is ordinary work and parses.
        let ast = lazy_with(&attack(3, 2, 5), &tokens, &text).parse().unwrap();
        assert_eq!(collect_tokens(&ast, Some("Y")).len(), 1);
    }
}

#[test]
fn leaves_real_code_far_inside_the_budget() {
    // ES2025 corpus files that parse lazily, repeated, after a
    // misprediction (`)` then a regex) so the whole parse is charged.
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../grammars/ecmascript");
    let tokens = parse_token_grammar(&std::fs::read_to_string(format!("{dir}/es2025.tokens")).unwrap()).unwrap();
    let text = format!(
        "relex:\n  REGEX from SLASH | SLASH_EQUALS in mode default\n  SLASH from REGEX in mode div\n{}",
        std::fs::read_to_string(format!("{dir}/es2025.grammar")).unwrap()
    );
    let (g, relex) = grammar(&text);
    let rules = g.rules.len();
    let stats = big_stack(move || {
        let mut files: Vec<_> = std::fs::read_dir(format!("{dir}/corpus/es-number-log"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "js"))
            .collect();
        files.sort();
        let lex = |s: &str| GrammarLexer::new_owned(s.to_string(), &tokens);
        let mut program = String::new();
        for file in files {
            let source = std::fs::read_to_string(file).unwrap();
            if GrammarParser::with_lexer(lex(&source), g.clone(), &relex).parse().is_ok() {
                program += &source;
                program.push('\n');
            }
        }
        assert!(program.len() > 500, "{program}");
        let source = format!("if (x) /re/.test(s);\n{}", program.repeat(20));
        let mut parser = GrammarParser::with_lexer(lex(&source), g, &relex);
        parser.parse().unwrap();
        (parser.relex_stats(), GrammarLexer::new(&source, &tokens).tokenize().unwrap().len())
    });
    let ((stats, token_count), rules) = (stats, rules as u64);
    let per_rule_token = stats.work as f64 / (rules * token_count as u64) as f64;
    eprintln!("calibration: {stats:?}, {token_count} tokens, {rules} rules, {per_rule_token:.3} x rules x tokens");
    assert!(stats.attempts > 0);
    assert!(per_rule_token < (RELEX_WORK_FACTOR / 4) as f64);
    assert!(stats.work < stats.budget / 4);
}
