//! F12 phase 1: resumable, one-token-at-a-time lexing.
//!
//! `GrammarLexer::next_token_in_mode`, `snapshot` and `restore` let a parser
//! pull tokens one at a time and, when the grammar needs a different reading
//! of the same text, rewind and lex one token in another mode.
//!
//! The properties under test, in order:
//!
//! 1. Equivalence. Pulling `next_token_in_mode(None)` until EOF yields
//!    exactly `tokenize()`'s tokens, every field (flags included), for plain
//!    grammars, skip patterns, keywords, F10 modes and real ES2025 templates.
//! 2. Determinism. `restore(&s)` and lexing again gives the same tokens,
//!    however far the lexer has moved since: the snapshot carries the
//!    template depths, bracket depths and pending F11 gap flags.
//! 3. Containment. A mode override applies to one token only.
//! 4. Deferred errors. Text that matches nothing becomes a `LEX_ERROR`
//!    token (one `char`, or a whole reserved word) instead of an error, and
//!    the stream ends there (EOF until a restore), which keeps lexing linear.
//!    A refusal is an error and leaves the lexer where it was.
//! 5. Refusal. Whole-stream features, foreign snapshots, unknown modes and
//!    mixing with `tokenize()` are errors, never a silently different lexing.

use std::cell::Cell;
use std::rc::Rc;

use grammar_tools::token_grammar::{parse_token_grammar, TokenGrammar};
use lexer::grammar_lexer::{
    GrammarLexer, LexerContext, LexerSnapshot, FOREIGN_SNAPSHOT_MESSAGE,
    INCREMENTAL_AFTER_TOKENIZE_MESSAGE, INCREMENTAL_UNSUPPORTED_MESSAGE, LEX_ERROR,
    TOKENIZE_AFTER_INCREMENTAL_MESSAGE, UNKNOWN_MODE_MESSAGE,
};
use lexer::lexical::{LexicalError, LexicalLimits};
use lexer::token::{
    LexerError, Token, TokenType, TOKEN_PRECEDED_BY_NEWLINE, TOKEN_PRECEDED_BY_SPACE,
};

const S: u32 = TOKEN_PRECEDED_BY_SPACE;
const N: u32 = TOKEN_PRECEDED_BY_NEWLINE;

const ES2025: &str = include_str!("../../../../grammars/ecmascript/es2025.tokens");
const TS58: &str = include_str!("../../../../grammars/typescript/ts5.8.tokens");

fn grammar(src: &str) -> TokenGrammar {
    parse_token_grammar(src).unwrap()
}

/// Pull tokens until EOF (inclusive).
fn pull_all(lexer: &mut GrammarLexer) -> Vec<Token> {
    let mut out = Vec::new();
    loop {
        let token = lexer.next_token_in_mode(None).unwrap();
        let eof = token.type_ == TokenType::Eof;
        out.push(token);
        if eof {
            return out;
        }
    }
}

/// The name a parser matches on: `type_name` when present, else the enum.
fn kind(t: &Token) -> String {
    t.type_name
        .clone()
        .unwrap_or_else(|| format!("{:?}", t.type_).to_uppercase())
}

fn kinds(tokens: &[Token]) -> Vec<String> {
    tokens.iter().map(kind).collect()
}

/// The classic ambiguity: is `/` a regular expression or a division? The
/// default mode guesses REGEX; the flat `div` mode reads SLASH. With
/// transitions, a NAME switches to `div` and an EQUALS switches back.
fn slash_grammar(with_transitions: bool) -> TokenGrammar {
    let mut src = String::from(
        "NAME = /[A-Za-z_][A-Za-z0-9_]*/\n\
         NUMBER = /[0-9]+/\n\
         REGEX = /\\/[^\\/\\n]+\\//\n\
         SLASH = /\\//\n\
         EQUALS = /=/\n\
         skip:\n  WS = /[ \\t]+/\n\
         group div:\n  SLASH = /\\//\n",
    );
    if with_transitions {
        src.push_str("transitions:\n  on NAME -> set-mode div\n  on EQUALS -> set-mode default\n");
    }
    grammar(&src)
}

