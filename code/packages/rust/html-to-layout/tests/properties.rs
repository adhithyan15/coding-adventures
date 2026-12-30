//! Invariants of the cascade and of selector matching, over seeded random
//! inputs.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
#![allow(
    clippy::let_underscore_must_use,
    clippy::integer_division_remainder_used,
    clippy::cast_precision_loss
)]

mod common;

use common::rng::Rng;
use common::{color_of, render};
use layout_ir::{rgb, Color};

const TARGET: &str =
    "<div id=o class='a b'><section class=c><p id=t class='x y' title=v>Target</p></section></div>";

/// Selectors that all match the paragraph in [`TARGET`], with their
/// specificity counted by hand: (ids, classes, types).
const MATCHING: &[(&str, (u32, u32, u32))] = &[
    ("*", (0, 0, 0)),
    ("p", (0, 0, 1)),
    ("div p", (0, 0, 2)),
    ("div section p", (0, 0, 3)),
    ("section > p", (0, 0, 2)),
    (".x", (0, 1, 0)),
    ("[title]", (0, 1, 0)),
    (":first-child", (0, 1, 0)),
    ("p.x", (0, 1, 1)),
    (".x.y", (0, 2, 0)),
    (".a .x", (0, 2, 0)),
    (".x.x.x", (0, 3, 0)),
    ("div.a.b > section.c p.x[title=v]", (0, 5, 3)),
    ("#t", (1, 0, 0)),
    ("p#t", (1, 0, 1)),
    ("#o p", (1, 0, 1)),
    ("#o #t", (2, 0, 0)),
];

const COLORS: &[(&str, (u8, u8, u8))] = &[
    ("red", (255, 0, 0)),
    ("green", (0, 128, 0)),
    ("blue", (0, 0, 255)),
    ("maroon", (128, 0, 0)),
    ("navy", (0, 0, 128)),
    ("purple", (128, 0, 128)),
    ("teal", (0, 128, 128)),
];

fn color(index: usize) -> Color {
    let (r, g, b) = COLORS[index].1;
    rgb(r, g, b)
}

/// The winner is the greatest (importance, specificity, position).
#[test]
fn cascade_order_is_importance_then_specificity_then_source_order() {
    let mut rng = Rng::new(1);
    for _ in 0..300 {
        let mut css = String::new();
        let mut winner = None;
        for order in 0..1 + rng.below(6) {
            let (selector, specificity) = MATCHING[rng.below(MATCHING.len())];
            let paint = rng.below(COLORS.len());
            let important = rng.chance(4);
            let bang = if important { " !important" } else { "" };
            css.push_str(&format!("{selector}{{color:{}{bang};}}\n", COLORS[paint].0));
            let key = (important, specificity, order);
            if winner.is_none_or(|(best, _)| key > best) {
                winner = Some((key, paint));
            }
        }
        let (_, paint) = winner.unwrap();
        assert_eq!(color_of(TARGET, &css, "Target"), color(paint), "{css}");
    }
}

/// Adding another matching condition to a selector never lowers its priority.
#[test]
fn specificity_is_monotonic_in_added_conditions() {
    let extras = [".x", ".y", "#t", "[title]", ":first-child", ".x"];
    let ancestors = ["", "div ", "#o ", ".a ", "section > ", ".c "];
    let mut rng = Rng::new(2);
    for _ in 0..200 {
        let base = format!("{}p{}", rng.pick(&ancestors), {
            (0..rng.below(3))
                .map(|_| rng.pick(&extras))
                .collect::<String>()
        });
        let narrower = format!("{base}{}", rng.pick(&extras));
        for css in [
            format!("{base}{{color:red;}}{narrower}{{color:blue;}}"),
            format!("{narrower}{{color:blue;}}{base}{{color:red;}}"),
        ] {
            assert_eq!(color_of(TARGET, &css, "Target"), rgb(0, 0, 255), "{css}");
        }
    }
}

