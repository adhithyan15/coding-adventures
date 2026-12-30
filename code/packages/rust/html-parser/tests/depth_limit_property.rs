//! A differential property test of the depth limit on generated tag soup:
//! parsing at a small limit must give what parsing the prefix up to the cut
//! gives (see `truncation/mod.rs`), and nothing inert, disabled or scripted
//! may become live. The generator is a seeded xorshift, so a failure repeats;
//! the message carries the page.

mod truncation;

use truncation::{check, found, parse};

/// Marsaglia's xorshift64: small, and the same pages on every run.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

/// Elements the generator opens and closes. The holders and the elements that
/// change how later markup is read appear beside ordinary ones. `frameset` is
/// left out: it replaces the body, so later markup removes earlier controls.
const NAMES: &[&str] = &[
    "div",
    "div",
    "div",
    "span",
    "p",
    "ul",
    "li",
    "fieldset",
    "legend",
    "datalist",
    "template",
    "select",
    "optgroup",
    "option",
    "object",
    "button",
    "selectedcontent",
    "svg",
    "math",
    "foreignObject",
    "mi",
    "desc",
    "script",
    "style",
    "textarea",
    "table",
    "tbody",
    "tr",
    "td",
    "th",
    "caption",
    "colgroup",
    "col",
    "form",
    "h1",
    "dl",
    "dt",
    "marquee",
    "x-a",
    "x-b",
];

/// Formatting elements: their end tags run the adoption agency, which moves
/// content that was already parsed.
const FORMATTING: &[&str] = &["b", "i", "a", "nobr", "em", "u", "s", "font"];

/// A page of up to `tokens` pieces. Controls and words are numbered, so each
/// can be traced from one parse to another.
fn page(random: &mut Random, tokens: usize, names: &[&str]) -> String {
    let mut source = String::new();
    // Start some way down, so that the limit falls among the pieces.
    source += &"<div>".repeat(random.below(14));
    for index in 0..1 + random.below(tokens) {
        let name = names[random.below(names.len())];
        match random.below(20) {
            0..=7 => match name {
                "fieldset" if random.below(3) > 0 => source += "<fieldset disabled>",
                "form" => source += "<form id=f>",
                _ => source += &format!("<{name}>"),
            },
            8..=11 => source += &format!("</{name}>"),
            12 | 13 => source += &format!("<input name=c{index}>"),
            14 => source += &format!("<input form=f name=c{index}>"),
            15 => source += &format!(" w{index} "),
            16 => source += ["<svg/>", "<math/>", "<br>", "</br>", "<!--c-->"][random.below(5)],
            17 => source += &format!("<![CDATA[</template><input name=c{index}>]]>"),
            18 => {
                let element = ["script", "style"][random.below(2)];
                source += &format!(
                    "<{element}>'</template></datalist><input name=c{index}>'</{element}>"
                );
            }
            _ => source += &format!("<x-{index}>"),
        }
    }
    source
}

#[test]
fn a_cut_page_parses_as_its_prefix() {
    let names: Vec<&str> = NAMES.iter().chain(FORMATTING).copied().collect();
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut cut = 0;
    for _ in 0..1500 {
        let source = page(&mut random, 90, &names);
        let limit = 8 + random.below(17);
        cut += usize::from(check(&source, limit) != found(&parse(&source, 512)));
    }
    // The generator does reach the limit, often.
    assert!(cut > 300, "{cut}");
}

/// Ending early only removes: nothing is live, and no numbered word is shown,
/// that the whole page would not have. That holds where later markup cannot
/// move what came before it, so this leaves the formatting elements out: a
/// prefix of a page, however it was cut, lacks the later end tag that would
/// have moved an earlier element somewhere disabled.
#[test]
fn ending_early_brings_nothing_to_life() {
    let mut random = Random(0x1234_5678_9ABC_DEF1);
    for _ in 0..1500 {
        let source = page(&mut random, 90, NAMES);
        let limit = 8 + random.below(17);
        let at_limit = check(&source, limit);
        let whole = found(&parse(&source, 512));
        assert!(
            at_limit.live.is_subset(&whole.live),
            "limit {limit}: {source}"
        );
        // Only the numbered words are traced: punctuation left over from
        // markup joins whatever text follows it.
        let mut words = at_limit.words.iter().filter(|word| word.starts_with('w'));
        assert!(
            words.all(|word| whole.words.contains(word)),
            "limit {limit}: {source}"
        );
    }
}
