//! # The second side of each projection guard
//!
//! A browser projection is mostly a chain of small guards: "if the script has a
//! `src` it is external", "if the range is `aria-disabled` it cannot scroll".
//! The other test files show one side of most of them. Each test here shows
//! the side they did not, with the smallest document that takes it, and states
//! what the projection must then say.
//!
//! Everything goes through `parse_browser_document`, the public door, so these
//! tests describe what a consumer sees and not how the guard is written.

use coding_adventures_html_parser::{parse_browser_document, BrowserDocument};

fn document(html: &str) -> BrowserDocument {
    parse_browser_document(html).expect("the document parses")
}

fn has(reasons: &[String], reason: &str) -> bool {
    reasons.iter().any(|found| found == reason)
}

/// A script fetched from elsewhere is "external" even when it also has inline
/// text, and a data block is never executable.
#[test]
fn scripts_say_where_they_run_from_and_whether_they_can() {
    let parsed = document(
        "<script src=a.js>localStorage.x = new Worker('w.js')</script>\
         <script type=application/ld+json>localStorage; new Worker('w')</script>\
         <script type=application/ld+json>import x from 'y'</script>\
         <script type=module>start()</script>",
    );
    assert_eq!(
        parsed.script_storage_access_descriptors[0].execution_kind,
        "external"
    );
    assert_eq!(
        parsed.script_worker_messaging_descriptors[0].execution_kind,
        "external"
    );
    assert!(has(
        &parsed.script_storage_access_descriptors[1].storage_block_reasons,
        "non-executable-script-type"
    ));
    assert!(has(
        &parsed.script_worker_messaging_descriptors[1].messaging_block_reasons,
        "non-executable-script-type"
    ));
    let graphs = &parsed.script_module_graph_descriptors;
    assert!(graphs.iter().any(|graph| has(
        &graph.module_graph_block_reasons,
        "non-executable-script-type"
    )));
    assert!(graphs
        .iter()
        .any(|graph| graph.module_graph_kind == "module-entry"));
}

/// Text semantics and text flow: an edit known only by its date, a
/// preformatted block, and a description list with no term.
#[test]
fn text_kinds_fall_to_their_later_rungs() {
    let parsed = document(
        "<span datetime=x></span><ins datetime=2020-01-01>new</ins>\
         <pre>a  b</pre><dl><dd>only</dd></dl>\
         <pre><span>inner  words</span></pre>",
    );
    assert!(parsed
        .text_semantic_descriptors
        .iter()
        .any(|d| d.semantic_kind == "edit"));
    assert!(parsed
        .text_flow_descriptors
        .iter()
        .any(|d| d.flow_kind == "preformatted"));
    assert!(parsed
        .text_flow_descriptors
        .iter()
        .any(|d| has(&d.flow_block_reasons, "missing-description-terms")));
}

/// An element with only a `tabindex`, only `spellcheck` or only a `command` is
/// still something a reader can act on.
#[test]
fn a_single_attribute_makes_an_element_interactive() {
    for attribute in ["tabindex=0", "spellcheck=false", "command=show-modal"] {
        let parsed = document(&format!("<div {attribute}>x</div>"));
        assert_eq!(parsed.interactive_elements.len(), 1, "{attribute}");
    }
}

/// Navigation groups and landmarks that are named by content only.
#[test]
fn navigation_and_landmarks_report_what_is_missing() {
    let parsed = document(
        "<nav aria-label=a><p></p></nav><ul role=navigation><li><a href=/>h</a></li></ul>\
         <header>h</header><aside><h2>Title</h2></aside><nav></nav>",
    );
    let aside = parsed
        .section_landmark_descriptors
        .iter()
        .find(|d| d.element == "aside")
        .expect("the aside is a landmark");
    assert!(!has(
        &aside.landmark_block_reasons,
        "landmark-missing-label-or-heading"
    ));
    assert!(parsed
        .navigation_group_descriptors
        .iter()
        .any(|d| !has(&d.navigation_block_reasons, "empty-navigation-group")));
}

/// What a command element does when its target is a popover, or when it is
/// only a link.
#[test]
fn activation_names_its_target() {
    let parsed = document(
        "<div id=p popover>x</div><button commandfor=p>a</button>\
         <a href=/x role=button>b</a><button popovertarget=p>c</button>",
    );
    let targets: Vec<&str> = parsed
        .activation_descriptors
        .iter()
        .map(|d| d.target_kind.as_str())
        .collect();
    assert_eq!(targets, ["popover", "navigation", "popover"]);
    assert_eq!(
        parsed.activation_descriptors[1].activation_kind,
        "navigation"
    );
}

