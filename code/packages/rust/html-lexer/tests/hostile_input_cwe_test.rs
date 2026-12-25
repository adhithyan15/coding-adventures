//! Hostile inputs, grouped by the weakness class (CWE) each one emulates.
//!
//! The lexer reads bytes an attacker chose. What it owes its caller, whatever
//! those bytes are:
//!
//! - it returns; it never panics, recurses or loops;
//! - its cost grows with the input, not with the square of it;
//! - text that the specification keeps inert never becomes a tag;
//! - the same input gives the same output however it is split into chunks.
//!
//! Lone surrogates cannot reach the lexer through `push(&str)`: Rust strings
//! are valid UTF-8. The surrogate cases here are therefore the ones that *can*
//! be expressed: numeric character references and lossy decoding.

use std::thread;
use std::time::{Duration, Instant};

use coding_adventures_html_lexer::{
    apply_html_lex_context, create_html_lexer, create_html_lexer_with_context, lex_html,
    lex_html_fragment, DoctypeSeed, HtmlLexContext, HtmlTokenizerState, StartTagSeed, Token,
    TokenizerError, HTML_TOKENIZER_STATES,
};

/// Generous on purpose: this catches super-linear blow-ups, not slow machines.
const BUDGET: Duration = Duration::from_secs(60);

type Outcome = (Vec<String>, Vec<String>);

/// Lex `chunks` in order, returning tokens and diagnostics with positions.
fn run_chunks(context: &HtmlLexContext, chunks: &[&str]) -> Outcome {
    let mut lexer = create_html_lexer_with_context(context).unwrap();
    for chunk in chunks {
        lexer.push(chunk).unwrap();
    }
    lexer.finish().unwrap();
    let tokens = lexer
        .drain_positioned_tokens()
        .iter()
        .map(|t| format!("{t:?}"))
        .collect();
    let diagnostics = lexer
        .diagnostics()
        .iter()
        .map(|d| format!("{d:?}"))
        .collect();
    (tokens, diagnostics)
}

fn timed(source: &str) -> Vec<Token> {
    let started = Instant::now();
    let tokens = lex_html(source).unwrap();
    assert!(started.elapsed() < BUDGET, "{:?}", started.elapsed());
    tokens
}

fn has_tag(tokens: &[Token], wanted: &str) -> bool {
    tokens
        .iter()
        .any(|t| matches!(t, Token::StartTag { name, .. } if name == wanted))
}

/// Characters that steer the state machine, plus some that should not.
const ALPHABET: [&str; 24] = [
    "<",
    ">",
    "/",
    "!",
    "?",
    "-",
    "=",
    "\"",
    "'",
    "&",
    "#",
    ";",
    "x",
    "D",
    "[",
    "]",
    " ",
    "\r",
    "\n",
    "\0",
    "\u{c}",
    "é",
    "\u{1f600}",
    "\u{fffe}",
];

#[test]
fn cwe_20_every_byte_of_the_basic_plane_start_is_accepted_and_ends_once() {
    let source: String = (0u32..0x3000).filter_map(char::from_u32).collect();
    let tokens = timed(&source);
    assert_eq!(tokens.iter().filter(|t| **t == Token::Eof).count(), 1);
    assert_eq!(tokens.last(), Some(&Token::Eof));
}

#[test]
fn cwe_20_input_after_finish_is_refused() {
    let mut lexer = create_html_lexer().unwrap();
    lexer.finish().unwrap();
    assert_eq!(lexer.push("<p>"), Err(TokenizerError::AlreadyFinished));
    lexer.finish().unwrap();
    assert_eq!(lexer.drain_tokens(), vec![Token::Eof]);
}

#[test]
fn cwe_79_inert_text_does_not_become_an_element() {
    // Each of these is text, a comment or an attribute value to a browser.
    let data = [
        "<!-- <img> -->",
        "<a title=\"<img>\">",
        "<a title='<img>'>",
        "&#60;img&#62;",
        "&lt;img&gt;",
        "</ <img>",
        "<?x <img?>",
        "<![CDATA[<img>]]>",
        "<!x <img>",
    ];
    for source in data {
        assert!(!has_tag(&lex_html(source).unwrap(), "img"), "{source:?}");
    }
    let text_mode = [
        ("style", "</ /style><img>"),
        ("style", "</styled><img>"),
        ("style", "</style a=\"><img>\">"),
        ("title", "</title a='><img>'>"),
        ("textarea", "&lt;/textarea><img>"),
        ("script", "<!--<script></script><img>--></script>"),
        ("plaintext", "</plaintext><img>"),
    ];
    for (element, source) in text_mode {
        let context = HtmlLexContext::for_element_text(element).unwrap();
        let tokens = lex_html_fragment(source, &context).unwrap();
        assert!(!has_tag(&tokens, "img"), "{element} {source:?} {tokens:?}");
    }
}

