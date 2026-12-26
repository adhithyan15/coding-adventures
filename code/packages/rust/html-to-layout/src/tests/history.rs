//! What `is_visited` may change: colours, and nothing else (CWE-200).
//!
//! The dangerous path is indirect. Rules that say `:visited` set colours only,
//! but matching them costs work, and the work budget is shared. These tests
//! compare a page under different histories at every budget, including the
//! ones that run out part way through.

use super::super::*;
use coding_adventures_html_parser::parse_browser_render_tree;
use std::cell::Cell;

/// A linear congruential generator: the same seed gives the same cases.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((self.0 >> 33) as usize) % bound
    }

    fn pick<'a>(&mut self, choices: &[&'a str]) -> &'a str {
        choices[self.below(choices.len())]
    }
}

const SELECTORS: &[&str] = &[
    "a:visited",
    "q a:visited",
    "div a:visited",
    "div > a:visited",
    "a:visited span",
    "div a:visited > span",
    "a:visited::before",
    "a",
    "a:link",
    "span",
    "div div",
    ".c a",
    "#probe",
];

const DECLARATIONS: &[&str] = &[
    "color:red",
    "color:blue !important",
    "width:123px",
    "display:none",
    "padding:3px",
    "background-color:green",
    "background:url(x.png) teal",
    "border:2px solid navy",
    "border-color:maroon",
    "--c:red",
    "color:var(--c,purple)",
    "content:\"s\"",
    "text-shadow:1px 1px",
    "position:fixed",
];

fn sheet(rng: &mut Rng) -> String {
    let mut css = String::new();
    for _ in 0..1 + rng.below(8) {
        css.push_str(rng.pick(SELECTORS));
        for _ in 0..rng.below(3) {
            css.push(',');
            css.push_str(rng.pick(SELECTORS));
        }
        css.push('{');
        for _ in 0..1 + rng.below(3) {
            css.push_str(rng.pick(DECLARATIONS));
            css.push(';');
        }
        css.push('}');
    }
    css
}

fn page(rng: &mut Rng) -> String {
    let mut html = String::from("<base href='https://e.test/'>");
    let depth = rng.below(6);
    for _ in 0..depth {
        html.push_str(rng.pick(&["<div>", "<div class=c>", "<q>"]));
    }
    for _ in 0..1 + rng.below(4) {
        html.push_str(rng.pick(&[
            "<a href=a>one <span>two</span></a>",
            "<a href=b style='border:1px solid red'>three</a>",
            "<div><a href=c><span>four</span></a></div>",
            "<p id=probe>five</p>",
        ]));
    }
    html
}

/// The layout with every hue removed. Opacity and presence stay, so a colour
/// that appears, disappears or changes strength still shows.
fn colourless(mut node: LayoutNode) -> LayoutNode {
    fn value(v: &mut ExtValue) {
        match v {
            ExtValue::Map(map) => {
                for (key, child) in map.iter_mut() {
                    if matches!(key.as_str(), "r" | "g" | "b") {
                        *child = ExtValue::Int(0);
                    } else {
                        value(child);
                    }
                }
            }
            ExtValue::List(list) => list.iter_mut().for_each(value),
            _ => {}
        }
    }
    if let Some(Content::Text(text)) = &mut node.content {
        text.color = Color {
            a: text.color.a,
            ..rgb(0, 0, 0)
        };
    }
    node.ext.values_mut().for_each(value);
    node.children = node.children.into_iter().map(colourless).collect();
    node
}

fn context(css: &str) -> HtmlStyleContext {
    HtmlStyleContext::with_author_stylesheets(mosaic_html_theme(), [css]).unwrap()
}

#[test]
fn cwe_200_history_changes_no_geometry_at_any_budget() {
    let mut rng = Rng(7);
    let (mut exhausted, mut repainted) = (0u32, 0u32);
    for case in 0..60 {
        let (html, css) = (page(&mut rng), sheet(&mut rng));
        let tree = parse_browser_render_tree(&html).unwrap();
        let context = context(&css);
        let full = convert_tree(&tree, &context, &|_: &str| false, u64::MAX).1.match_work;
        let limits = (0..12)
            .map(|step| full * step / 12)
            .chain([full.saturating_sub(1), full, u64::MAX]);
        for limit in limits {
            let random = Cell::new(Rng(case));
            let never = convert_tree(&tree, &context, &|_: &str| false, limit);
            let always = convert_tree(&tree, &context, &|_: &str| true, limit);
            let mixed = convert_tree(
                &tree,
                &context,
                &|_: &str| {
                    let mut state = random.replace(Rng(0));
                    let answer = state.below(2) == 0;
                    random.set(state);
                    answer
                },
                limit,
            );
            exhausted += u32::from(limit < full);
            repainted += u32::from(never.0 != always.0);
            for other in [&always, &mixed] {
                assert_eq!(never.1.match_work, other.1.match_work, "{html}\n{css}\n{limit}");
                assert_eq!(
                    colourless(never.0.clone()),
                    colourless(other.0.clone()),
                    "{html}\n{css}\n{limit}"
                );
            }
        }
    }
    // The generator reaches both regimes, and history does paint something.
    assert!(exhausted > 100 && repainted > 100, "{exhausted} {repainted}");
}

