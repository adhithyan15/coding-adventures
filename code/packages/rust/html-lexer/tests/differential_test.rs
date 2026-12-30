//! Old tokenizer against new, on the HTML lexer's machines.
//!
//! `reference/tokenizer_v0.rs` is the tokenizer runtime exactly as it was
//! before the dispatch-table rewrite (a byte-for-byte copy of
//! `state-machine-tokenizer/src/lib.rs` at commit bcfd994edda). It looks
//! transitions up by walking the machine's list and reads effect names as
//! strings. The rewrite must be indistinguishable from it: same tokens and
//! positions, same diagnostics, same errors, same final state and, when
//! tracing is asked for, the same trace.
//!
//! The two have separate (but identically shaped) types, so they are compared
//! through their `Debug` output.
//!
//! Each input is run through the new tokenizer twice. With tracing on it takes
//! one character at a time, like the old one; with tracing off it also takes
//! runs of characters in one step, which is the path most likely to diverge.

#[allow(dead_code, clippy::all)]
#[path = "../../state-machine-tokenizer/tests/reference/tokenizer_v0.rs"]
#[rustfmt::skip]
mod v0;

use coding_adventures_html_lexer::{
    html1_machine, html_skeleton_machine, HtmlLexer, HtmlTokenizerState, HTML_TOKENIZER_STATES,
};
use state_machine::EffectfulStateMachine;

/// A small deterministic generator (xorshift64*). Seeds are written in the
/// test, so every run sees the same inputs.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % bound
    }
}

/// Pieces that steer the tokenizer into its many states.
const FRAGMENTS: &[&str] = &[
    "<",
    ">",
    "</",
    "/>",
    "/",
    "=",
    "\"",
    "'",
    " ",
    "\t",
    "\n",
    "\r",
    "\r\n",
    "\u{c}",
    "\0",
    "`",
    "!",
    "?",
    "-",
    "--",
    "<!--",
    "-->",
    "--!>",
    "<!",
    "<![CDATA[",
    "]]>",
    "]",
    "[",
    "<?xml ",
    "<?pi ",
    "?>",
    "<!DOCTYPE ",
    "doctype",
    "PUBLIC",
    "system",
    "html",
    "div",
    "DIV",
    "a",
    "title",
    "textarea",
    "style",
    "script",
    "p",
    "x",
    "href",
    "class",
    "&",
    "&amp",
    "&amp;",
    "&AElig",
    "&notin;",
    "&not",
    "&#",
    "&#x",
    "&#X41;",
    "&#65",
    "&#0;",
    "&#x80;",
    "&#xD800;",
    "&#99999999999;",
    ";",
    "#",
    "0",
    "7",
    "F",
    "é",
    "\u{2603}",
    "\u{1F600}",
    "İ",
    "hello",
    "lorem ipsum dolor sit amet ",
    "</title>",
    "</script>",
    "<script>",
    "<!-->",
];

fn generated(rng: &mut Rng, pieces: usize) -> String {
    (0..pieces)
        .map(|_| FRAGMENTS[rng.below(FRAGMENTS.len())])
        .collect()
}

/// Every `input` string in every fixture file the conformance suites use.
fn corpus() -> Vec<String> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut paths: Vec<_> = std::fs::read_dir(directory)
        .expect("fixtures directory")
        .map(|entry| entry.expect("fixture entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json" || extension == "test")
        })
        .collect();
    paths.sort();
    let mut inputs = Vec::new();
    for path in paths {
        let text = std::fs::read_to_string(&path).expect("fixture file");
        let value: serde_json::Value = serde_json::from_str(&text).expect("fixture JSON");
        collect_inputs(&value, &mut inputs);
    }
    inputs
}

fn collect_inputs(value: &serde_json::Value, inputs: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                match child.as_str() {
                    Some(text) if key == "input" => inputs.push(text.to_string()),
                    _ => collect_inputs(child, inputs),
                }
            }
        }
        serde_json::Value::Array(values) => {
            for child in values {
                collect_inputs(child, inputs);
            }
        }
        _ => {}
    }
}

/// How one tokenizer is set up before it sees input.
// `normalize` is read only by `Debug`, in failure messages.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
struct Setup {
    state: HtmlTokenizerState,
    seeded: bool,
    normalize: bool,
}

/// Put a tokenizer (old or new: the methods have the same names) into
/// `$setup`, seeding what a continuation state expects. An unseeded
/// continuation state is kept too: it must fail the same way in both.
macro_rules! seed {
    ($lexer:ident, $setup:expr, $($types:ident)::+) => {{
        let state = $setup.state;
        $lexer.set_initial_state(state.as_machine_state()).unwrap();
        if $setup.seeded {
            if state.requires_last_start_tag() {
                $lexer.set_last_start_tag(if state.is_script_substate() {
                    "script"
                } else {
                    "title"
                });
            }
            if state.requires_start_tag_seed() {
                $lexer.set_current_start_tag(
                    $($types)::+::StartTagSeed::new("div")
                        .with_attribute("id", "1")
                        .with_attribute("id", "2")
                        .with_current_attribute("class", "a"),
                );
            }
            if state.requires_end_tag_seed() {
                $lexer.set_current_end_tag("title");
                $lexer.set_temporary_buffer("title");
            }
            if state.requires_comment_seed() {
                $lexer.set_current_comment("seed");
            }
            if state.requires_doctype_seed() {
                $lexer.set_current_doctype($($types)::+::DoctypeSeed::with_name("html"));
            }
            if state.requires_character_reference_seed() {
                $lexer.set_return_state("data").ok();
                $lexer.set_temporary_buffer("&am");
            }
        }
    }};
}