/// No skip patterns: the built-in whitespace rule and built-in NEWLINE.
fn plain_grammar() -> TokenGrammar {
    grammar("NAME = /[a-z]+/\nNUMBER = /[0-9]+/\nPLUS = \"+\"\n")
}

/// Skip patterns with comments, keywords, aliases, context keywords and
/// string escapes.
fn skip_grammar() -> TokenGrammar {
    grammar(
        "NAME = /[a-zA-Z_][a-zA-Z0-9_]*/\n\
         NUMBER = /[0-9]+/\n\
         STRING_DQ = /\"([^\"\\\\]|\\\\.)*\"/ -> STRING\n\
         EQUALS = \"=\"\n\
         LPAREN = \"(\"\n\
         RPAREN = \")\"\n\
         keywords:\n  if\n  return\n\
         context_keywords:\n  async\n\
         skip:\n  WS = /[ \\t]+/\n  COMMENT = /#[^\\n]*/\n  NL = /\\n/\n",
    )
}

// ---------------------------------------------------------------------------
// 1. Equivalence with tokenize()
// ---------------------------------------------------------------------------

#[test]
fn pulling_until_eof_reproduces_tokenize() {
    let es2025 = grammar(ES2025);
    let ts58 = grammar(TS58);
    let cases: Vec<(&str, TokenGrammar, Vec<&str>)> = vec![
        (
            "plain",
            plain_grammar(),
            vec!["", "a \t b\r\nc + 12\n", "\n\nx\n"],
        ),
        (
            "skip",
            skip_grammar(),
            vec!["if x = \"a\\nb\" # note\n  return (async)", "async(1)\n"],
        ),
        (
            "slash toy",
            slash_grammar(true),
            vec!["a / b / c", "x = /b/ / 2", "= /b/"],
        ),
        (
            "es2025 (F10 modes, templates)",
            es2025,
            vec![
                "const r = a / b / c;",
                "x = /ab+c/g.test(s);",
                "const t = `a${b}c` / 2;\nreturn t;",
                "let u = `a${f(x)}b${ {k: 1}.k }c` / d;",
                "`outer ${ `inner ${ g(y) } x` } y`.length / 2",
                "if (x) /re/.exec(y); else z = w / 3; // done\n/* c */ q",
            ],
        ),
        // ts5.8 has no F10 modes yet (F12 T3), so no template substitutions.
        (
            "ts5.8",
            ts58,
            vec!["let x: number = a / b;\nconst s = `plain`; // c\n"],
        ),
    ];
    for (name, g, sources) in cases {
        for source in sources {
            let whole = GrammarLexer::new(source, &g).tokenize().unwrap();
            let pulled = pull_all(&mut GrammarLexer::new(source, &g));
            assert_eq!(pulled, whole, "{name}: {source:?}");
        }
    }
}

#[test]
fn keeps_returning_eof_after_the_end() {
    let g = slash_grammar(false);
    let mut lexer = GrammarLexer::new("a ", &g);
    assert_eq!(kind(&lexer.next_token_in_mode(None).unwrap()), "NAME");
    for _ in 0..3 {
        let eof = lexer.next_token_in_mode(None).unwrap();
        assert_eq!((eof.type_, eof.line, eof.column), (TokenType::Eof, 1, 3));
    }
    let mut empty = GrammarLexer::new("", &g);
    assert_eq!(
        empty.next_token_in_mode(None).unwrap().type_,
        TokenType::Eof
    );
    assert_eq!(
        empty.next_token_in_mode(None).unwrap().type_,
        TokenType::Eof
    );
}

// ---------------------------------------------------------------------------
// 2. snapshot() and restore()
// ---------------------------------------------------------------------------

