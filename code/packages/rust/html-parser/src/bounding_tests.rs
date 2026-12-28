//! What each bound on the browser projections does: counted in records and
//! bytes, never in seconds (CWE-400, CWE-407).

use dom_core::{Document, Element};

use crate::open_stack::work;
use crate::projection::{
    self, DatalistIndex, IdTextIndex, LabelIndex, ProjectionBudget, FREE_BYTES,
};
use crate::*;

fn page(source: &str) -> Document {
    parse_html(source).expect("parses")
}

fn facts(source: &str) -> BrowserDocument {
    extract_browser_document(&page(source))
}

fn element<'a>(document: &'a Document, id: &str) -> &'a Element {
    projection::elements(&document.children)
        .find(|element| element.attribute("id") == Some(id))
        .expect("the element is in the page")
}

fn refused(diagnostics: &[ParserDiagnostic]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code == "projection-copy-limit")
}

/// A base URL long enough that a few hundred references do not fit.
fn long_base() -> String {
    format!("https://example.test/{}/", "b".repeat(10_000))
}

fn head_page(head: &str) -> BrowserDocument {
    facts(&format!(
        "<head><base href=\"{}\">{head}</head><body></body>",
        long_base()
    ))
}

#[test]
fn the_heads_links_are_counted_before_any_is_resolved() {
    let many = head_page(&"<link rel=preload href=a>".repeat(400));
    assert!(refused(&many.diagnostics));
    assert_eq!(many.resources.len(), 400);
    assert!(many
        .resources
        .iter()
        .all(|link| link.resolved_url.is_none()));
    assert!(many
        .metadata
        .resource_hints
        .iter()
        .all(|hint| hint.resolved_url.is_none()));
    assert_eq!(many.base_href, Some(long_base()), "reported as written");

    let few = head_page(&"<link rel=preload href=a>".repeat(2));
    assert!(!refused(&few.diagnostics));
    assert!(few.resources.iter().all(|link| link.resolved_url.is_some()));
}

#[test]
fn the_base_target_is_counted_for_any_element_that_can_repeat_it() {
    let target = "t".repeat(10_000);
    let many = facts(&format!(
        "<base target={target}>{}",
        "<p role=button>x</p>".repeat(400)
    ));
    assert!(refused(&many.diagnostics));
    assert!(many
        .command_elements
        .iter()
        .all(|command| command.effective_target.is_none()));
    assert_eq!(many.base_target, Some(target));
}

#[test]
fn every_image_source_set_candidate_is_counted() {
    let candidates = vec!["a 1w"; 400].join(",");
    let facts = head_page(&format!(
        "<link rel=preload as=image href=a imagesrcset=\"{candidates}\">"
    ));
    assert!(refused(&facts.diagnostics));
    let set = facts.resources[0].resolved_imagesrcset.as_deref();
    assert!(set.expect("the set is kept").len() <= candidates.len() * 2);
}

#[test]
fn a_nested_datalist_is_charged_before_it_is_built() {
    let long = "v".repeat(400);
    let source = page(&format!(
        "<datalist id=outer><datalist id=inner><option value={long}></datalist></datalist>\
         <datalist id=plain><option value={long}></datalist>"
    ));
    let budget = ProjectionBudget::new(0);
    let index = DatalistIndex::new(&source.children, &budget);
    // Lists with no list around them are disjoint, so they cost nothing.
    assert_eq!(index.items("outer").len(), 1);
    assert_eq!(index.values("plain").len(), 1);
    assert!(budget.diagnostics().is_empty());
    assert!(index.items("inner").is_empty());
    assert!(index.values("inner").is_empty());
    assert!(refused(&budget.diagnostics()));
}

#[test]
fn a_small_nested_datalist_is_still_listed() {
    let source = page("<datalist><datalist id=inner><option value=v></datalist></datalist>");
    let budget = ProjectionBudget::new(0);
    let index = DatalistIndex::new(&source.children, &budget);
    assert_eq!(index.values("inner").as_ref(), ["v".to_string()]);
    assert!(budget.diagnostics().is_empty());
}

#[test]
fn nested_datalists_do_not_multiply_option_records() {
    let lists = 100;
    let mut source = String::new();
    for list in 0..lists {
        source += &format!("<datalist id=d{list}>");
    }
    source += &format!("<option value={}>", "v".repeat(200)).repeat(200);
    source += &"</datalist>".repeat(lists);
    source += "<form>";
    for list in 0..lists {
        source += &format!("<input list=d{list}>");
    }
    let facts = facts(&source);
    assert_eq!(facts.forms[0].datalists[0].options.len(), 200);
    assert!(refused(&facts.diagnostics));
    let records: usize = facts.forms[0]
        .datalists
        .iter()
        .map(|list| list.options.len())
        .sum();
    assert!(records < 200 * lists / 2, "{records}");
}

/// The fieldset ids each control of the first form reports.
fn fieldsets_of(source: &str) -> Vec<Vec<String>> {
    facts(source)
        .form_control_descriptors
        .into_iter()
        .map(|control| control.fieldset_ids)
        .collect()
}

#[test]
fn a_control_belongs_to_the_fieldsets_around_it_and_no_others() {
    assert_eq!(
        fieldsets_of(
            "<form><fieldset id=a><input name=q><fieldset id=b><input></fieldset></fieldset>\
             <input name=q></form>"
        ),
        [
            vec!["a".to_string()],
            vec!["a".to_string(), "b".to_string()],
            vec![],
        ]
    );
}