/// Feed `chunks`, finish, and describe everything observable.
macro_rules! observe {
    ($lexer:ident, $chunks:expr, $with_trace:expr) => {{
        let mut outcome = Ok(());
        for chunk in $chunks {
            outcome = $lexer.push(chunk);
            if outcome.is_err() {
                break;
            }
        }
        if outcome.is_ok() {
            outcome = $lexer.finish();
        }
        let tokens = $lexer.drain_positioned_tokens();
        let mut seen = format!(
            "{:?}\nstate={} position={:?}\ndiagnostics={:?}\ntokens={:?}",
            outcome,
            $lexer.current_state(),
            $lexer.position(),
            $lexer.diagnostics(),
            tokens,
        );
        if $with_trace {
            seen.push_str(&format!("\ntrace={:?}", $lexer.trace()));
        }
        seen
    }};
}

/// The new tokenizers and the old one for one machine, reused across inputs so
/// the test does not spend its time rebuilding machines.
struct Trio {
    old: v0::Tokenizer,
    traced: HtmlLexer,
    fast: HtmlLexer,
}

impl Trio {
    fn new(machine: &EffectfulStateMachine, normalize: bool) -> Self {
        let mut old = v0::Tokenizer::new(machine.clone());
        let mut traced = HtmlLexer::new(machine.clone()).with_trace(usize::MAX);
        let mut fast = HtmlLexer::new(machine.clone());
        if normalize {
            old = old.with_normalized_carriage_returns();
            traced = traced.with_normalized_carriage_returns();
            fast = fast.with_normalized_carriage_returns();
        }
        Self { old, traced, fast }
    }

    fn check(&mut self, setup: Setup, chunks: &[&str]) {
        self.old.reset();
        self.traced.reset();
        self.fast.reset();
        let (old, traced, fast) = (&mut self.old, &mut self.traced, &mut self.fast);
        seed!(old, setup, v0);
        seed!(traced, setup, coding_adventures_html_lexer);
        seed!(fast, setup, coding_adventures_html_lexer);
        let expected = observe!(old, chunks, true);
        let actual = observe!(traced, chunks, true);
        assert_eq!(expected, actual, "traced: {setup:?} chunks={chunks:?}");
        let expected = expected
            .split_once("\ntrace=")
            .map(|(head, _)| head.to_string())
            .expect("trace section");
        let actual = observe!(fast, chunks, false);
        assert_eq!(expected, actual, "untraced: {setup:?} chunks={chunks:?}");
    }
}

/// Split `input` at random character boundaries.
fn chunks<'a>(rng: &mut Rng, input: &'a str) -> Vec<&'a str> {
    let mut pieces = Vec::new();
    let mut rest = input;
    while !rest.is_empty() {
        let mut end = 1 + rng.below(9);
        while end < rest.len() && !rest.is_char_boundary(end) {
            end += 1;
        }
        let end = end.min(rest.len());
        pieces.push(&rest[..end]);
        rest = &rest[end..];
    }
    pieces
}

fn data(normalize: bool) -> Setup {
    Setup {
        state: HtmlTokenizerState::Data,
        seeded: false,
        normalize,
    }
}

#[test]
fn corpus_is_identical_in_the_data_state() {
    let inputs = corpus();
    assert!(inputs.len() > 1000, "corpus went missing: {}", inputs.len());
    let machine = html1_machine().unwrap();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for normalize in [true, false] {
        let mut trio = Trio::new(&machine, normalize);
        for input in &inputs {
            trio.check(data(normalize), &[input]);
            trio.check(data(normalize), &chunks(&mut rng, input));
        }
    }
    let skeleton = html_skeleton_machine().unwrap();
    let mut old = v0::Tokenizer::new(skeleton.clone());
    let mut new = HtmlLexer::new(skeleton);
    for input in &inputs {
        old.reset();
        new.reset();
        assert_eq!(
            observe!(old, [input], false),
            observe!(new, [input], false),
            "skeleton: {input:?}"
        );
    }
}

#[test]
fn corpus_is_identical_from_every_tokenizer_state() {
    let inputs = corpus();
    let machine = html1_machine().unwrap();
    let mut trio = Trio::new(&machine, true);
    // Every state sees a different, deterministic sample of the corpus.
    let mut rng = Rng(0x0123_4567_89AB_CDEF);
    for state in HTML_TOKENIZER_STATES {
        for seeded in [true, false] {
            let setup = Setup {
                state,
                seeded,
                normalize: true,
            };
            for _ in 0..25 {
                let input = &inputs[rng.below(inputs.len())];
                trio.check(setup, &[input]);
            }
        }
    }
}

#[test]
fn generated_inputs_are_identical() {
    let machine = html1_machine().unwrap();
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let mut trios = [Trio::new(&machine, false), Trio::new(&machine, true)];
    for round in 0..3000 {
        let pieces = 1 + rng.below(if round % 100 == 0 { 400 } else { 24 });
        let input = generated(&mut rng, pieces);
        let normalize = rng.below(2) == 0;
        let setup = if rng.below(3) == 0 {
            Setup {
                state: HTML_TOKENIZER_STATES[rng.below(HTML_TOKENIZER_STATES.len())],
                seeded: rng.below(4) != 0,
                normalize,
            }
        } else {
            data(normalize)
        };
        let trio = &mut trios[usize::from(normalize)];
        if rng.below(2) == 0 {
            trio.check(setup, &[&input]);
        } else {
            trio.check(setup, &chunks(&mut rng, &input));
        }
    }
}