#[test]
fn cwe_79_and_the_oracle_sees_an_element_that_is_there() {
    // Negative control for the assertions above.
    assert!(has_tag(&lex_html("<!-- --><img>").unwrap(), "img"));
    let context = HtmlLexContext::for_element_text("style").unwrap();
    assert!(has_tag(
        &lex_html_fragment("</style><img>", &context).unwrap(),
        "img"
    ));
}

#[test]
fn cwe_116_references_are_decoded_exactly_once() {
    assert_eq!(
        lex_html("&amp;lt;&#38;amp;&ampamp;").unwrap()[0],
        Token::Text("&lt;&amp;&amp;".into())
    );
    let tokens = lex_html("<a b='&quot;&apos;&amp;#60;' c=\"&#34;>\">").unwrap();
    let Token::StartTag { attributes, .. } = &tokens[0] else {
        panic!("{tokens:?}")
    };
    assert_eq!(attributes[0].value, "\"'&#60;");
    assert_eq!(attributes[1].value, "\">");
}

#[test]
fn cwe_176_surrogate_references_never_join_into_a_character() {
    // A UTF-16 decoder would read this pair as U+1F600; HTML must not.
    for source in [
        "&#xD83D;&#xDE00;",
        "&#55357;&#56832;",
        "&#xD800;&#xD800;",
        "&#xDFFF;&#xDBFF;",
    ] {
        assert_eq!(
            lex_html(source).unwrap()[0],
            Token::Text("\u{fffd}\u{fffd}".into()),
            "{source}"
        );
    }
    // Bytes holding an encoded surrogate are not a `&str`; lossy decoding
    // turns them into U+FFFD, which lexes as ordinary text.
    let bytes = b"a\xed\xa0\x80<p>".to_vec();
    assert!(std::str::from_utf8(&bytes).is_err());
    assert!(has_tag(
        &lex_html(&String::from_utf8_lossy(&bytes)).unwrap(),
        "p"
    ));
}

#[test]
fn cwe_176_positions_count_bytes_and_scalars_separately() {
    let mut lexer = create_html_lexer().unwrap();
    lexer.push("é\u{1f600}\r\n<").unwrap();
    lexer.finish().unwrap();
    let position = lexer.diagnostics()[0].position;
    assert_eq!(
        (
            position.byte_offset,
            position.char_offset,
            position.line,
            position.column
        ),
        (9, 5, 2, 2)
    );
}

#[test]
fn cwe_190_numeric_references_do_not_wrap() {
    // Each value is 'A' (0x41) modulo 2^32 or 2^64, or simply too big.
    for source in [
        "&#4294967361;",
        "&#x100000041;",
        "&#18446744073709551681;",
        "&#x10000000000000041;",
        "&#x110000;",
    ] {
        assert_eq!(
            lex_html(source).unwrap()[0],
            Token::Text("\u{fffd}".into()),
            "{source}"
        );
    }
    let long = format!("&#{}65;", "0".repeat(100_000));
    assert_eq!(timed(&long)[0], Token::Text("A".into()));
}

#[test]
fn cwe_400_many_small_tokens_and_errors_cost_linear_work() {
    let source = "<a></a>\0&".repeat(10_000);
    let tokens = timed(&source);
    assert_eq!(tokens.len(), 30_001);
}

#[test]
fn cwe_674_deep_nesting_does_not_use_the_call_stack() {
    // The lexer is built here, on the roomy test thread: constructing the
    // generated definition has a large (but input-independent) stack frame.
    // Only the lexing of hostile input runs on the small stack.
    let mut lexer = create_html_lexer().unwrap();
    let source = "<div>".repeat(40_000) + &"<!--".repeat(10_000);
    let handle = thread::Builder::new()
        .stack_size(96 * 1024)
        .spawn(move || {
            lexer.push(&source).unwrap();
            lexer.finish().unwrap();
            lexer.drain_tokens().len()
        })
        .unwrap();
    assert_eq!(handle.join().unwrap(), 40_002);
}

#[test]
fn cwe_770_huge_names_values_comments_and_references() {
    let big = "a".repeat(200_000);
    let tag = timed(&format!("<{big} {big}=\"{big}\">"));
    let Token::StartTag {
        name, attributes, ..
    } = &tag[0]
    else {
        panic!("start tag")
    };
    assert_eq!(
        (
            name.len(),
            attributes[0].name.len(),
            attributes[0].value.len()
        ),
        (200_000, 200_000, 200_000)
    );
    assert_eq!(
        timed(&format!("<!--{big}-->"))[0],
        Token::Comment(big.clone())
    );
    assert_eq!(
        timed(&format!("&{big};"))[0],
        Token::Text(format!("&{big};"))
    );
    let doctype = timed(&format!("<!DOCTYPE {big} PUBLIC \"{big}\" \"{big}\">"));
    assert!(matches!(doctype[0], Token::Doctype { .. }));
}