#[test]
fn a_fieldset_of_another_form_is_not_listed() {
    let ids =
        fieldsets_of("<form id=f></form><form><fieldset id=a form=f><input></fieldset></form>");
    assert_eq!(ids, [Vec::<String>::new()]);
}

#[test]
fn controls_that_share_a_name_do_not_share_fieldsets() {
    let source: String = (0..200)
        .map(|i| format!("<fieldset id=s{i}><input name=q></fieldset>"))
        .collect();
    let ids = fieldsets_of(&format!("<form>{source}</form>"));
    assert_eq!(ids.len(), 200);
    assert!(ids.iter().all(|ids| ids.len() == 1));
}

#[test]
fn a_deep_fieldset_chain_is_paid_for_before_it_is_walked() {
    let source = "<fieldset id=s>".repeat(100) + &"<input>".repeat(2000);
    let facts = facts(&format!("<form>{source}</form>"));
    assert!(refused(&facts.diagnostics));
    let listed: usize = facts
        .form_control_descriptors
        .iter()
        .map(|control| control.fieldset_ids.len())
        .sum();
    assert!(listed < 100 * 2000 / 2, "{listed}");
}

#[test]
fn a_refused_fieldset_list_is_not_walked() {
    let source = page(&format!(
        "<form id=f>{}<input>",
        "<fieldset id=s>".repeat(100)
    ));
    let budget = ProjectionBudget::new(DEFAULT_MAX_COPY_BYTES);
    let labels = LabelIndex::new(&source.children, &budget);
    let id_texts = IdTextIndex::new(&source.children, &budget);
    let body = BodyIndex::new(&source.children, &budget);
    let form = element(&source, "f");
    let (form, around) = browser_form(&body, form, &labels, &id_texts, None, None);
    let relations = FormRelations::new(&form, &around);
    work::take();
    assert_eq!(relations.fieldsets(0, &budget).0.len(), 100);
    // Each link, then each id added up.
    assert_eq!(work::take(), 200);
    assert!(relations
        .fieldsets(0, &ProjectionBudget::new(0))
        .0
        .is_empty());
    assert_eq!(work::take(), 0, "paid for before the walk");
}

#[test]
fn nested_fieldsets_do_not_each_list_every_control_below() {
    let controls: String = (0..300)
        .map(|i| format!("<input id=control-{i:0>60}>"))
        .collect();
    let facts = facts(&format!(
        "<form>{}{controls}</form>",
        "<fieldset>".repeat(200)
    ));
    let fieldsets = &facts.forms[0].fieldsets;
    assert_eq!(
        fieldsets[0].control_ids.len(),
        300,
        "the outermost is whole"
    );
    let repeated: usize = fieldsets[1..]
        .iter()
        .flat_map(|set| &set.control_ids)
        .map(String::len)
        .sum();
    assert!(repeated <= DEFAULT_MAX_COPY_BYTES / 4, "{repeated}");
    assert!(refused(&facts.diagnostics));
}

/// `open` repeated around one long run of text.
fn nested(open: &str, levels: usize, text: usize) -> String {
    open.repeat(levels) + &"w".repeat(text)
}

/// What a projection may copy of `text` bytes of nested text: the allowance,
/// the budget, and a prefix for each record past them.
fn bound(text: usize, records: usize) -> usize {
    text * 10 + DEFAULT_MAX_COPY_BYTES / 4 + records * (FREE_BYTES + 1)
}

#[test]
fn nested_lists_do_not_repeat_their_text_without_bound() {
    let (levels, text) = (200, 100_000);
    let facts = facts(&nested("<ul><li>", levels, text));
    assert!(refused(&facts.diagnostics));
    let copied: usize = facts.navigation_groups.iter().map(|g| g.text.len()).sum();
    assert!(
        copied <= bound(text, facts.navigation_groups.len()),
        "{copied}"
    );
    assert!(
        facts.navigation_groups.iter().all(|g| !g.text.is_empty()),
        "a refused copy keeps the start of the text"
    );
}

#[test]
fn nested_quotes_and_disclosures_are_bounded_too() {
    for open in [
        "<blockquote>",
        "<details>",
        "<nav>",
        "<div onclick=f data-x=y>",
    ] {
        let facts = facts(&nested(open, 200, 100_000));
        assert!(refused(&facts.diagnostics), "{open}");
        let copied: usize = facts.text_semantics.iter().map(|t| t.text.len()).sum();
        assert!(
            copied <= bound(100_000, facts.text_semantics.len()),
            "{open}"
        );
    }
}

fn render_text(nodes: &[BrowserRenderNode]) -> (usize, usize) {
    nodes.iter().fold((0, 0), |(bytes, records), node| {
        let (below, count) = render_text(&node.children);
        let own = node.text.as_deref().map_or(0, str::len);
        (bytes + own + below, records + 1 + count)
    })
}

#[test]
fn nested_labels_do_not_repeat_their_text_without_bound() {
    let text = 100_000;
    let tree = extract_browser_render_tree(&page(&nested("<label><b>", 200, text)));
    assert!(refused(&tree.diagnostics));
    let (bytes, records) = render_text(&tree.children);
    assert!(bytes <= bound(text, records), "{bytes}");
}