/// The reported attack: a link 100 elements deep and sheets full of
/// `q a:visited`. A visited link sent the matcher up all 100 ancestors, the
/// budget ran out sooner, and a later, unrelated rule was dropped, so the
/// width of `#probe` told the page its history.
#[test]
fn cwe_200_budget_exhaustion_does_not_reveal_history() {
    let html = format!(
        "<base href='https://e.test/'>{}<a href=x>link</a>{}<p id=probe>probe</p>",
        "<div>".repeat(100),
        "</div>".repeat(100),
    );
    // The HTML parser overflows a default thread stack on deeply nested
    // elements (issue #23705), so it gets room here.
    let tree = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_browser_render_tree(&html).unwrap())
        .unwrap()
        .join()
        .unwrap();
    let rule = format!("{}q a:visited{{color:red}}", "q a:visited,".repeat(40_000));
    let big = HtmlAuthorStylesheet::parse(&rule).unwrap();
    let probe = HtmlAuthorStylesheet::parse("#probe{width:123px}").unwrap();
    let sheets = |copies: usize| {
        let mut context = HtmlStyleContext::new(mosaic_html_theme());
        context.author_stylesheets = std::iter::repeat_n(big.clone(), copies)
            .chain([probe.clone()])
            .collect();
        context
    };
    let width = |copies: usize, visited: bool| {
        let (layout, stats) = convert_tree(
            &tree,
            &sheets(copies),
            &|_: &str| visited,
            limits::MAX_MATCH_WORK,
        );
        fn probe_width(node: &LayoutNode) -> Option<Option<SizeValue>> {
            if node
                .children
                .iter()
                .any(|child| matches!(&child.content, Some(Content::Text(t)) if t.value == "probe"))
            {
                return Some(node.width);
            }
            node.children.iter().find_map(probe_width)
        }
        (probe_width(&layout).unwrap(), stats.match_work)
    };
    let one = convert_tree(&tree, &sheets(1), &|_: &str| false, u64::MAX).1.match_work;
    let fits = usize::try_from(limits::MAX_MATCH_WORK / one).unwrap();
    assert!((2..16).contains(&fits), "{fits}");
    // At the boundary the probe is still styled; past it, not. Either way the
    // two histories agree, on the width and on the work spent.
    for (copies, expected) in [
        (fits, Some(SizeValue::Fixed(123.0))),
        (fits + 1, Some(SizeValue::Fill)),
        (16, Some(SizeValue::Fill)),
    ] {
        let unvisited = width(copies, false);
        assert_eq!(unvisited.0, expected, "{copies} sheets");
        assert_eq!(width(copies, true), unvisited, "{copies} sheets");
    }
}


/// Only the links the match stands on are asked about, and the match takes the
/// nearest one. HTML cannot nest links, but a hand-built tree can: with only
/// the outer one visited the text stays unvisited.
#[test]
fn cwe_200_only_the_links_the_match_stands_on_are_asked() {
    let mut tree = parse_browser_render_tree(
        "<a href=https://e.test/outer><span>Target</span></a>",
    )
    .unwrap();
    let mut outer = tree.children.remove(0);
    let mut inner = outer.clone();
    inner.href = Some("https://e.test/inner".into());
    inner.resolved_href = None;
    outer.children = vec![inner];
    let tree = BrowserRenderTree {
        children: vec![outer],
    };
    let context = context("a:visited span{color:red}");
    let colour = |visited: &str| {
        let (layout, _) = convert_tree(
            &tree,
            &context,
            &|url: &str| url.ends_with(visited),
            u64::MAX,
        );
        fn find(node: &LayoutNode) -> Option<Color> {
            match &node.content {
                Some(Content::Text(text)) if text.value == "Target" => Some(text.color),
                _ => node.children.iter().find_map(find),
            }
        }
        find(&layout).unwrap()
    };
    // A selector standing on two links asks about both, even after a "no".
    let both = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["a:visited a:visited{color:red}"],
    )
    .unwrap();
    let asked = |answer: bool| {
        let calls = Cell::new(0u32);
        convert_tree(
            &tree,
            &both,
            &|_: &str| {
                calls.set(calls.get() + 1);
                answer
            },
            u64::MAX,
        );
        calls.get()
    };
    assert_eq!(asked(true), asked(false));

    // A compound without `:visited` is not asked about: the outer link is
    // only `:link` here, so its history does not matter.
    let mixed = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["a:link a:visited{color:red}"],
    )
    .unwrap();
    let mut asked = Vec::new();
    let seen = std::cell::RefCell::new(&mut asked);
    let (layout, _) = convert_tree(
        &tree,
        &mixed,
        &|url: &str| {
            seen.borrow_mut().push(url.to_string());
            url.ends_with("/inner")
        },
        u64::MAX,
    );
    fn red(node: &LayoutNode) -> bool {
        match &node.content {
            Some(Content::Text(text)) => text.color == rgb(255, 0, 0),
            _ => node.children.iter().any(red),
        }
    }
    assert!(red(&layout));
    // Each link once: the default link colour and the selector share answers.
    assert_eq!(asked.len(), 2, "{asked:?}");

    // Control: when the nearest link answers yes, the rule paints.
    assert_eq!(colour("/inner"), rgb(255, 0, 0));
    assert_ne!(colour("/outer"), rgb(255, 0, 0));
}