/// Lex to EOF recording a snapshot before every token, then rewind to each
/// snapshot, from the last back to the first, and check the continuation.
fn assert_rewinds_everywhere(g: &TokenGrammar, source: &str) -> Vec<Token> {
    let mut lexer = GrammarLexer::new(source, g);
    let mut snaps: Vec<LexerSnapshot> = Vec::new();
    let mut first = Vec::new();
    loop {
        snaps.push(lexer.snapshot().unwrap());
        let token = lexer.next_token_in_mode(None).unwrap();
        let eof = token.type_ == TokenType::Eof;
        first.push(token);
        if eof {
            break;
        }
    }
    for (i, snap) in snaps.iter().enumerate().rev() {
        lexer.restore(snap).unwrap();
        assert_eq!(
            pull_all(&mut lexer),
            first[i..],
            "{source:?} from token {i}"
        );
    }
    first
}

#[test]
fn restoring_any_snapshot_reproduces_the_rest_of_the_stream() {
    let g = grammar(ES2025);
    let first = assert_rewinds_everywhere(&g, "const t = `a${b}c` / 2; x = /re/g;");
    let kinds = kinds(&first);
    assert!(!kinds.contains(&LEX_ERROR.to_string()));
    assert!(kinds.contains(&"TEMPLATE_TAIL".to_string()));
    assert!(kinds.contains(&"REGEX".to_string()));
}

#[test]
fn a_snapshot_inside_a_template_substitution_keeps_its_depths() {
    // `f(x)` ends in RPAREN, which sets mode `div`, so only the template
    // depth stack knows the next `}` closes the substitution. Inside
    // `{k: 1}` the brace depth says the `}` is the object's, not the
    // template's. Both must come back with the snapshot.
    let g = grammar(ES2025);
    let source = "u = `a${f(x)}b${ {k: 1}.k }c` / d;";
    let first = assert_rewinds_everywhere(&g, source);
    let tails: Vec<&str> = first
        .iter()
        .filter(|t| matches!(kind(t).as_str(), "TEMPLATE_MIDDLE" | "TEMPLATE_TAIL"))
        .map(|t| t.value.as_str())
        .collect();
    assert_eq!(tails, ["}b${", "}c`"]);
    assert_eq!(kind(&first[first.len() - 4]), "SLASH");
}

#[test]
fn a_snapshot_carries_the_pending_gap_flags() {
    // After the built-in NEWLINE the gap (space + newline) is still pending:
    // it belongs to `b`, the next token. A restore must bring it back.
    let g = plain_grammar();
    let mut lexer = GrammarLexer::new("a\nb", &g);
    lexer.next_token_in_mode(None).unwrap();
    assert_eq!(
        lexer.next_token_in_mode(None).unwrap().type_,
        TokenType::Newline
    );
    let s = lexer.snapshot().unwrap();
    let b1 = lexer.next_token_in_mode(None).unwrap();
    assert_eq!(b1.flags, Some(S | N));
    lexer.restore(&s).unwrap();
    assert_eq!(lexer.next_token_in_mode(None).unwrap(), b1);
}

#[test]
fn a_cloned_snapshot_restores_like_the_original() {
    let g = slash_grammar(true);
    let mut lexer = GrammarLexer::new("a / b", &g);
    lexer.next_token_in_mode(None).unwrap(); // NAME a -> set-mode div
    let after_name = lexer.snapshot().unwrap().clone();
    assert_eq!(kind(&lexer.next_token_in_mode(None).unwrap()), "SLASH");
    lexer.restore(&after_name).unwrap();
    // The active mode (`div`) came back with it.
    assert_eq!(kind(&lexer.next_token_in_mode(None).unwrap()), "SLASH");
}