#[test]
fn an_ordinary_nested_page_is_copied_whole() {
    let words = "word ".repeat(2000);
    let facts = facts(&format!(
        "<main><article><nav><ul><li><a href=a>{words}</a></li></ul></nav></article></main>"
    ));
    assert!(facts.diagnostics.is_empty());
    let whole = words.trim_end();
    assert!(facts.navigation_groups.iter().all(|g| g.text == whole));
}

#[test]
fn a_refused_text_is_a_prefix_cut_between_characters() {
    // An odd byte first, so that the cut would fall inside a character.
    let long = format!("a{}", "é".repeat(400));
    let source = page(&format!(
        "<div id=d><!--c--><script>s</script><p>{long}</p>tail</div><p id=leaf>{long}</p>"
    ));
    let budget = ProjectionBudget::new(0);
    let outer = element(&source, "d");
    let text = budget.visible_text(outer);
    assert!(!text.is_empty() && text.len() <= FREE_BYTES);
    assert!(long.starts_with(&text));
    let raw = budget.element_text(outer);
    assert!(raw.len() <= FREE_BYTES && raw.starts_with('s'), "{raw}");
    assert!(refused(&budget.diagnostics()));
    // The first read of an element's own text is its own copy, and is free.
    // Every later one is a repeat, and is charged like any other.
    let leaf = element(&source, "leaf");
    assert_eq!(budget.visible_text(leaf), long);
    for repeat in [budget.visible_text(leaf), budget.raw_text(leaf)] {
        assert!(repeat.len() <= FREE_BYTES && long.starts_with(&repeat));
    }
}

#[test]
fn asking_whether_an_id_has_text_copies_none_of_it() {
    let long = "w".repeat(400);
    let source = page(&format!(
        "<div id=a><b>{long}</b></div><div id=blank> <b> </b><script>x</script></div>"
    ));
    let budget = ProjectionBudget::new(0);
    let index = IdTextIndex::new(&source.children, &budget);
    assert!(index.has_text("a"));
    assert!(!index.has_text("blank"));
    assert!(!index.has_text("absent"));
    assert!(budget.diagnostics().is_empty());
    assert_eq!(index.text("blank"), None);
    // Filling the cache is what is charged.
    assert!(index.text("a").expect("has text").len() <= FREE_BYTES);
    assert!(refused(&budget.diagnostics()));
}

#[test]
fn label_texts_are_charged_when_they_are_read() {
    let long = "w".repeat(400);
    let source = page(&format!("<label for=a><b>{long}</b></label>"));
    let budget = ProjectionBudget::new(0);
    let index = LabelIndex::new(&source.children, &budget);
    assert!(budget.diagnostics().is_empty());
    let (texts, cost) = index.texts("a");
    assert!(texts[0].len() <= FREE_BYTES && cost >= texts[0].len());
    assert!(refused(&budget.diagnostics()));
    assert_eq!(index.texts("absent").1, 0);
}

// ---- The property behind all of the above -------------------------------
//
// Whatever a page nests or refers to, no projection may hold more string bytes
// than a small multiple of the page. Rather than list the record types, the
// check reads every string out of each output's `Debug` form, so a field added
// tomorrow is counted without anyone remembering to.

/// Counts the bytes inside the quoted strings of what is written to it.
#[derive(Default)]
struct StringBytes {
    quoted: bool,
    escaped: bool,
    total: usize,
}

impl std::fmt::Write for StringBytes {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        for byte in text.bytes() {
            if self.escaped {
                self.escaped = false;
                self.total += 1;
            } else if byte == b'"' {
                self.quoted = !self.quoted;
            } else if self.quoted {
                self.escaped = byte == b'\\';
                self.total += usize::from(!self.escaped);
            }
        }
        Ok(())
    }
}

fn string_bytes(value: &impl std::fmt::Debug) -> usize {
    use std::fmt::Write;
    let mut bytes = StringBytes::default();
    write!(bytes, "{value:?}").expect("counting does not fail");
    bytes.total
}

/// [`string_bytes`] of a tree. `Debug` recurses, and a tree this deep needs
/// more stack than a test thread has, so each node is read with its children
/// already taken from it.
fn tree_bytes<T: std::fmt::Debug>(
    mut nodes: Vec<T>,
    children: impl Fn(&mut T) -> &mut Vec<T>,
) -> usize {
    let mut total = 0;
    while let Some(mut node) = nodes.pop() {
        nodes.append(children(&mut node));
        total += string_bytes(&node);
    }
    total
}

/// Take the shared label fields out of `facts` and count each allocation once.
/// `Debug` would count it for every label that holds a handle to it; a copy
/// made instead of a handle is a new allocation, and is counted again.
fn take_shared_label_bytes(facts: &mut BrowserDocument) -> usize {
    let mut seen = std::collections::HashMap::new();
    for label in facts.forms.iter_mut().flat_map(|form| &mut form.labels) {
        for field in [
            &mut label.control_id,
            &mut label.control_name,
            &mut label.control_type,
        ] {
            if let Some(text) = field.take() {
                seen.insert(text.as_ptr(), text);
            }
        }
    }
    seen.values().map(|text| text.len()).sum()
}