/// A negative `tabindex` on something not otherwise focusable can still be
/// focused by script; a `commandfor` alone is keyboard-reachable state.
#[test]
fn focus_and_keyboard_facts_from_one_attribute() {
    let parsed = document(
        "<div tabindex=-1 id=a>a</div><div commandfor=x id=b>b</div>\
         <div aria-controls=x id=c>c</div>",
    );
    assert!(parsed.focus_navigation_descriptors[0].programmatic_focus);
    assert!(parsed
        .keyboard_interaction_descriptors
        .iter()
        .any(|d| d.id.as_deref() == Some("b") && d.keyboard_kind == "command"));
}

/// Handlers on elements that are not otherwise interactive still produce
/// drag, selection, context-menu and pointer facts.
#[test]
fn event_only_elements_are_described() {
    let parsed = document(
        "<body><p ondragstart=x() id=d>d</p><p onselectionchange=x() id=s>s</p>\
         <p oncontextmenu=x() id=c>c</p>\
         <button inert ondragstart=x() onpointerdown=x() id=i>i</button>",
    );
    assert!(parsed
        .drag_drop_descriptors
        .iter()
        .any(|d| d.id.as_deref() == Some("d")));
    assert!(parsed
        .selection_interaction_descriptors
        .iter()
        .any(|d| d.id.as_deref() == Some("s")));
    assert!(parsed
        .context_menu_interaction_descriptors
        .iter()
        .any(|d| d.id.as_deref() == Some("c")));
    assert!(parsed
        .drag_drop_descriptors
        .iter()
        .any(|d| has(&d.drag_block_reasons, "inert")));
    assert!(parsed
        .pointer_interaction_descriptors
        .iter()
        .any(|d| has(&d.pointer_block_reasons, "inert")));
}

/// Popovers, menus and fullscreen changes.
#[test]
fn popover_menu_and_fullscreen_kinds() {
    let parsed = document(
        "<button popovertarget=p aria-haspopup=menu id=a>a</button>\
         <button popovertarget=p id=b>b</button>\
         <div id=p popover>p</div>\
         <iframe allowfullscreen onfullscreenchange=x()></iframe>\
         <video onfullscreenchange=x() allowfullscreen></video>\
         <div aria-haspopup=menu id=m>m</div>",
    );
    assert!(parsed
        .context_menu_interaction_descriptors
        .iter()
        .any(|d| d.context_menu_kind == "menu-invoker"));
    assert!(parsed
        .fullscreen_interaction_descriptors
        .iter()
        .any(|d| d.fullscreen_kind == "fullscreen-policy-change"));
    assert!(parsed
        .popover_descriptors
        .iter()
        .any(|d| d.id.as_deref() == Some("p")));
}

/// Scroll ranges, collections and value ranges under `aria-disabled` or with
/// only some of their values.
#[test]
fn aria_ranges_and_collections() {
    let parsed = document(
        "<div role=scrollbar aria-disabled=true aria-valuenow=1 aria-valuemax=2>x</div>\
         <div role=slider aria-valuenow=1>y</div>\
         <ul role=listbox><li role=option aria-selected=true>a</li>\
             <li role=option aria-selected=true>b</li></ul>\
         <div role=tree><div role=group><div role=treeitem>t</div></div>\
             <div role=listbox><div role=option>n</div></div></div>",
    );
    assert!(parsed
        .scroll_interaction_descriptors
        .iter()
        .any(|d| has(&d.scroll_block_reasons, "aria-disabled")));
    assert!(!parsed.aria_ranges.is_empty());
    assert!(parsed.aria_ranges.iter().all(|r| !r.range_value_complete));
    assert!(parsed
        .aria_collection_descriptors
        .iter()
        .any(|d| d.selection_mode == "multiple"));
}

/// Empty text nodes, inline elements with nothing in them, and an `option`
/// that is only a label.
#[test]
fn empty_content_is_left_out() {
    let parsed = document(
        "<span></span><select><option label=Named></option></select>\
         <label></label><div> <span> </span> </div>",
    );
    assert!(parsed.body_text.is_empty() || parsed.body_text == "Named");
}

/// Component facts: slots and parts.
#[test]
fn component_facts_from_slots_and_parts() {
    let parsed = document(
        "<div slot=a is=x-y></div><div exportparts=a></div>\
         <x-y exportparts=b part=c></x-y><slot name=n></slot>",
    );
    assert!(parsed.slot_descriptors.iter().any(|d| d.custom_element));
    assert!(parsed
        .component_hydration_descriptors
        .iter()
        .any(|d| d.hydration_kind == "exported-parts"));
}