#[test]
fn another_lexers_snapshot_is_refused() {
    let g = slash_grammar(false);
    let mut lexer = GrammarLexer::new(" abc", &g);
    let own = lexer.snapshot().unwrap();
    let mut other = GrammarLexer::new(" abc", &g);
    let foreign = other.snapshot().unwrap();
    let err = lexer.restore(&foreign).unwrap_err();
    assert_eq!(err.message, FOREIGN_SNAPSHOT_MESSAGE);
    // The genuine one still works, and the refusal changed nothing.
    lexer.next_token_in_mode(None).unwrap();
    lexer.restore(&own).unwrap();
    let abc = lexer.next_token_in_mode(None).unwrap();
    assert_eq!(
        (kind(&abc).as_str(), abc.value.as_str(), abc.column),
        ("NAME", "abc", 2)
    );
}

// ---------------------------------------------------------------------------
// 3. next_token_in_mode(Some(mode)) overrides one token
// ---------------------------------------------------------------------------

#[test]
fn lexes_slash_as_division_only_when_asked() {
    let g = slash_grammar(false);
    // Without a NAME transition the default guess is REGEX for `/ b /`.
    let guess = pull_all(&mut GrammarLexer::new("a / b / c / d", &g));
    assert_eq!(
        kinds(&guess),
        ["NAME", "REGEX", "NAME", "SLASH", "NAME", "EOF"]
    );

    let mut lexer = GrammarLexer::new("a / b / c / d", &g);
    assert_eq!(kind(&lexer.next_token_in_mode(None).unwrap()), "NAME");
    let s = lexer.snapshot().unwrap();
    assert_eq!(kind(&lexer.next_token_in_mode(None).unwrap()), "REGEX");
    lexer.restore(&s).unwrap();
    let slash = lexer.next_token_in_mode(Some("div")).unwrap();
    assert_eq!(
        (kind(&slash).as_str(), slash.value.as_str()),
        ("SLASH", "/")
    );
    // The override did not leak: the next `/` is the default guess again.
    let rest = pull_all(&mut lexer);
    assert_eq!(kinds(&rest), ["NAME", "REGEX", "NAME", "EOF"]);
    assert_eq!(rest[1].value, "/ c /");
}

#[test]
fn transitions_run_after_an_overridden_token() {
    let g = slash_grammar(true);
    let mut lexer = GrammarLexer::new("= /x/ = y / z", &g);
    assert_eq!(kind(&lexer.next_token_in_mode(None).unwrap()), "EQUALS");
    // Force the default-mode reading; the EQUALS that follows then sets mode
    // default and the NAME sets div, exactly as tokenize() would.
    assert_eq!(
        kind(&lexer.next_token_in_mode(Some("default")).unwrap()),
        "REGEX"
    );
    let rest: Vec<String> = (0..4)
        .map(|_| kind(&lexer.next_token_in_mode(None).unwrap()))
        .collect();
    assert_eq!(rest, ["EQUALS", "NAME", "SLASH", "NAME"]);
}

#[test]
fn an_explicit_mode_beats_the_template_override() {
    // At `}` the template override would pick `template` (TEMPLATE_TAIL);
    // an explicit `div` reads a plain RBRACE instead.
    let g = grammar(ES2025);
    let mut lexer = GrammarLexer::new("`a${b}c`", &g);
    lexer.next_token_in_mode(None).unwrap(); // TEMPLATE_HEAD
    lexer.next_token_in_mode(None).unwrap(); // NAME b
    let s = lexer.snapshot().unwrap();
    assert_eq!(
        kind(&lexer.next_token_in_mode(None).unwrap()),
        "TEMPLATE_TAIL"
    );
    lexer.restore(&s).unwrap();
    assert_eq!(
        kind(&lexer.next_token_in_mode(Some("div")).unwrap()),
        "RBRACE"
    );
}

#[test]
fn an_unknown_mode_is_refused() {
    let g = slash_grammar(false);
    let mut lexer = GrammarLexer::new("a", &g);
    let err = lexer.next_token_in_mode(Some("nope")).unwrap_err();
    assert_eq!(err.message, format!("{UNKNOWN_MODE_MESSAGE} \"nope\""));
    // Nothing was consumed.
    assert_eq!(lexer.next_token_in_mode(None).unwrap().value, "a");
}