/// The most string bytes any one projection of `source` holds.
///
/// Both copy budgets are zero. They are constants, so they cannot make anything
/// grow with the page, but at their real sizes they would hide growth in any
/// page small enough to test. The parser's budget is for the formatting
/// elements it copies, which are not the projections' doing.
fn projected_bytes(source: &str) -> usize {
    let limits = HtmlParserLimits {
        max_copy_bytes: 0,
        ..HtmlParserLimits::default()
    };
    let options = HtmlParseOptions {
        limits,
        ..HtmlParseOptions::default()
    };
    let document = parse_html_with_options(source, options).expect("parses");
    let mut facts = BrowserDocument::from_document_within(&document, 0);
    let content = BrowserContentTree::from_document_within(&document, 0);
    let render = BrowserRenderTree::from_content_tree(&content);
    let shared = take_shared_label_bytes(&mut facts);
    (shared + string_bytes(&facts))
        .max(tree_bytes(content.children, |node| &mut node.children))
        .max(tree_bytes(render.children, |node| &mut node.children))
}

/// What a projection may hold for each byte of the page.
///
/// One element's text or attribute is written into many records (a control has
/// a dozen descriptors), which is a constant factor. This is above that factor
/// and below the depth of the pages here, so a copy per level does not fit.
const MULTIPLE: usize = 96;

/// Levels of nesting, or number of referrers.
const DEPTH: usize = 200;

/// The page's one large string.
const BIG: usize = 32 * 1024;

/// Every element name worth nesting.
const NAMES: &str = "a abbr acronym address applet area article aside audio b base basefont bdi \
    bdo bgsound big blink blockquote body br button canvas caption center cite code col colgroup \
    data datalist dd del details dfn dialog dir div dl dt em embed fieldset figcaption figure \
    font footer form frame frameset h1 h2 h3 head header hgroup hr html i iframe image img input \
    ins isindex kbd keygen label legend li link listing main map mark marquee math menu menuitem \
    meta meter nav nobr noembed noframes noscript object ol optgroup option output p param picture \
    plaintext pre progress q rb rp rt rtc ruby s samp script search section select slot small \
    source spacer span strike strong style sub summary sup svg table tbody td template textarea \
    tfoot th thead time title tr track tt u ul var video wbr xmp x-el";

fn assert_bounded(name: &str, source: &str) {
    let held = projected_bytes(source);
    assert!(
        held <= MULTIPLE * source.len(),
        "{name}: {held} bytes from a page of {}",
        source.len()
    );
}

#[test]
fn cwe_400_no_nesting_repeats_the_text_below_it_without_bound() {
    let leaf = "w".repeat(BIG);
    // Each name alone, then the pairs a collector searches from one to the
    // other.
    let alone = NAMES.split_whitespace().map(|name| format!("<{name}>"));
    let pairs = [
        "<details><summary>",
        "<section><h1>x</h1>",
        "<nav><h2>x</h2>",
        "<table><caption>",
        "<table><tr><td>",
        "<fieldset><legend>",
        "<select><option>o</option><object>",
        "<select><optgroup label=g><option><object>",
        "<datalist><option>",
        "<label><button>",
        "<ul><li>",
        "<ol><li>",
        "<dl><dt>",
        "<figure><figcaption>",
        "<div popover id=p>",
        "<div role=listbox><div role=option>",
        "<div role=menu><div role=menuitem>",
        "<div itemscope><div itemprop=p>",
        "<a href=x><div>",
        "<ruby><rt>",
        "<math><mi>",
        "<svg><title>",
        "<form><output>",
    ];
    for unit in alone.chain(pairs.map(String::from)) {
        let open = unit.repeat(DEPTH);
        assert_bounded(&unit, &format!("{open}{leaf}"));
        // The same with the leaf where each search looks for it.
        for inner in ["h1", "summary", "caption", "legend", "option"] {
            if unit.starts_with("<section") || unit.starts_with("<details") {
                assert_bounded(&unit, &format!("{open}<{inner}>{leaf}"));
            }
        }
    }
    // A nested search finds its target only at the bottom.
    for (outer, inner) in [
        ("<details>", "<summary>"),
        ("<section>", "<h1>"),
        ("<nav>", "<h1>"),
        ("<table><tr><td>", "<table><caption>"),
        ("<fieldset>", "<legend>"),
        ("<select><option>o</option><object>", "<select><option>"),
        ("<label>", "<input id=i><b>"),
        ("<blockquote>", "<p>"),
        ("<ul><li>", "<a href=x>"),
        ("<datalist>", "<option>"),
    ] {
        let open = outer.repeat(DEPTH);
        assert_bounded(outer, &format!("<form>{open}{inner}{leaf}"));
    }
}

