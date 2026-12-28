//! The projection's small predicates, one rule at a time.
//!
//! Each record is first projected from real markup and then changed one field
//! at a time, so that a test can say which single fact decides an answer, even
//! for combinations that no one page produces together.

use std::collections::HashMap;

use dom_core::{Document, Element, Node};

use crate::projection::{self, IdTextIndex, ProjectionBudget};
use crate::*;

fn page(source: &str) -> Document {
    parse_html(source).expect("parses")
}

fn facts(source: &str) -> BrowserDocument {
    extract_browser_document(&page(source))
}

fn element<'a>(document: &'a Document, name: &str) -> &'a Element {
    projection::elements(&document.children)
        .find(|element| element.name == name)
        .expect("the page has the element")
}

fn interactive(source: &str) -> BrowserInteractiveElement {
    facts(source).interactive_elements.remove(0)
}

fn control(source: &str) -> (BrowserForm, BrowserFormControl) {
    let form = facts(source).forms.remove(0);
    let control = form.controls[0].clone();
    (form, control)
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[test]
fn each_kind_of_policy_metadata_alone_makes_a_policy_descriptor() {
    for meta in [
        "name=viewport content=a",
        "name=description content=a",
        "name=application-name content=a",
        "name=referrer content=a",
        "name=robots content=a",
        "name=color-scheme content=a",
        "name=theme-color content=a",
        "http-equiv=content-security-policy content=a",
        "http-equiv=permissions-policy content=a",
        "http-equiv=origin-trial content=a",
        "http-equiv=accept-ch content=a",
        "http-equiv=x-dns-prefetch-control content=on",
        "http-equiv=refresh content=1",
    ] {
        let facts = facts(&format!("<head><meta {meta}></head>"));
        assert_eq!(facts.document_policy_descriptors.len(), 1, "{meta}");
    }
    assert!(facts("<head><meta name=other content=a></head>")
        .document_policy_descriptors
        .is_empty());
}

#[test]
fn the_first_of_repeated_metadata_wins() {
    let meta = |key: &str| format!("<meta {key} content=1><meta {key} content=2>");
    let facts = facts(&format!(
        "<head>{}{}{}{}{}{}{}<link rel=canonical href=/1><link rel=canonical href=/2>\
         <link rel=manifest href=/1><link rel=manifest href=/2></head>",
        meta("name=viewport"),
        meta("name=description"),
        meta("name=application-name"),
        meta("name=referrer"),
        meta("name=robots"),
        meta("name=color-scheme"),
        meta("http-equiv=refresh"),
    ));
    let metadata = facts.metadata;
    for value in [
        metadata.viewport,
        metadata.description,
        metadata.application_name,
        metadata.referrer_policy,
        metadata.robots,
        metadata.color_scheme,
    ] {
        assert_eq!(value.as_deref(), Some("1"));
    }
    assert_eq!(metadata.canonical_url.as_deref(), Some("/1"));
    assert_eq!(metadata.manifest_url.as_deref(), Some("/1"));
    assert_eq!(metadata.refresh.and_then(|r| r.delay).as_deref(), Some("1"));
}

#[test]
fn any_one_navigation_attribute_makes_a_navigation_target() {
    for attribute in [
        "target=a",
        "rel=a",
        "download",
        "ping=a",
        "attributionsrc=a",
        "hreflang=a",
        "type=a",
        "referrerpolicy=a",
    ] {
        let facts = facts(&format!("<a href=x {attribute}>y</a>"));
        assert_eq!(facts.navigation_target_descriptors.len(), 1, "{attribute}");
    }
    assert!(facts("<a href=x>y</a>")
        .navigation_target_descriptors
        .is_empty());
}

#[test]
fn an_autofill_kind_is_named_by_the_first_rule_that_applies() {
    let (form, mut control) = control("<form><input name=a></form>");
    let kind =
        |control: &BrowserFormControl| browser_form_autofill_kind(&form, control, None, false, &[]);
    control.autocomplete_tokens = strings(&["off"]);
    assert_eq!(kind(&control), "autocomplete-off");
    control.autocomplete_tokens.clear();
    assert_eq!(kind(&control), "text-entry-autofill");
    control.control_type = "select".into();
    assert_eq!(kind(&control), "choice-autofill");
    control.control_type = "hidden".into();
    assert_eq!(kind(&control), "hidden-autofill-metadata");
    control.control_type = "button".into();
    assert_eq!(kind(&control), "autofill-metadata");
    control.readonly = true;
    assert!(!browser_form_autofill_block_reasons(&form, &control).contains(&"readonly".to_string()));
    control.name = Some("tel".into());
    assert!(browser_form_common_autofill_name(&control));
    assert!(!browser_autofill_token_is_field("section-blue"));
}

#[test]
fn a_form_control_kind_follows_its_type_then_its_success() {
    let (_, mut control) = control("<form><input name=a></form>");
    for (kind, control_type, successful) in [
        ("hidden-control", "hidden", false),
        ("output-control", "output", false),
        ("successful-control", "text", true),
        ("form-control", "text", false),
    ] {
        control.control_type = control_type.into();
        control.successful = successful;
        assert_eq!(browser_form_control_kind(&control, &[]), kind);
    }
    for (kind, control_type, successful) in [
        ("successful-submitter", "submit", true),
        ("submitter", "submit", false),
        ("successful-control", "text", true),
        ("submission-metadata", "text", false),
    ] {
        control.control_type = control_type.into();
        control.successful = successful;
        assert_eq!(browser_form_submission_kind(&control), kind);
    }
}

#[test]
fn reset_and_validation_answers_name_their_one_reason() {
    let (form, mut control) = control("<form><input name=a></form>");
    control.control_type = "text".into();
    assert_eq!(
        browser_form_reset_kind(&control, false, false, &[]),
        "reset-metadata"
    );
    assert_eq!(
        browser_form_reset_block_reasons(&control, false, true),
        Vec::<String>::new()
    );
    control.will_validate = false;
    control.required = false;
    control.validation_attributes.clear();
    control.validation_barred_reason = None;
    assert_eq!(
        browser_form_validation_kind(&control, false, &[]),
        "validation-metadata"
    );
    assert!(browser_form_validation_descriptor(&form, &control, None).is_none());

    // A reason already listed is not listed twice.
    control.disabled = true;
    control.validation_barred_reason = Some("disabled".into());
    for reasons in [
        browser_form_control_block_reasons(&control),
        browser_form_validation_block_reasons(&control),
    ] {
        let barred = |reason: &&String| reason.as_str() == "validation-barred:disabled";
        assert_eq!(reasons.iter().filter(barred).count(), 1);
    }
}

#[test]
fn a_text_entry_kind_comes_from_its_type_then_its_constraints() {
    let mut entry = facts("<form><input name=a></form>")
        .forms
        .remove(0)
        .text_entries[0]
        .clone();
    entry.control_type = "password".into();
    assert_eq!(browser_text_entry_input_kind(&entry), "password");
    entry.control_type = "text".into();
    entry.required = false;
    entry.validation_attributes = strings(&["pattern"]);
    assert_eq!(browser_text_entry_input_kind(&entry), "constrained-text");

    type State = fn(&BrowserFormTextEntry, Option<&BrowserInteractiveElement>) -> bool;
    for state in [
        browser_text_entry_has_clipboard_state as State,
        browser_text_entry_has_selection_state as State,
        browser_text_entry_has_composition_state as State,
    ] {
        let plain = interactive("<button onclick=f>b</button>");
        for hide in [
            (|element: &mut BrowserInteractiveElement| element.hidden = true)
                as fn(&mut BrowserInteractiveElement),
            |element| element.inert = true,
        ] {
            let mut element = plain.clone();
            hide(&mut element);
            assert!(state(&entry, Some(&element)));
        }
    }
}

type Change = fn(&mut BrowserInteractiveElement);

#[test]
fn each_hiding_or_disabling_fact_blocks_every_interaction() {
    let plain = interactive("<button onclick=f>b</button>");
    let reason: [(Change, &str); 2] = [
        (|element| element.aria_hidden = true, "aria-hidden"),
        (
            |element| element.aria_disabled = Some("true".into()),
            "aria-disabled",
        ),
    ];
    for (change, name) in reason {
        let mut element = plain.clone();
        change(&mut element);
        for reasons in [
            browser_drag_block_reasons_for_interactive(&element),
            browser_pointer_block_reasons_for_interactive(&element),
            browser_clipboard_block_reasons_for_interactive(&element),
            browser_selection_block_reasons_for_interactive(&element),
            browser_composition_block_reasons_for_interactive(&element),
            browser_scroll_block_reasons_for_interactive(&element),
        ] {
            assert!(reasons.contains(&name.to_string()), "{name}: {reasons:?}");
        }
    }
    let mut element = plain.clone();
    element.aria_disabled = Some("true".into());
    assert!(
        browser_input_planning_descriptor_from_editing_host(&element)
            .input_block_reasons
            .contains(&"aria-disabled".to_string())
    );
}

#[test]
fn each_state_of_an_element_is_enough_on_its_own() {
    let mut plain = interactive("<button onclick=f>b</button>");
    plain.focusable = None;
    plain.tabindex = None;
    plain.contenteditable = None;
    plain.editing_mode = None;
    let changed = |change: Change| {
        let mut element = plain.clone();
        change(&mut element);
        element
    };
    for element in [
        changed(|element| element.tabindex = Some("0".into())),
        changed(|element| element.contenteditable = Some("true".into())),
    ] {
        assert!(browser_has_focus_navigation_state(&element));
        assert!(browser_has_keyboard_interaction_state(&element));
    }
    let editing = changed(|element| element.editing_mode = Some("rich".into()));
    assert!(browser_is_input_editing_host(&editing));
    assert!(browser_interactive_has_clipboard_state(&editing));
    assert!(browser_interactive_has_selection_state(&editing));
    assert!(browser_interactive_has_composition_state(&editing));
    assert!(browser_interactive_has_scroll_state(&changed(|element| {
        element.authored_role = Some("scrollbar".into())
    })));
    let menu = changed(|element| element.authored_role = Some("menuitem".into()));
    assert!(browser_interactive_has_context_menu_state(&menu, None));
    let opener = changed(|element| {
        element.popover_target = Some("p".into());
        element.aria_haspopup = Some("menu".into());
    });
    assert!(browser_interactive_has_context_menu_state(&opener, None));

    let mut later = plain.clone();
    later.tabindex = Some("-1".into());
    assert!(!browser_focus_navigation_descriptor(&later).sequential_focus);
    assert!(!browser_keyboard_interaction_descriptor(&later).sequential_focus);
    assert_eq!(browser_focus_kind(&plain, true, false, false), "focusable");
}

#[test]
fn a_context_menu_kind_falls_through_to_the_plain_menu() {
    let kind =
        |keys: &[&str]| browser_context_menu_kind(false, false, false, &[], &strings(keys), &[]);
    assert_eq!(kind(&["onkeydown"]), "keyboard-menu");
    assert_eq!(kind(&[]), "context-menu");
}

#[test]
fn outline_activation_and_group_kinds_name_what_is_there() {
    let mut landmark = facts("<section><h2>t</h2></section>")
        .section_landmarks
        .remove(0);
    landmark.landmark_kind = None;
    landmark.section_kind = None;
    assert_eq!(browser_section_landmark_outline_kind(&landmark), "generic");
    landmark.section_kind = Some("section".into());
    assert_eq!(browser_section_landmark_outline_kind(&landmark), "section");
    landmark.landmark_kind = Some("region".into());
    assert_eq!(
        browser_section_landmark_outline_kind(&landmark),
        "landmark-section"
    );
    landmark.section_kind = None;
    assert_eq!(browser_section_landmark_outline_kind(&landmark), "landmark");

    let mut command = facts("<button popovertarget=p>b</button>")
        .command_elements
        .remove(0);
    command.popover_target = None;
    command.aria_controls.clear();
    command.href = None;
    let disclosures = facts("<details id=d><summary>s</summary></details>").disclosures;
    let targets = ActivationTargets::new(&[], &disclosures);
    command.command_for = Some("d".into());
    assert_eq!(
        browser_activation_target_kind(&command, &targets),
        "disclosure"
    );
    command.command_for = None;
    command.control_type = None;
    command.form_owner = Some("f".into());
    assert_eq!(browser_activation_target_kind(&command, &targets), "form");
    command.form_owner = None;
    command.form_action = Some("/a".into());
    assert_eq!(browser_activation_target_kind(&command, &targets), "form");

    let mut group = facts("<menu><li><a href=x>a</a></menu>")
        .navigation_groups
        .remove(0);
    group.list_kind = None;
    assert!(!browser_navigation_group_kind(&group).is_empty());
}

#[test]
fn a_button_with_a_command_keeps_its_button_type() {
    for kind in ["submit", "reset", "button"] {
        let source = format!("<button type={kind} aria-expanded=false>b</button>");
        let document = page(&source);
        let button = element(&document, "button");
        assert_eq!(browser_command_kind(button).as_deref(), Some(kind));
    }
}

#[test]
fn an_aria_hidden_element_is_not_focusable() {
    let document = page("<button tabindex=0 aria-hidden=true>b</button>");
    let button = element(&document, "button");
    assert_eq!(browser_focusable(button), Some(false));
    assert!(!browser_command_focusable(button));
}

#[test]
fn guards_on_the_element_name_answer_for_other_elements() {
    let document = page("<div><source src=a><track src=b></div>");
    let div = element(&document, "div");
    assert!(browser_media_sources(div, None).is_empty());
    assert!(browser_media_tracks(div, None).is_empty());
    assert!(!browser_link_is_stylesheet(div));
    assert_eq!(foo_chain_depth(div), 0);
    let document = page("<select size=0>");
    assert_eq!(select_display_size(element(&document, "select")), 1);
    assert_eq!(simple_start_tag_text("<>"), None);
}

#[test]
fn text_rules_handle_their_empty_and_unmatched_parts() {
    assert_eq!(browser_refresh_url("delay=1"), None);
    assert_eq!(browser_metadata_directives("a,,b").len(), 2);
    assert_eq!(resolve_browser_srcset_candidate("a.png ", None), "a.png");
    assert_eq!(
        browser_aria_collection_selection_mode(None, 0, 2, 0),
        "multiple"
    );
    assert!(!browser_aria_name_source(None, &[], &[]).is_empty());
    assert!(!browser_aria_description_source(None, &[], &[]).is_empty());
    assert!(!is_absolute_url("1:x"));
    assert!(!is_absolute_url("nocolon"));
    assert_eq!(split_hierarchical_url("http:///p"), None);
    assert_eq!(split_hierarchical_url("http://h"), Some(("http", "h", "/")));
    assert!(doctype_triggers_quirks(
        Some("html"),
        Some("-//w3c//dtd html 4.01 transitional//en"),
        None
    ));
    let budget = ProjectionBudget::new(0);
    let document = page("<p id=a>x</p>");
    let ids = IdTextIndex::new(&document.children, &budget);
    assert_eq!(
        browser_unresolved_aria_idrefs(&strings(&["a", "b", "b"]), &ids),
        vec!["b"]
    );
    // Two ids with the same text are reported once.
    let document = page("<p id=a>x</p><p id=b>x</p>");
    let ids = IdTextIndex::new(&document.children, &budget);
    assert_eq!(browser_idref_texts(&strings(&["a", "b"]), &ids), vec!["x"]);
    let mut anchors = facts("<p id=a>x</p>").anchors;
    anchors[0].id = None;
    anchors[0].name = None;
    assert!(browser_anchor_block_reasons(&anchors[0], &[], false)
        .contains(&"missing-fragment-target".to_string()));
    let counts: HashMap<String, usize> = HashMap::new();
    assert!(!browser_anchor_descriptor(1, &anchors[0], &counts).duplicate_target);
}

#[test]
fn a_range_or_popover_invoker_without_the_usual_fact_says_so() {
    let mut range = facts("<div role=slider aria-valuenow=1></div>")
        .aria_ranges
        .remove(0);
    range.aria_disabled = None;
    assert!(browser_scroll_block_reasons_for_range(&range, None).is_empty());
    let mut invoker = facts("<div id=p popover></div><button popovertarget=p>b</button>")
        .popovers
        .remove(0)
        .invokers
        .remove(0);
    invoker.command = None;
    invoker.popover_target_action = None;
    assert!(!browser_popover_invoker_action(&invoker).is_empty());
    let attributes = facts("<p data-a='{x'>").data_attribute_descriptors[0]
        .data_attributes
        .clone();
    assert!(browser_json_data_attribute_names(&attributes).is_empty());
    let document = page("<p>x</p>");
    let p = element(&document, "p");
    assert_eq!(
        browser_component_hydration_kind(p, None, None, None, None, Some("n"), &[], None, &[])
            .as_deref(),
        Some("slot-outlet")
    );
    assert!(
        !browser_fullscreen_interaction_kind(false, &strings(&["onfullscreenchange"]), &[])
            .is_empty()
    );
}

#[test]
fn each_script_hint_is_found_by_any_one_spelling() {
    let one = |script: &str| facts(&format!("<script>{script}</script>"));
    for script in ["import{a}", "export default 1", "x from 'a'"] {
        assert!(
            browser_script_uses_static_module_imports(script),
            "{script}"
        );
    }
    for script in [
        "addeventlistener(\"message\",f)",
        "new worker(u,{type:'module'})",
        "new worker(u,{type:\"module\"})",
    ] {
        let found = one(script).script_worker_messaging_descriptors.remove(0);
        assert!(
            found.listens_message_events || found.module_worker_hint,
            "{script}"
        );
    }
    let found = one("importScripts('a')")
        .script_worker_messaging_descriptors
        .remove(0);
    assert!(found.uses_import_scripts);
    for script in ["a.persist()", "addeventlistener(\"storage\",f)"] {
        let found = one(script).script_storage_access_descriptors.remove(0);
        assert!(
            found.uses_storage_manager || found.listens_storage_events,
            "{script}"
        );
    }
}

#[test]
fn a_fetch_policy_is_made_by_a_content_policy_or_a_credentialless_frame_alone() {
    for source in ["<iframe csp=a>", "<iframe credentialless>"] {
        assert_eq!(facts(source).fetch_policy_descriptors.len(), 1, "{source}");
    }
    assert!(
        facts("<img decoding=async src=a>")
            .loading_hint_descriptors
            .len()
            == 1
    );
}

#[test]
fn an_input_plan_repeats_why_its_element_is_hidden() {
    let form = facts("<form><input id=a name=a></form>").forms.remove(0);
    let entry = &form.text_entries[0];
    let mut element = interactive("<button onclick=f>b</button>");
    element.hidden = true;
    element.inert = true;
    element.aria_hidden = true;
    let by_id = HashMap::from([("a", std::borrow::Cow::Borrowed(&element))]);
    let plan = browser_input_planning_descriptor_from_text_entry(entry, &by_id);
    for reason in ["hidden", "inert", "aria-hidden"] {
        assert!(plan.input_block_reasons.contains(&reason.to_string()));
    }
}

#[test]
fn a_global_state_blocks_dragging_only_by_what_it_says() {
    let mut global = facts("<p translate=no>x</p>")
        .global_state_descriptors
        .remove(0);
    assert!(browser_drag_block_reasons_for_global(&global).is_empty());
    global.hidden = true;
    assert_eq!(
        browser_drag_block_reasons_for_global(&global),
        vec!["hidden"]
    );
}

#[test]
fn a_document_url_that_is_not_absolute_gives_no_base() {
    assert_eq!(
        browser_effective_base_href(&page("<p>"), "relative/path"),
        None
    );
    assert!(doctype_triggers_quirks(
        Some("html"),
        Some("-//w3c//dtd html 4.01 frameset//en"),
        None
    ));
}

#[test]
fn repeated_and_empty_values_are_listed_once_or_not_at_all() {
    let items = facts("<div itemscope itemref='a a'></div><p id=a itemprop=q>v</p>");
    assert_eq!(items.structured_items[0].properties.len(), 1);
    let resource = facts("<link rel=' ' href=a>").link_resource_descriptors;
    assert!(resource[0]
        .resource_block_reasons
        .contains(&"missing-rel".to_string()));
}

#[test]
fn handlers_on_the_document_itself_are_described_once_per_interaction() {
    let facts = facts(
        "<html onpointerdown=f oncopy=f onscroll=f oncompositionstart=f onfullscreenchange=f>\
         <body onpointerdown=f oncopy=f onscroll=f oncompositionstart=f>\
         <p onpointerdown=f oncopy=f onscroll=f oncompositionstart=f>x</p>",
    );
    // Pointer and clipboard handlers are listed for elements only; scroll and
    // composition handlers for the document and the body too.
    assert_eq!(facts.pointer_interaction_descriptors.len(), 1);
    assert_eq!(facts.clipboard_interaction_descriptors.len(), 1);
    assert_eq!(facts.scroll_interaction_descriptors.len(), 3);
    assert_eq!(facts.composition_interaction_descriptors.len(), 3);
    assert!(!facts.fullscreen_interaction_descriptors.is_empty());
}

fn no_fieldsets() -> ControlFieldsets {
    ControlFieldsets {
        form: std::ptr::null(),
        controls: Vec::new(),
        described: 0,
    }
}

#[test]
fn a_projection_past_its_budget_leaves_out_wrapping_and_output_text() {
    let budget = ProjectionBudget::new(0);
    let long = "x".repeat(400);
    let document = page(&format!(
        "<label>{long}<label>{long}<input></label></label>"
    ));
    let body = BodyIndex::new(&document.children, &budget);
    drop(body);
    assert_eq!(budget.diagnostics().len(), 1, "the inner label is not kept");

    let form = facts("<form><input id=a name=a><output for=a></output></form>")
        .forms
        .remove(0);
    let around = no_fieldsets();
    let mut relations = FormRelations::new(&form, &around);
    let budget = ProjectionBudget::new(0);
    // Enough outputs naming one control that listing them is past the free
    // allowance.
    relations.outputs_by_id.insert("a", vec![0; 64]);
    assert!(relations
        .referencing_outputs(&form.controls[0], &budget)
        .is_empty());
    let mut wide = form.controls[0].clone();
    wide.id = Some(long.clone());
    let mut output = form.controls[1].clone();
    output.output_for = vec!["a".into()];
    let ids = HashMap::from([("a", &wide)]);
    assert!(output_targets(&ids, &output, &budget).is_empty());
}

#[test]
fn a_datalist_without_an_id_counts_for_no_control() {
    let mut form = facts("<datalist id=d></datalist><form><input list=d></form>")
        .forms
        .remove(0);
    let mut datalists = form.datalists.clone();
    datalists[0].id = None;
    form.datalists = datalists;
    let around = no_fieldsets();
    assert!(FormRelations::new(&form, &around).option_counts.is_empty());
}

#[test]
fn any_one_of_these_attributes_makes_an_element_interactive() {
    for attribute in [
        "aria-owns",
        "aria-activedescendant",
        "aria-current",
        "aria-haspopup",
        "aria-modal",
        "aria-pressed",
        "aria-selected",
        "aria-invalid",
        "aria-live",
        "aria-busy",
        "aria-disabled",
        "aria-required",
        "accesskey",
        "draggable",
        "popovertargetaction",
    ] {
        let facts = facts(&format!("<p {attribute}=a>x</p>"));
        assert_eq!(facts.interactive_elements.len(), 1, "{attribute}");
    }
    assert!(facts("<p title=a>x</p>").interactive_elements.is_empty());
}

#[test]
fn editing_and_focus_attributes_are_read_word_by_word() {
    let first = |source: &str| {
        let document = page(source);
        let p = element(&document, "p");
        (browser_editing_mode(p), browser_focusable(p))
    };
    for (value, mode, focusable) in [
        ("TRUE", Some("richtext"), true),
        ("plaintext-only", Some("plaintext"), true),
        ("false", Some("false"), false),
        ("other", Some("inherit"), false),
    ] {
        let (found, can_focus) = first(&format!("<p contenteditable={value}>x</p>"));
        assert_eq!(can_focus, Some(focusable), "{value}");
        assert_eq!(found.as_deref(), mode, "{value}");
    }
    for attribute in ["disabled", "inert"] {
        let source = format!("<p tabindex=0 {attribute}>x</p>");
        assert_eq!(first(&source).1, Some(false), "{attribute}");
    }
    for attribute in ["disabled", "inert", "aria-hidden=true"] {
        let document = page(&format!("<a href=x {attribute}>x</a>"));
        assert!(!browser_command_focusable(element(&document, "a")));
    }
    let document = page("<a href=x>x</a>");
    assert!(browser_command_focusable(element(&document, "a")));
}

#[test]
fn aria_pressed_or_current_alone_is_command_state() {
    for attribute in ["aria-pressed", "aria-current"] {
        for kind in ["submit", "reset", "button"] {
            let source = format!("<input type={kind} {attribute}=true>");
            let document = page(&source);
            let input = element(&document, "input");
            assert_eq!(browser_command_kind(input).as_deref(), Some(kind));
        }
    }
    for kind in ["submit", "reset", "button"] {
        let document = page(&format!("<input type={kind}>"));
        assert_eq!(browser_command_kind(element(&document, "input")), None);
    }
}

#[test]
fn a_disabled_or_inert_element_says_so_for_every_interaction() {
    let plain = interactive("<button onclick=f>b</button>");
    let changes: [(Change, &str); 2] = [
        (|element| element.disabled = true, "disabled"),
        (|element| element.inert = true, "inert"),
    ];
    for (change, name) in changes {
        let mut element = plain.clone();
        change(&mut element);
        for reasons in [
            browser_clipboard_block_reasons_for_interactive(&element),
            browser_selection_block_reasons_for_interactive(&element),
            browser_composition_block_reasons_for_interactive(&element),
            browser_scroll_block_reasons_for_interactive(&element),
        ] {
            assert_eq!(reasons, vec![name]);
        }
    }
}

#[test]
fn the_head_lists_its_slots_custom_elements_and_canvases() {
    // Only a hand-built tree puts these in the head.
    let source = page("<slot name=a></slot><x-a></x-a><canvas></canvas><base><link>");
    let body = element(&source, "body").children.clone();
    let mut summary = facts("");
    collect_head_browser_facts(&body, &mut summary, &ProjectionBudget::new(0));
    assert_eq!(summary.slot_descriptors.len(), 1);
    assert_eq!(summary.custom_element_descriptors.len(), 1);
    assert_eq!(summary.canvas_descriptors.len(), 1);
    assert_eq!(summary.metadata.canonical_url, None);
}

#[test]
fn option_lists_skip_what_is_not_an_option() {
    let facts = facts(
        "<form><select name=a multiple><!--c-->text<optgroup disabled label=g>\
         <option>1</option></optgroup><div><option selected>2</option></div></select>\
         <select name=b multiple><option>3</option></select>\
         <datalist id=d><!--c--><span>s</span><option>4</option></datalist>\
         <input name=c list=d></form>",
    );
    let controls = &facts.forms[0].controls;
    assert_eq!(controls[0].option_items.len(), 2);
    assert!(controls[0].option_items[0].disabled);
    assert_eq!(controls[1].value.as_deref(), Some("3"));
    assert!(controls[1].selected_options.is_empty());
    assert_eq!(&controls[2].datalist_options[..], ["4"]);
}

#[test]
fn a_table_row_counts_only_its_cells() {
    let facts = facts(
        "<table><colgroup><!--c--><col span=0></colgroup>\
         <tr><!--c--><td rowspan=2>a</td><template></template></tr><tr><td>b</td></tr></table>",
    );
    let table = &facts.tables[0];
    assert_eq!((table.row_count, table.cell_count), (2, 2));
    // The second row's only cell sits beside the one spanning into it.
    let columns: Vec<usize> = facts
        .table_cells
        .iter()
        .map(|cell| cell.column_index)
        .collect();
    assert_eq!(columns[1], columns[0] + 1);
}

#[test]
fn a_module_graph_is_named_by_what_it_imports() {
    let kind = |script: &str| {
        facts(&format!("<script type=module>{script}</script>"))
            .script_module_graph_descriptors
            .remove(0)
            .module_graph_kind
    };
    let both = kind("import a from 'b'; import('c')");
    let static_only = kind("import a from 'b'");
    let dynamic_only = kind("import('c')");
    let neither = kind("run()");
    let all = [both, static_only, dynamic_only, neither];
    for (index, name) in all.iter().enumerate() {
        assert!(!all[..index].contains(name), "{all:?}");
    }
}

#[test]
fn urls_paths_and_candidates_with_nothing_in_them_stay_empty() {
    assert_eq!(resolve_browser_url(" ", None), None);
    assert_eq!(resolve_browser_srcset_candidate(" ", None), "");
    assert_eq!(normalize_browser_path(""), "/");
    assert_eq!(normalize_browser_path("/"), "/");
    assert_eq!(normalize_browser_path("./"), "/");
    assert_eq!(normalize_browser_path("a/b/"), "a/b/");
    let nodes = page("<p>x</p><p></p>");
    let paragraphs: Vec<&Node> = element(&nodes, "body").children.iter().collect();
    assert!(!is_empty_element_named(paragraphs[0], "p"));
    assert!(!is_empty_element_named(paragraphs[1], "div"));
    assert!(is_empty_element_named(paragraphs[1], "p"));
}