// ---------------------------------------------------------------------------
// 4. Deferred errors
// ---------------------------------------------------------------------------

#[test]
fn an_unmatched_char_becomes_one_lex_error_token_and_ends_the_stream() {
    let g = slash_grammar(false);
    for (source, bad) in [("a é b", "é"), ("a 😀 b", "😀")] {
        let mut lexer = GrammarLexer::new(source, &g);
        let tokens: Vec<Token> = (0..3)
            .map(|_| lexer.next_token_in_mode(None).unwrap())
            .collect();
        let got: Vec<(String, &str, usize, Option<u32>)> = tokens
            .iter()
            .map(|t| (kind(t), t.value.as_str(), t.column, t.flags))
            .collect();
        // One whole char (not a byte), then EOF right after it: `b` is never
        // lexed.
        assert_eq!(
            got,
            [
                ("NAME".to_string(), "a", 1, None),
                (LEX_ERROR.to_string(), bad, 3, Some(S)),
                ("EOF".to_string(), "", 4, None),
            ],
            "{source:?}"
        );
        assert_eq!(tokens[1].type_, TokenType::Name);
        // EOF again, in any mode, at the same place.
        for mode in [None, Some("div"), None] {
            assert_eq!(lexer.next_token_in_mode(mode).unwrap(), tokens[2]);
        }
        // tokenize() still fails on the same text, at the same place.
        let err = GrammarLexer::new(source, &g).tokenize().unwrap_err();
        assert_eq!((err.line, err.column), (1, 3));
    }
}

#[test]
fn a_reserved_word_becomes_one_lex_error_token() {
    let g = grammar("NAME = /[a-z]+/\nskip:\n  WS = /[ ]+/\nreserved:\n  class\n");
    let tokens = pull_all(&mut GrammarLexer::new("class x", &g));
    // The whole word is one error token, so "lass" never reads as a NAME;
    // the stream ends right after it.
    let got: Vec<(String, &str, usize)> = tokens
        .iter()
        .map(|t| (kind(t), t.value.as_str(), t.column))
        .collect();
    assert_eq!(
        got,
        [
            (LEX_ERROR.to_string(), "class", 1),
            ("EOF".to_string(), "", 6)
        ]
    );
    let err = GrammarLexer::new("class", &g).tokenize().unwrap_err();
    assert!(
        err.message.contains("Reserved keyword 'class'"),
        "{}",
        err.message
    );
}

/// `/` is only a REGEX in the default mode and only SLASH in `div`, which
/// is exclusive (no transitions make it a flat mode): `a / b` read in the
/// default mode runs into a LEX_ERROR that the `div` reading avoids.
fn exclusive_div_grammar() -> TokenGrammar {
    grammar(
        "NAME = /[a-z]+/\nREGEX = /\\/[^\\/\\n]+\\//\nskip:\n  WS = /[ ]+/\n\
         group div:\n  SLASH = \"/\"\n  NAME = /[a-z]+/\n",
    )
}

#[test]
fn restoring_before_a_lex_error_lexes_on_normally() {
    let g = exclusive_div_grammar();
    let mut lexer = GrammarLexer::new("a / b", &g);
    assert_eq!(lexer.next_token_in_mode(None).unwrap().value, "a");
    let before = lexer.snapshot().unwrap();
    let bad = lexer.next_token_in_mode(None).unwrap();
    assert_eq!((kind(&bad).as_str(), bad.value.as_str()), (LEX_ERROR, "/"));
    let stopped = lexer.snapshot().unwrap();
    assert_eq!(
        lexer.next_token_in_mode(None).unwrap().type_,
        TokenType::Eof
    );

    // The earlier snapshot clears the stop; the right reading goes on.
    lexer.restore(&before).unwrap();
    assert_eq!(
        kind(&lexer.next_token_in_mode(Some("div")).unwrap()),
        "SLASH"
    );
    assert_eq!(kinds(&pull_all(&mut lexer)), ["NAME", "EOF"]);

    // A snapshot taken after the LEX_ERROR brings the stop back.
    lexer.restore(&stopped).unwrap();
    let eof = lexer.next_token_in_mode(Some("div")).unwrap();
    assert_eq!((eof.type_, eof.column), (TokenType::Eof, 4));
}