/// Every question, and every unit of work, is the same whatever the answers:
/// otherwise timing tells them apart.
#[test]
fn cwe_200_history_changes_neither_questions_nor_work() {
    let html = format!(
        "<base href='https://e.test/'>{}<a href=x><span>one</span></a><a href=y>two</a>",
        "<div>".repeat(8)
    );
    let tree = parse_browser_render_tree(&html).unwrap();
    let context = context(
        "a:visited{color:red} div a:visited span{color:red} q a:visited{color:red} \
         a:visited > span::before{color:red} a:visited span a:visited{color:red}",
    );
    let run = |answer: bool| {
        let asked = std::cell::RefCell::new(Vec::new());
        let (_, stats) = convert_tree(
            &tree,
            &context,
            &|url: &str| {
                asked.borrow_mut().push(url.to_string());
                answer
            },
            u64::MAX,
        );
        (asked.into_inner(), stats.match_work)
    };
    let (asked, work) = run(true);
    // Each link once, however many selectors and elements stand on it.
    assert_eq!(asked, ["https://e.test/x", "https://e.test/y"]);
    assert_eq!((asked, work), run(false));
}

/// What a `:visited` rule's values cost to resolve is paid for every matched
/// rule, visited or not.
#[test]
fn cwe_200_history_changes_no_resolution_work() {
    let html = format!(
        "<base href='https://e.test/'><a href=x>{}</a><a href=y>two</a>",
        "<span>s</span>".repeat(40)
    );
    let tree = parse_browser_render_tree(&html).unwrap();
    let rule = "a:visited span{color:var(--a);background:var(--b,red);border-color:var(--a)}";
    let context = context(&format!(
        "span{{--a:var(--b);--b:blue;background-color:green;border:1px solid}} {} a:visited{{color:var(--a,red)}}",
        rule.repeat(30)
    ));
    let run = |answer: bool| {
        let asked = std::cell::RefCell::new(Vec::new());
        let (_, stats) = convert_tree(
            &tree,
            &context,
            &|url: &str| {
                asked.borrow_mut().push(url.to_string());
                answer
            },
            u64::MAX,
        );
        (
            stats.match_work,
            stats.history_resolutions,
            stats.history_var_steps,
            asked.into_inner(),
        )
    };
    let always = run(true);
    assert!(always.1 > 1_000 && always.2 > 1_000, "{always:?}");
    assert_eq!(always.3, ["https://e.test/x", "https://e.test/y"]);
    assert_eq!(always, run(false));
    // The work is charged: a budget too small for it stops at the same place.
    for limit in [always.0 / 4, always.0 / 2, always.0 - 1] {
        let spent = |answer: bool| {
            let (layout, stats) = convert_tree(&tree, &context, &|_: &str| answer, limit);
            (colourless(layout), stats.match_work, stats.history_resolutions)
        };
        assert_eq!(spent(true), spent(false), "{limit}");
    }
}

/// Resolving a `:visited` value and asking about a link are both paid for.
#[test]
fn cwe_400_history_work_is_charged_to_the_budget() {
    let tree = parse_browser_render_tree(
        "<a href=https://e.test/x>x</a><a href=https://e.test/x>x</a><a href=https://e.test/y>y</a>",
    )
    .unwrap();
    let stats = |css: &str| convert_tree(&tree, &context(css), &never_visited, u64::MAX).1;
    // One unit for each distinct link.
    assert_eq!(stats("").match_work, 2);
    let literal = stats("a:visited{color:blue}");
    let through_var = stats("a:visited{color:var(--missing,blue)}");
    assert_eq!(through_var.history_var_steps, 3);
    assert!(through_var.match_work >= literal.match_work + through_var.history_var_steps);
}

/// A long `href` is hashed once for its element, not once for every selector
/// that reaches the link (CWE-400, #23718).
#[test]
fn cwe_400_a_long_href_is_hashed_once_per_element() {
    let href = format!("https://e.test/{}", "x".repeat(4096));
    let tree = parse_browser_render_tree(&format!(
        "<a href={href}>{}</a>",
        "<span>s</span>".repeat(100)
    ))
    .unwrap();
    let rules = "a:visited span{color:red} ".repeat(50);
    let stats = convert_tree(&tree, &context(&rules), &never_visited, u64::MAX).1;
    assert_eq!(stats.history_url_bytes, href.len() as u64);
}