#[test]
fn cwe_400_no_reference_repeats_an_attribute_without_bound() {
    let big = "v".repeat(BIG);
    let many = |unit: &str| unit.repeat(DEPTH);
    let numbered = |unit: &str| -> String {
        (0..DEPTH)
            .map(|i| unit.replace('#', &i.to_string()))
            .collect()
    };
    let pages = [
        // Labels around, or naming, one control.
        format!("{}<input id={big}>", many("<label>")),
        format!("{}<input name={big}>", many("<label>")),
        format!("{}<input type={big}>", many("<label>")),
        format!(
            "<form>{}<input id=a name={big}>",
            many("<label for=a>l</label>")
        ),
        format!("<form>{}<input id={big}>", many("<label>l")),
        // What a form, group or table says, repeated by what is in it.
        format!("<form id={big}>{}", many("<input name=q>")),
        format!("<form action={big}>{}", many("<button>b</button>")),
        format!("<form on{big}>{}", many("<input name=q>")),
        format!("<form data-{big}>{}", many("<input name=q>")),
        format!("<form><select><optgroup label={big}>{}", many("<option>o")),
        format!("<table id={big}>{}", many("<tr><td>c")),
        format!("<table><caption>{big}</caption>{}", many("<tr><td>c")),
        format!(
            "<fieldset id={big}><legend>l</legend><form>{}",
            many("<input>")
        ),
        format!(
            "<form><fieldset id=s><legend>{big}</legend>{}",
            many("<input>")
        ),
        // Things that list other things.
        format!(
            "<form><button id={big}>b</button>{}",
            many("<input required>")
        ),
        format!(
            "<form>{}<input id={big}>",
            numbered("<input id=c# required>")
        ),
        format!(
            "<div itemscope><a href={big} itemprop=\"{}\">x</a>",
            numbered("p# ")
        ),
        format!("<img usemap=#m src={big}>{}", many("<map name=m></map>")),
        // What one record takes from another with the same element and id.
        format!(
            "<body><div id=a on{big} oncontextmenu=x></div>{}",
            many("<div id=a oncontextmenu=x></div>")
        ),
        format!(
            "<body><iframe id=n class={big} onfullscreenchange=x></iframe>{}",
            many("<iframe name=n allowfullscreen></iframe>")
        ),
        format!(
            "<body><div id=t contenteditable role={big} oncopy=x onselect=x \
             oncompositionstart=x></div><form>{}",
            many("<textarea id=t></textarea>")
        ),
        // Every item that names an element repeats what it says of itself,
        // whether or not it has anything below it.
        format!(
            "<body><link id=a itemprop=p href={big}>{}",
            many("<div itemscope itemref=a></div>")
        ),
        format!(
            "<body><img id=a itemprop=\"{}\" src={big}>{}",
            numbered("p# "),
            many("<div itemscope itemref=a></div>")
        ),
        format!(
            "<body><meta id=a itemprop=p content={big}>{}",
            many("<div itemscope itemref=a></div>")
        ),
        format!("<p id=a>{big}</p>{}", many("<input aria-labelledby=a>")),
        format!(
            "<div id=p popover>x</div>{}",
            many(&format!("<button popovertarget=p>{}</button>", "b"))
        ),
        format!(
            "<datalist id=d><option value={big}></datalist><form>{}",
            many("<p>x</p>")
        ),
        format!("<base target={big}>{}", many("<a href=x>a</a>")),
        format!(
            "<base href=https://e.test/{big}/>{}",
            many("<a href=x>a</a>")
        ),
        format!(
            "<link rel=modulepreload href={big}>{}",
            many("<script type=module>import 'a'</script>")
        ),
    ];
    for page in &pages {
        assert_bounded(&page[..page.len().min(60)], page);
    }
}

// ---- Each way a repeat once got through ---------------------------------

/// The projections of `source` with no copy budget.
fn unbudgeted(source: &str) -> (BrowserDocument, BrowserContentTree) {
    let document = page(source);
    (
        BrowserDocument::from_document_within(&document, 0),
        BrowserContentTree::from_document_within(&document, 0),
    )
}

/// Every node of a content tree.
fn content_nodes(tree: &BrowserContentTree) -> Vec<&BrowserContentNode> {
    let mut nodes: Vec<&BrowserContentNode> = tree.children.iter().collect();
    let mut next = 0;
    while next < nodes.len() {
        let node = nodes[next];
        nodes.extend(&node.children);
        next += 1;
    }
    nodes
}

#[test]
fn a_summary_belongs_only_to_the_details_it_is_a_child_of() {
    let long = "w".repeat(4000);
    let source = "<details>".repeat(100) + "<summary>" + &long;
    let (facts, _) = unbudgeted(&source);
    assert_eq!(facts.disclosures.len(), 100);
    let held: usize = facts
        .disclosures
        .iter()
        .filter_map(|disclosure| disclosure.summary_text.as_deref())
        .map(str::len)
        .sum();
    assert_eq!(held, long.len(), "one disclosure has the summary");
}

#[test]
fn a_caption_belongs_only_to_the_table_it_is_a_child_of() {
    let long = "w".repeat(4000);
    let source = "<table><tr><td>".repeat(100) + "<table><caption>" + &long;
    let (facts, _) = unbudgeted(&source);
    let captions: Vec<&str> = facts
        .tables
        .iter()
        .filter_map(|table| table.caption.as_deref())
        .collect();
    assert_eq!(captions, [long.as_str()]);
    let cells: usize = facts
        .table_cells
        .iter()
        .filter_map(|cell| cell.table_caption.as_deref())
        .map(str::len)
        .sum();
    assert_eq!(cells, 0, "no other table's cells repeat it");
}

#[test]
fn a_section_heading_deep_below_is_repeated_only_within_the_budget() {
    let long = "w".repeat(4000);
    let source = "<section>".repeat(100) + "<h1>" + &long;
    let (facts, _) = unbudgeted(&source);
    let held: usize = facts
        .section_landmarks
        .iter()
        .filter_map(|landmark| landmark.heading_text.as_deref())
        .map(str::len)
        .sum();
    // The allowance of eight copies, then a prefix each.
    assert!(held <= 10 * long.len() + 100 * FREE_BYTES, "{held}");
    assert!(refused(&facts.diagnostics));
}