#[test]
fn an_unterminated_literal_does_not_make_lexing_quadratic() {
    // Every `'` starts a STRING that never closes (each quote is escaped),
    // so a failed STRING attempt scans to the end of the source. Lexing on
    // after the first LEX_ERROR would rescan for every char: 200 KB took
    // minutes. The stream ends at the LEX_ERROR instead.
    let g = grammar(ES2025);
    for unit in ["'\\", "`\\"] {
        let source = unit.repeat(100_000);
        assert!(source.len() >= 200_000);
        let started = std::time::Instant::now();
        let tokens = pull_all(&mut GrammarLexer::new(&source, &g));
        let elapsed = started.elapsed();
        eprintln!("{unit:?} x 100000: pulled to EOF in {elapsed:?}");
        assert_eq!(kinds(&tokens), [LEX_ERROR, "EOF"], "{unit:?}");
        assert!(
            elapsed < std::time::Duration::from_secs(1),
            "{unit:?}: {elapsed:?}"
        );
    }
}

#[test]
fn a_refuse_transition_is_never_deferred_and_never_skipped() {
    let g = grammar(
        "NAME = /[a-z]+/\nSLASH = \"/\"\nskip:\n  WS = /[ ]+/\n\
         group div:\n  DIV = \"/\"\n\
         transitions:\n  on SLASH -> refuse\n",
    );
    let whole = GrammarLexer::new("a / b", &g).tokenize().unwrap_err();
    let mut lexer = GrammarLexer::new("a / b", &g);
    lexer.next_token_in_mode(None).unwrap();
    // The refusal is reported, and asking again cannot step past it: the
    // lexer is back where it was before the call.
    for _ in 0..3 {
        assert_eq!(lexer.next_token_in_mode(None).unwrap_err(), whole);
    }
    // Another reading of the same text is still possible, from the same place.
    let div = lexer.next_token_in_mode(Some("div")).unwrap();
    assert_eq!(
        (kind(&div).as_str(), div.column, div.flags),
        ("DIV", 3, Some(S))
    );
    assert_eq!(kinds(&pull_all(&mut lexer)), ["NAME", "EOF"]);
}

// ---------------------------------------------------------------------------
// 5. Refusals and the pre-tokenize hooks
// ---------------------------------------------------------------------------

#[test]
fn whole_stream_configurations_are_refused() {
    let indented = grammar("mode: indentation\nNAME = /[a-z]+/\n");
    let layout = grammar("mode: layout\nNAME = /[a-z]+/\n");
    let plain = slash_grammar(false);
    let mut lexers = vec![
        GrammarLexer::new("x\n", &indented),
        GrammarLexer::new("x", &layout),
    ];
    let mut with_callback = GrammarLexer::new("x", &plain);
    with_callback.set_on_token(Some(Box::new(|_: &Token, _: &mut LexerContext| {})));
    lexers.push(with_callback);
    let mut with_post_hook = GrammarLexer::new("x", &plain);
    with_post_hook.add_post_tokenize(Box::new(|tokens| tokens));
    lexers.push(with_post_hook);
    for mut lexer in lexers {
        let refused = |r: Result<(), LexerError>| {
            assert_eq!(r.unwrap_err().message, INCREMENTAL_UNSUPPORTED_MESSAGE);
        };
        refused(lexer.next_token_in_mode(None).map(drop));
        refused(lexer.snapshot().map(drop));
    }
    // A callback registered after lexing started is refused as well.
    let mut late = GrammarLexer::new("x y", &plain);
    let s = late.snapshot().unwrap();
    late.set_on_token(Some(Box::new(|_: &Token, _: &mut LexerContext| {})));
    assert_eq!(
        late.restore(&s).unwrap_err().message,
        INCREMENTAL_UNSUPPORTED_MESSAGE
    );
}