#[test]
fn cwe_787_hostile_seeds_in_every_state_do_not_panic() {
    // The continuation API takes arbitrary strings. A multi-byte character in a
    // buffer that the runtime slices would panic on a bad boundary. A missing
    // token is allowed to be an error; it is not allowed to be a panic.
    let seeds = ["", "&", "&é", "&#é", "&#x\u{1f600}", "&amp\u{e9}", "é</"];
    // Building the machine dominates the cost, so one lexer is reset and reused.
    let mut lexer = create_html_lexer().unwrap();
    let mut runs = 0;
    for state in HTML_TOKENIZER_STATES {
        for seed in seeds {
            let mut contexts = vec![HtmlLexContext::new(state).with_temporary_buffer(seed)];
            contexts.push(
                contexts[0]
                    .clone()
                    .with_return_state(HtmlTokenizerState::Data)
                    .with_last_start_tag(seed)
                    .with_current_end_tag(seed),
            );
            contexts.push(contexts[0].clone().with_current_comment(seed));
            contexts.push(
                contexts[0]
                    .clone()
                    .with_current_start_tag(StartTagSeed::new(seed)),
            );
            contexts.push(
                contexts[0]
                    .clone()
                    .with_current_doctype(DoctypeSeed::with_name(seed)),
            );
            for context in contexts {
                for input in ["", ";", "é", ">x", "/", " ", "=é;"] {
                    // Errors are fine here; reaching the end is the assertion.
                    lexer.reset();
                    let _ = apply_html_lex_context(&mut lexer, &context)
                        .and_then(|()| lexer.push(input))
                        .and_then(|()| lexer.finish());
                    runs += 1;
                }
            }
        }
    }
    assert!(runs > 20_000);
}

#[test]
fn cwe_835_every_state_consumes_or_stops_on_every_steering_character() {
    let mut lexer = create_html_lexer().unwrap();
    let mut lexed = 0;
    for state in HTML_TOKENIZER_STATES {
        if state.requires_doctype_seed()
            || state.requires_comment_seed()
            || state.requires_start_tag_seed()
            || state.requires_end_tag_seed()
            || state.requires_character_reference_seed()
        {
            continue;
        }
        let mut context = HtmlLexContext::new(state);
        context.last_start_tag = Some("x".into());
        for first in ALPHABET {
            for second in ALPHABET {
                let source = format!("{first}{second}");
                lexer.reset();
                apply_html_lex_context(&mut lexer, &context).unwrap();
                let result = lexer.push(&source).and_then(|()| lexer.finish());
                assert!(
                    !matches!(result, Err(TokenizerError::StepLimitExceeded { .. })),
                    "{state:?} {source:?} {result:?}"
                );
                lexed += 1;
            }
        }
    }
    assert!(lexed > 5_000, "{lexed}");
}

#[test]
fn cwe_835_the_step_limit_turns_a_loop_into_an_error() {
    // With a budget of one step, any reconsume looks like a loop.
    let mut lexer = create_html_lexer().unwrap().with_max_steps_per_input(1);
    assert!(matches!(
        lexer.push("& "),
        Err(TokenizerError::StepLimitExceeded { limit: 1, .. })
    ));
}

#[test]
fn cwe_1050_repeated_openers_cost_linear_time() {
    for unit in ["&", "<", "</", "<!", "<!--", "&#", "&amp", "--!", "]]"] {
        let source = unit.repeat(10_000);
        timed(&source);
    }
}

#[test]
fn chunk_boundaries_never_change_tokens_diagnostics_or_positions() {
    let data = "<!DOCTYPE html PUBLIC 'p'><a b=\"&copy;x\" b=2 c=&notin>é\r\n\u{1f600}\
                <!--x--!><?pi y?>\r</a >&#x80;&#xD800;\0<![CDATA[z]]></";
    let script = "<!--<script>a</script>-->\r\n</script\t>";
    for (context, source) in [
        (HtmlLexContext::data(), data),
        (HtmlLexContext::for_element_text("script").unwrap(), script),
    ] {
        let whole = run_chunks(&context, &[source]);
        for (at, _) in source.char_indices() {
            let split = run_chunks(&context, &[&source[..at], &source[at..]]);
            assert_eq!(split, whole, "split at byte {at}");
        }
        let singles: Vec<&str> = source
            .char_indices()
            .map(|(at, ch)| &source[at..at + ch.len_utf8()])
            .collect();
        assert_eq!(
            run_chunks(&context, &singles),
            whole,
            "one scalar at a time"
        );
    }
}