/// Applying the same rules again, or laying out again, changes nothing.
#[test]
fn reapplying_a_stylesheet_is_idempotent() {
    let values = [
        "color:red",
        "margin:1px 2px",
        "border:1px solid",
        "display:flex",
        "font-size:2em",
        "width:50%",
        "--v:4px",
        "padding:var(--v)",
        "counter-increment:n",
        "float:left",
        "grid-column:span 2",
    ];
    let mut rng = Rng::new(3);
    for _ in 0..100 {
        let css = (0..1 + rng.below(5))
            .map(|_| {
                let (selector, _) = MATCHING[rng.below(MATCHING.len())];
                format!("{selector}{{{};}}", rng.pick(&values))
            })
            .collect::<String>();
        let once = render(TARGET, &css);
        assert_eq!(once, render(TARGET, &css), "{css}");
        // `em` and `var()` resolve against the parent, not against a previous
        // application of the same declarations.
        assert_eq!(once, render(TARGET, &format!("{css}{css}")), "{css}");
    }
}

/// Selector matching agrees with the obvious exponential definition.
#[test]
fn matching_agrees_with_a_brute_force_matcher() {
    /// Can `steps` (rightmost first: compound class, is-child) be satisfied by
    /// the ancestors `chain[..limit]`?
    fn satisfiable(chain: &[&str], limit: usize, steps: &[(&str, bool)]) -> bool {
        let Some(((class, child), rest)) = steps.split_first() else {
            return true;
        };
        let candidates = if *child {
            limit.saturating_sub(1)..limit
        } else {
            0..limit
        };
        candidates
            .filter(|at| chain[*at] == *class)
            .any(|at| satisfiable(chain, at, rest))
    }

    let classes = ["a", "b", "c"];
    let mut rng = Rng::new(4);
    let (mut matched, mut missed) = (0, 0);
    for _ in 0..600 {
        let chain = (0..rng.below(7))
            .map(|_| rng.pick(&classes))
            .collect::<Vec<_>>();
        let steps = (0..1 + rng.below(4))
            .map(|_| (rng.pick(&classes), rng.chance(2)))
            .collect::<Vec<_>>();
        let mut html = chain
            .iter()
            .map(|class| format!("<div class={class}>"))
            .collect::<String>();
        html.push_str("<span class=t>Target</span>");
        html.push_str(&"</div>".repeat(chain.len()));
        let mut selector = ".t".to_string();
        for (class, child) in &steps {
            let joint = if *child { " > " } else { " " };
            selector = format!(".{class}{joint}{selector}");
        }
        let expected = satisfiable(&chain, chain.len(), &steps);
        let css = format!("{selector}{{color:red;}}");
        assert_eq!(
            color_of(&html, &css, "Target") == rgb(255, 0, 0),
            expected,
            "{html} {css}"
        );
        if expected {
            matched += 1;
        } else {
            missed += 1;
        }
    }
    assert!(matched > 50 && missed > 50, "{matched} {missed}");
}

/// Any sequence of selector tokens parses or is rejected; neither panics.
#[test]
fn any_selector_token_stream_is_safe() {
    const TOKENS: &[&str] = &[
        "a",
        "div",
        "*",
        "&",
        ".",
        "#x",
        "#",
        "[",
        "]",
        "=",
        "~=",
        "|=",
        "^=",
        "$=",
        "*=",
        ":",
        "::",
        "(",
        ")",
        "nth-child(",
        "not(",
        "hover",
        "root",
        "before",
        "first-child",
        "1",
        "2n",
        "+",
        "~",
        ">",
        ",",
        " ",
        " ",
        "  ",
        "\"s\"",
        "'",
        "\\",
        "\\31 ",
        "/*c*/",
        "i",
        "-",
        "é",
    ];
    let mut rng = Rng::new(5);
    for _ in 0..1200 {
        let selector = (0..1 + rng.below(10))
            .map(|_| rng.pick(TOKENS))
            .collect::<String>();
        render(TARGET, &format!("{selector}{{color:red;}}"));
    }
}
