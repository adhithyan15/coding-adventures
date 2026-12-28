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
    let text = budget.visible_text(&outer.children);
    assert!(!text.is_empty() && text.len() <= FREE_BYTES);
    assert!(long.starts_with(&text));
    let raw = budget.element_text(outer);
    assert!(raw.len() <= FREE_BYTES && raw.starts_with('s'), "{raw}");
    assert!(refused(&budget.diagnostics()));
    // The first read of an element's own text is its own copy, and is free.
    // Every later one is a repeat, and is charged like any other.
    let leaf = element(&source, "leaf");
    assert_eq!(budget.visible_text(&leaf.children), long);
    for repeat in [budget.visible_text(&leaf.children), budget.raw_text(leaf)] {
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