#[test]
fn a_legend_names_only_the_fieldset_it_is_a_child_of() {
    let long = "w".repeat(4000);
    let source = "<fieldset>".repeat(100) + "<legend>" + &long;
    let (_, content) = unbudgeted(&source);
    let named: usize = content_nodes(&content)
        .iter()
        .filter(|node| node.name.as_deref() == Some("fieldset"))
        .filter_map(|node| node.accessible_name.as_deref())
        .map(str::len)
        .sum();
    assert_eq!(named, long.len(), "one fieldset is named");
}

#[test]
fn a_select_inside_another_keeps_its_own_options() {
    let levels = 100;
    let source = "<form>".to_string() + &"<select><option>o</option><object>".repeat(levels);
    let (facts, content) = unbudgeted(&source);
    let controls = &facts.forms[0].controls;
    let options: usize = controls.iter().map(|c| c.option_items.len()).sum();
    let names: usize = controls.iter().map(|c| c.options.len()).sum();
    assert_eq!((options, names), (levels, levels));
    let listed: usize = content_nodes(&content)
        .iter()
        .map(|node| node.options.len())
        .sum();
    assert_eq!(listed, levels);
    // The selected value is looked for in the select's own options only.
    let source = "<form><select><object><select><option selected>inner</select></object>\
                  <option>outer</select>";
    let (facts, _) = unbudgeted(source);
    assert_eq!(facts.forms[0].controls[0].selected_options, ["outer"]);
}

#[test]
fn labels_share_their_controls_attributes_and_never_shorten_them() {
    let long = "v".repeat(4000);
    let source = "<form>".to_string()
        + &"<label>l".repeat(100)
        + &format!("<input id={long} name={long} type={long}>");
    let (facts, _) = unbudgeted(&source);
    let labels = &facts.forms[0].labels;
    assert_eq!(labels.len(), 100);
    type Field = fn(&BrowserFormLabel) -> &Option<std::sync::Arc<str>>;
    let fields: [Field; 3] = [
        |label| &label.control_id,
        |label| &label.control_name,
        |label| &label.control_type,
    ];
    for field in fields {
        let first = field(&labels[0]).as_ref().expect("given");
        assert_eq!(&**first, long);
        for label in labels {
            let handle = field(label).as_ref().expect("given");
            assert!(std::sync::Arc::ptr_eq(first, handle), "one allocation");
        }
    }
}

#[test]
fn a_groups_label_and_a_properties_value_are_not_free_to_repeat() {
    let long = "v".repeat(4000);
    let (facts, _) = unbudgeted(&format!(
        "<form><select><optgroup label={long}>{}",
        "<option>o".repeat(100)
    ));
    let held: usize = facts.forms[0].controls[0]
        .option_items
        .iter()
        .filter_map(|option| option.group_label.as_deref())
        .map(str::len)
        .sum();
    assert_eq!(held, 100 * FREE_BYTES);

    let names: String = (0..100).map(|i| format!("p{i} ")).collect();
    let (facts, _) = unbudgeted(&format!(
        "<div itemscope><a href={long} itemprop=\"{names}\">x</a></div>"
    ));
    let properties = &facts.structured_items[0].properties;
    assert_eq!(properties[0].value_url.as_deref(), Some(long.as_str()));
    // A further name has the whole URL or none: a shortened URL is another one.
    assert!(properties[1..]
        .iter()
        .all(|property| property.value_url.is_none()));
    assert!(refused(&facts.diagnostics));
}

#[test]
fn every_control_listing_every_submitter_is_charged() {
    let source = "<form>".to_string()
        + &"<button id=submitter formnovalidate>b</button>".repeat(100)
        + &"<input required>".repeat(100);
    let (facts, _) = unbudgeted(&source);
    let descriptors = &facts.form_validation_descriptors;
    assert!(descriptors.iter().all(|d| d.submitter_ids.is_empty()));
    // What kind of candidate a control is does not depend on the budget.
    assert!(descriptors
        .iter()
        .any(|d| d.validation_kind == "submitter-novalidate-candidate"));
    assert!(refused(&facts.diagnostics));
}

#[test]
fn a_reference_is_cut_between_characters() {
    let budget = ProjectionBudget::new(0);
    let long = format!("a{}", "é".repeat(400));
    let cut = budget.string(&long);
    assert!(cut.len() <= FREE_BYTES && cut.len() > FREE_BYTES - 2);
    assert!(long.starts_with(&cut));
    assert_eq!(budget.string("short"), "short");
}

// ---- Form values are whole or declared missing ---------------------------

fn value_lost(diagnostics: &[ParserDiagnostic]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code == FORM_VALUE_UNAVAILABLE)
}

#[test]
fn form_values_are_whole_with_nothing_left_in_the_budget() {
    let long = "w".repeat(4000);
    // Markup inside an option or output does not make its text anyone else's.
    let source = "<form>".to_string()
        + &"<fieldset><label>l".repeat(50)
        + &format!(
            "<textarea name=t>{long}</textarea>\
             <select name=s><option><b>{long}</b></select>\
             <output name=o><i>{long}</i></output>\
             <input name=i value={long}>"
        );
    let (facts, content) = unbudgeted(&source);
    assert!(!value_lost(&facts.diagnostics));
    assert!(!value_lost(&content.diagnostics));
    let controls = &facts.forms[0].controls;
    let value = |name: &str| {
        let control = controls.iter().find(|c| c.name.as_deref() == Some(name));
        control.expect("the control is there").value.as_deref()
    };
    for name in ["t", "s", "o", "i"] {
        assert_eq!(value(name), Some(long.as_str()), "{name}");
    }
    let option = &controls[1].option_items[0];
    assert_eq!((&option.value, &option.text), (&long, &long));
    assert_eq!(controls[0].submission_values, [long.as_str()]);
    assert_eq!(controls[1].submission_values, [long.as_str()]);
    for node in content_nodes(&content) {
        if matches!(node.name.as_deref(), Some("textarea" | "option" | "output")) {
            assert_eq!(node.value.as_deref(), Some(long.as_str()));
        }
    }
}