/// Global state from `spellcheck` alone.
#[test]
fn global_state_from_one_attribute() {
    let parsed = document("<div spellcheck=true>x</div>");
    assert_eq!(parsed.global_state_descriptors.len(), 1);
}

/// ARIA relations and names that point at nothing, or at the same thing twice.
#[test]
fn aria_names_and_relations_that_do_not_resolve() {
    let parsed = document(
        "<div id=a aria-errormessage=missing>a</div><div id=b aria-flowto='m m'>b</div>\
         <p id=t>text</p><div id=c aria-details='t t'>c</div>\
         <div id=d aria-labelledby=missing aria-label=''>d</div>\
         <div id=e aria-describedby=missing aria-description=''>e</div>",
    );
    let relations = &parsed.aria_relation_descriptors;
    assert_eq!(relations[0].unresolved_relation_targets, ["missing"]);
    assert_eq!(relations[1].unresolved_relation_targets, ["m"]);
    assert_eq!(relations[2].details_text, ["text"]);
    let name = &parsed.aria_name_descriptors[0];
    assert_eq!(name.name_source, "unresolved-aria-labelledby");
    assert!(has(&name.name_block_reasons, "empty-name"));
    let description = &parsed.aria_description_descriptors[0];
    assert_eq!(
        description.description_source,
        "unresolved-aria-describedby"
    );
    assert!(has(
        &description.description_block_reasons,
        "empty-description"
    ));
}

/// A frame that only allows fullscreen still carries a fetch policy.
#[test]
fn fetch_policy_from_fullscreen_alone() {
    let parsed = document("<iframe allowfullscreen></iframe>");
    assert_eq!(parsed.fetch_policy_descriptors.len(), 1);
}

/// Enumerated attributes keep unknown values out.
#[test]
fn enumerated_global_attributes() {
    let parsed =
        document("<div draggable=false spellcheck=maybe translate=maybe tabindex=0>x</div>");
    let element = &parsed.interactive_elements[0];
    assert_eq!(element.draggable.as_deref(), Some("false"));
}

/// A repeated `itemref` contributes its properties once.
#[test]
fn a_repeated_itemref_is_read_once() {
    let parsed = document("<div itemscope itemref='p p'></div><p id=p itemprop=name>n</p>");
    assert_eq!(parsed.structured_items[0].properties.len(), 1);
}

/// Form facts: barred and disabled controls, a control that cannot be reset,
/// labels for measurements without ids, nested fieldsets.
#[test]
fn form_control_facts() {
    let parsed = document(
        "<form><fieldset disabled><fieldset><input name=a readonly required></fieldset>\
         </fieldset><output name=o></output><textarea name=t pattern=x></textarea>\
         <meter></meter><label for=nothing>n</label>\
         <input type=hidden readonly disabled><button disabled>b</button></form>",
    );
    assert!(parsed
        .form_reset_descriptors
        .iter()
        .any(|d| has(&d.reset_block_reasons, "disabled")));
    assert!(parsed
        .form_validation_descriptors
        .iter()
        .any(|d| has(&d.validation_block_reasons, "validation-barred:disabled")));
}

/// Table shapes: overlapping row spans, rows inside a nested wrapper and a
/// column group with no spans.
#[test]
fn table_shapes() {
    let parsed = document(
        "<table><colgroup></colgroup><col span=2><tr><td rowspan=3 colspan=2>a</td>\
         <td rowspan=2>b</td></tr><tr><td rowspan=2 colspan=3>c</td></tr>\
         <tr><td><table><tr><td>in</td></tr></table></td></tr></table>",
    );
    assert!(!parsed.table_cells.is_empty());
    assert!(!parsed.tables.is_empty());
}

/// Where an activation goes when the earlier answers do not apply: a
/// disclosure that is not a dialog, a popover target that does not exist, and
/// buttons that only belong to, or post like, a form.
#[test]
fn activation_falls_through_to_later_targets() {
    let parsed = document(
        "<details id=d></details><button commandfor=d>a</button>\
         <button popovertarget=nowhere>b</button>\
         <button type=button form=f aria-pressed=true>c</button>\
         <button formaction=/x aria-pressed=true>d</button>",
    );
    let targets: Vec<&str> = parsed
        .activation_descriptors
        .iter()
        .map(|d| d.target_kind.as_str())
        .collect();
    assert_eq!(targets, ["disclosure", "popover-target", "form", "form"]);
}