#[test]
fn tokenize_and_the_incremental_api_exclude_each_other() {
    let g = slash_grammar(false);
    let mut after_tokenize = GrammarLexer::new("a b", &g);
    after_tokenize.tokenize().unwrap();
    for err in [
        after_tokenize
            .next_token_in_mode(None)
            .map(drop)
            .unwrap_err(),
        after_tokenize.snapshot().map(drop).unwrap_err(),
    ] {
        assert_eq!(err.message, INCREMENTAL_AFTER_TOKENIZE_MESSAGE);
    }

    let mut started = GrammarLexer::new("a b", &g);
    started.next_token_in_mode(None).unwrap();
    assert_eq!(
        started.tokenize().unwrap_err().message,
        TOKENIZE_AFTER_INCREMENTAL_MESSAGE
    );
    assert_eq!(
        started
            .tokenize_with_ranges(LexicalLimits::default())
            .unwrap_err(),
        LexicalError::Unsupported("lexer reuse")
    );
    // Neither refusal disturbed the incremental cursor.
    assert_eq!(started.next_token_in_mode(None).unwrap().value, "b");
}

#[test]
fn pre_tokenize_hooks_run_exactly_once() {
    let g = slash_grammar(false);
    let calls = Rc::new(Cell::new(0));
    let mut lexer = GrammarLexer::new("a", &g);
    let counter = Rc::clone(&calls);
    lexer.add_pre_tokenize(Box::new(move |s| {
        counter.set(counter.get() + 1);
        format!("{s} b")
    }));
    let s = lexer.snapshot().unwrap();
    assert_eq!(lexer.next_token_in_mode(None).unwrap().value, "a");
    lexer.restore(&s).unwrap();
    // A fixed number of calls, not "until EOF": a hook that ran again would
    // grow the source on every call and the stream would never end.
    let values: Vec<String> = (0..4)
        .map(|_| lexer.next_token_in_mode(None).unwrap().value)
        .collect();
    assert_eq!(values, ["a", "b", "", ""]);
    assert_eq!(calls.get(), 1);
}

// ---------------------------------------------------------------------------
// 6. offset() and new_owned() (F12 phase 2's token source needs both)
// ---------------------------------------------------------------------------

#[test]
fn offset_reports_the_chars_consumed_including_leading_trivia() {
    let g = grammar("NAME = /[a-z]+/\nskip:\n  WS = /[ \\n]+/\n  C = /#[^\\n]*/\n");
    let mut lexer = GrammarLexer::new("a  #c\u{e9}\nb", &g);
    assert_eq!(lexer.offset(), 0);
    let start = lexer.snapshot().unwrap();
    assert_eq!(lexer.next_token_in_mode(None).unwrap().value, "a");
    assert_eq!(lexer.offset(), 1);
    // The next token's leading trivia (spaces, a comment with a 2-byte
    // char, the newline) counts toward it, in chars rather than bytes.
    assert_eq!(lexer.next_token_in_mode(None).unwrap().value, "b");
    assert_eq!(lexer.offset(), 8);
    assert_eq!(lexer.next_token_in_mode(None).unwrap().type_, TokenType::Eof);
    assert_eq!(lexer.offset(), 8);
    lexer.restore(&start).unwrap();
    assert_eq!(lexer.offset(), 0);
}

#[test]
fn new_owned_lexes_exactly_like_new() {
    let g = grammar(ES2025);
    let source = "let x = `a${ {b: /c/} }d` / 2;";
    let borrowed = GrammarLexer::new(source, &g).tokenize().unwrap();
    let mut owned: GrammarLexer<'static> = GrammarLexer::new_owned(source.to_string(), &g);
    assert_eq!(pull_all(&mut owned), borrowed);
}