#[test]
fn a_value_that_cannot_be_given_whole_is_empty_and_says_so() {
    let long = "w".repeat(4000);
    // The outer option's text holds the inner one's.
    let source = format!(
        "<form><select name=s><option label=other><object>\
         <select><option>{long}</select></object></select>"
    );
    let (facts, content) = unbudgeted(&source);
    assert!(value_lost(&facts.diagnostics));
    assert!(value_lost(&content.diagnostics));
    assert!(refused(&facts.diagnostics));
    let outer = &facts.forms[0].controls[0];
    // Neither a prefix nor the label in its place.
    assert_eq!(outer.option_items[0].value, "");
    assert_eq!(outer.option_items[0].text, "");
    assert_eq!(facts.forms[0].controls[1].option_items[0].value, long);
}

#[test]
fn a_forms_controls_are_all_kept_however_long_its_action() {
    let long = "a".repeat(4000);
    let source = format!(
        "<form action={long}>{}",
        "<input name=q value=v>".repeat(100)
    );
    let (facts, _) = unbudgeted(&source);
    assert_eq!(facts.forms[0].controls.len(), 100);
    assert!(facts.forms[0].controls.iter().all(|c| c.successful));
    // What repeats the action is what gives way.
    assert!(facts.form_submission_descriptors.is_empty());
    assert!(refused(&facts.diagnostics));
}

#[test]
fn a_childless_element_named_by_many_items_is_charged_for_its_own_attributes() {
    let long = "v".repeat(16_000);
    let source = format!("<body><link id=a itemprop=\"p q\" href={long}>")
        + &"<div itemscope itemref=a></div>".repeat(2000);
    let facts = extract_browser_document(&page(&source));
    assert!(refused(&facts.diagnostics));
    assert_eq!(facts.structured_items.len(), 2000);
    let held: usize = facts
        .structured_items
        .iter()
        .flat_map(|item| &item.properties)
        .filter_map(|property| property.value.as_deref())
        .map(str::len)
        .sum();
    // What the budget allows, far less than one copy per item.
    assert!(held <= 4 << 20, "{held} bytes of values");
    assert!(held >= long.len(), "the first references still have theirs");
}

#[test]
fn each_item_that_names_a_link_is_charged_for_the_base_it_resolves_against() {
    // Short enough to fit once, long enough that 2000 copies do not.
    let source = format!("<head><base href=\"{}\"></head>", long_base())
        + "<body><a id=a itemprop=p href=x>y</a>"
        + &"<div itemscope itemref=a></div>".repeat(2000);
    let facts = extract_browser_document(&page(&source));
    assert!(refused(&facts.diagnostics));
    let held: usize = facts
        .structured_items
        .iter()
        .flat_map(|item| &item.properties)
        .filter_map(|property| property.resolved_value_url.as_deref())
        .map(str::len)
        .sum();
    assert!(held > 0, "the first references are still resolved");
    assert!(held <= 4 << 20, "{held} bytes of resolved URLs");
}

// ---- Spans are held to the standard's limits ------------------------------

fn cells_of(source: &str) -> Vec<(usize, usize)> {
    facts(source)
        .table_cells
        .iter()
        .map(|cell| (cell.row_index, cell.column_index))
        .collect()
}

#[test]
fn a_column_span_is_held_to_a_thousand_however_long_the_number() {
    // Too large to allocate for, one past `usize`, and far past it.
    for huge in ["200000000", "18446744073709551616", &"9".repeat(400)] {
        let source = format!(
            "<table><colgroup span={huge}></colgroup><colgroup><col span={huge}></colgroup>\
             <col span={huge}><tr><td colspan={huge} rowspan={huge}>a<td colspan={huge}>b\
             <tr><td>c</table>"
        );
        assert_eq!(cells_of(&source), [(1, 1), (1, 1001), (2, 1001)]);
        let summary = facts(&source);
        assert_eq!(summary.tables[0].column_count, 2000);
        assert_eq!(summary.tables[0].column_hint_count, 3000);
    }
}

#[test]
fn a_span_is_read_as_the_standard_reads_a_number() {
    for (written, columns) in [
        ("\" +3px\"", 3),
        ("1000", 1000),
        ("1001", 1000),
        ("0", 1),
        ("-3", 1),
        ("x", 1),
        ("\"\"", 1),
    ] {
        let source = format!("<table><tr><td colspan={written}>a<td>b</table>");
        assert_eq!(cells_of(&source), [(1, 1), (1, 1 + columns)], "{written}");
    }
}