/// Two checked options make a collection multi-select, a range that is not
/// disabled gives no such reason, and two ids with the same text are listed
/// once.
#[test]
fn collections_ranges_and_repeated_reference_text() {
    let parsed = document(
        "<ul role=listbox><li role=option aria-checked=true>a</li>\
             <li role=option aria-checked=true>b</li></ul>\
         <div role=slider aria-valuenow=1 onscroll=x()>s</div>\
         <p id=a>same</p><p id=b>same</p><div aria-details='a b'>x</div>",
    );
    assert_eq!(
        parsed.aria_collection_descriptors[0].selection_mode,
        "multiple"
    );
    assert!(!parsed.scroll_interaction_descriptors.is_empty());
    assert!(parsed
        .scroll_interaction_descriptors
        .iter()
        .all(|d| !has(&d.scroll_block_reasons, "aria-disabled")));
    assert_eq!(parsed.aria_relation_descriptors[0].details_text, ["same"]);
}

/// Empty names and descriptions make no descriptor, a slot is an outlet, and a
/// `data-` value that only starts like JSON is still listed.
#[test]
fn empty_names_slots_and_half_json() {
    let parsed = document(
        "<div aria-label=''>a</div><div aria-description=''>b</div>\
         <slot></slot><div data-a='{x'>c</div>",
    );
    assert!(parsed.aria_name_descriptors.is_empty());
    assert!(parsed.aria_description_descriptors.is_empty());
    assert!(parsed
        .component_hydration_descriptors
        .iter()
        .any(|d| d.hydration_kind == "slot-outlet"));
    assert_eq!(parsed.data_attribute_descriptors.len(), 1);
}

/// A label inside a label, and a label with no text at all.
#[test]
fn nested_and_empty_form_labels() {
    let parsed = document(
        "<form><label>outer <label>inner <input></label></label>\
         <label><input></label></form>",
    );
    assert_eq!(parsed.forms[0].controls.len(), 2);
}

/// A scrollbar that says nothing about being disabled is not blocked for it.
#[test]
fn an_enabled_scrollbar_can_scroll() {
    let parsed = document("<div role=scrollbar aria-valuenow=1 aria-controls=x>s</div>");
    assert!(!parsed.scroll_interaction_descriptors.is_empty());
    assert!(parsed
        .scroll_interaction_descriptors
        .iter()
        .all(|d| !d.scroll_blocked));
}

/// A navigation whose only item has no text is not an empty group.
#[test]
fn a_navigation_group_with_a_textless_item_is_not_empty() {
    let parsed = document("<ul role=navigation><li></li></ul>");
    let group = &parsed.navigation_group_descriptors[0];
    assert_eq!(group.item_count, 1);
    assert!(!has(
        &group.navigation_block_reasons,
        "empty-navigation-group"
    ));
}

/// A control that cannot be focused is not focusable by script either, unless
/// its `tabindex` is negative.
#[test]
fn a_disabled_control_with_a_tab_order_takes_no_focus() {
    let parsed = document("<button disabled tabindex=1>b</button>");
    assert!(!parsed.focus_navigation_descriptors[0].programmatic_focus);
    assert!(!parsed.keyboard_interaction_descriptors[0].programmatic_focus);
}

/// A reference that resolves to nothing is reported, but an authored label or
/// description still gives the element one.
#[test]
fn an_authored_name_covers_an_unresolved_reference() {
    let parsed = document(
        "<div id=d aria-labelledby=missing aria-label=Name>d</div>\
         <div id=e aria-describedby=missing aria-description=Text>e</div>",
    );
    assert!(!has(
        &parsed.aria_name_descriptors[0].name_block_reasons,
        "empty-name"
    ));
    assert!(!has(
        &parsed.aria_description_descriptors[0].description_block_reasons,
        "empty-description"
    ));
}

/// A `template` among a column group's children adds no column.
#[test]
fn a_template_in_a_column_group_is_not_a_column() {
    let parsed =
        document("<table><colgroup><col><template></template></colgroup><tr><td>a</table>");
    assert_eq!(parsed.tables[0].column_count, 1);
}

/// A blank slot name, and an empty one.
#[test]
fn empty_and_blank_slot_names() {
    let parsed = document("<slot name=''></slot><slot name=' '></slot>");
    assert!(parsed
        .slot_descriptors
        .iter()
        .any(|d| has(&d.slot_block_reasons, "blank-slot-name")));
}