#[test]
fn a_row_span_is_held_to_its_limit_and_zero_counts_as_one() {
    let rows = "<tr><td>x".repeat(65_534);
    let source = format!("<table><tr><td rowspan=99999999999999999999>a<td rowspan=0>b{rows}");
    let cells = cells_of(&source);
    // The first cell holds column one until row 65 535, which is free again.
    assert_eq!(cells[2], (2, 2), "a zero row span ends with its row");
    assert_eq!(cells[cells.len() - 2], (65_534, 2));
    assert_eq!(cells[cells.len() - 1], (65_535, 1));
}

// ---- Records joined by element and id -------------------------------------

#[test]
fn records_that_share_an_element_and_id_take_the_first_handlers_and_are_listed_once() {
    let summary = facts(
        "<body ondrag=b oncontextmenu=b onscroll=b onselect=b oncopy=b onfullscreenchange=b>\
         <div id=a ondragstart=x oncontextmenu=x onscroll=x onselect=x></div>\
         <div id=a ondragend=y oncontextmenu=y onscroll=y onselect=y></div>\
         <div id=g draggable=true></div><div id=g draggable=true></div>\
         <textarea id=t onselect=s oncopy=c oncompositionstart=i></textarea>\
         <textarea id=t onselect=s2 oncopy=c2 oncompositionstart=i2></textarea>",
    );
    let of_a: Vec<&[String]> = summary
        .drag_drop_descriptors
        .iter()
        .filter(|descriptor| descriptor.id.as_deref() == Some("a"))
        .map(|descriptor| descriptor.drag_handlers.as_slice())
        .collect();
    // Both divs are interactive, and both take the first one's handlers.
    assert_eq!(of_a, [["ondragstart"], ["ondragstart"]]);
    for (kind, keys) in [
        (
            "selection",
            keys(&summary.selection_interaction_descriptors, |d| {
                (&d.element, &d.id)
            }),
        ),
        (
            "context menu",
            keys(&summary.context_menu_interaction_descriptors, |d| {
                (&d.element, &d.id)
            }),
        ),
    ] {
        // The body's handlers are reported only where the source allows it.
        assert!(
            keys.contains(&("div".to_string(), Some("a".to_string()))),
            "{kind}"
        );
    }
}

fn keys<D>(
    descriptors: &[D],
    key: impl Fn(&D) -> (&String, &Option<String>),
) -> Vec<(String, Option<String>)> {
    descriptors
        .iter()
        .map(|descriptor| {
            let (element, id) = key(descriptor);
            (element.clone(), id.clone())
        })
        .collect()
}

#[test]
fn repeated_area_shapes_and_item_roles_are_each_listed_once_in_order() {
    let summary = facts(
        "<map name=m><area shape=circle><area shape=poly><area shape=circle></map>\
         <ul role=listbox><li role=option>a<li role=treeitem>b<li role=option>c</ul>",
    );
    assert_eq!(
        summary.image_map_descriptors[0].area_shapes,
        ["circle", "poly"]
    );
    for collection in &summary.aria_collection_descriptors {
        let mut once = collection.item_roles.clone();
        once.dedup();
        assert_eq!(once, collection.item_roles);
    }
}

/// Start tags are stopped before the limit, so the cut over the finished tree
/// is a backstop. It is given a tree no token built: one that is too deep, and
/// one that only becomes so when `html` and `body` are put around it.
#[test]
fn a_tree_that_is_too_deep_when_finished_is_cut_and_ends_the_document() {
    let nested = |levels: usize| {
        (1..levels).fold(Node::element("div", Vec::new()), |child, _| {
            let mut parent = Node::element("div", Vec::new());
            parent.children_mut().expect("an element").push(child);
            parent
        })
    };
    // 20 levels are cut by the tree walk; 8 fit until the shell adds two.
    for levels in [20, 8] {
        let mut parser = crate::HtmlParser::with_options(crate::HtmlParseOptions {
            limits: crate::HtmlParserLimits {
                max_tree_depth: 8,
                ..crate::HtmlParserLimits::default()
            },
            ..crate::HtmlParseOptions::default()
        });
        parser.document.push_child(nested(levels));
        let document = parser.parse_tokens([]);
        assert!(crate::depth::cut(&mut document.children.clone(), 7));
        assert!(!crate::depth::cut(&mut document.children.clone(), 8));
        assert!(parser.halted);
        let codes: Vec<&str> = parser
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code.as_str())
            .collect();
        assert_eq!(codes, ["tree-depth-limit"], "{levels}");
    }
}

/// The same backstop with a diagnostic list that has no room at all: the cut is
/// still reported, once, however often the parser is finished again.
#[test]
fn a_cut_of_a_finished_tree_is_reported_when_the_diagnostic_list_is_full() {
    let mut parser = crate::HtmlParser::with_options(crate::HtmlParseOptions {
        limits: crate::HtmlParserLimits {
            max_tree_depth: 8,
            max_diagnostics: 0,
            ..crate::HtmlParserLimits::default()
        },
        ..crate::HtmlParseOptions::default()
    });
    for _ in 0..2 {
        let deep = (1..20).fold(Node::element("div", Vec::new()), |child, _| {
            let mut parent = Node::element("div", Vec::new());
            parent.children_mut().expect("an element").push(child);
            parent
        });
        parser.document.push_child(deep);
        let document = parser.parse_tokens([]);
        assert!(!crate::depth::cut(&mut document.children.clone(), 8));
        let codes: Vec<&str> = parser
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code.as_str())
            .collect();
        assert_eq!(codes, ["tree-depth-limit"]);
    }
}
