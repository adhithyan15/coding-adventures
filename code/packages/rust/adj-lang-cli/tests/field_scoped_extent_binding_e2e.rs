//! A fictional workshop note reuses one focus key across two fields. The
//! native proof must join the focus, owner, and offered extent within one
//! field, and an ambiguous owner must block that field's event.

#[path = "common/scratch.rs"]
mod scratch;

use serde_json::{json, Value};
use std::process::Command;

const NOTE: &str = "🪵 Atelier\n\
    lamp focus ‹É7›\n\
    lamp core ‹ring bell›\n\
    lamp extended ‹ring bell twice›\n\
    lamp owner ‹É7›\n\
    cart focus ‹É7›\n\
    cart core ‹park cart›\n\
    cart extended ‹park cart east›\n\
    cart owner ‹é7›\n\
    cart alternate ‹É7›\n";

const FACTS: &str = r#"
relate focus_occurrence(lamp, lamp_focus, uc38937) source "workshop.txt#lamp-focus" locator "bytes=27:30" trust inferred
relate offered_extent(lamp, core, lamp_core) source "workshop.txt#lamp-core" locator "bytes=47:56" trust inferred
relate offered_extent(lamp, extended, lamp_extended) source "workshop.txt#lamp-extended" locator "bytes=77:92" trust inferred
relate owner_candidate(lamp, primary, uc38937) source "workshop.txt#lamp-owner" locator "bytes=110:113" trust inferred
relate focus_occurrence(cart, cart_focus, uc38937) source "workshop.txt#cart-focus" locator "bytes=131:134" trust inferred
relate offered_extent(cart, core, cart_core) source "workshop.txt#cart-core" locator "bytes=151:160" trust inferred
relate offered_extent(cart, extended, cart_extended) source "workshop.txt#cart-extended" locator "bytes=181:195" trust inferred
relate owner_candidate(cart, primary, uc3a937) source "workshop.txt#cart-owner" locator "bytes=213:216" trust inferred
"#;

const ALTERNATE: &str = r#"
relate owner_candidate(cart, alternative, uc38937) source "workshop.txt#cart-alternate" locator "bytes=238:241" trust inferred
"#;

const RULES: &str = r#"
rule {
    head: same_owner_key($Key, $Key)
    when: owner_candidate($Field, $Slot, $Key)
}
rule {
    head: ambiguous_owner($Field)
    when: owner_candidate($Field, primary, $First), owner_candidate($Field, alternative, $Second), not same_owner_key($First, $Second)
}
rule {
    head: selected_event($Field, extended, $Event)
    when: focus_occurrence($Field, $Occurrence, $Key), owner_candidate($Field, $Slot, $Key), offered_extent($Field, extended, $Event), not ambiguous_owner($Field)
}
rule {
    head: selected_event($Field, core, $Event)
    when: focus_occurrence($Field, $Occurrence, $Focus), owner_candidate($Field, $Slot, $Owner), offered_extent($Field, core, $Event), not same_owner_key($Focus, $Owner), not ambiguous_owner($Field)
}
rule {
    head: scope_gap($Field, ambiguous_owner)
    when: focus_occurrence($Field, $Occurrence, $Focus), ambiguous_owner($Field)
}
? selected_event($Field, $Extent, $Event)
? scope_gap($Field, $Reason)
"#;

// Offsets in the program are pinned. Read the expected byte ranges separately
// from the note so an offset that counts characters would fail this check.
fn citation(anchor: &str, row: &str, text: &str) -> Value {
    let label = format!("{row} ‹");
    let start = NOTE.find(&label).expect("source row") + label.len();
    let end = start + text.len();
    assert_eq!(&NOTE[start..end], text);
    assert_eq!(&NOTE[end..end + '›'.len_utf8()], "›");
    assert!(NOTE[..start].chars().count() < start);
    json!({
        "source": format!("workshop.txt#{anchor}"),
        "locator": format!("bytes={start}:{end}"),
        "trust": "inferred",
        "corroborations": []
    })
}

fn run(alternate: &str) -> Value {
    let dir = scratch::scratch("field_scoped_extent_binding");
    let path = dir.join("workshop.adj");
    std::fs::write(&path, format!("{FACTS}{alternate}{RULES}")).expect("write ADJ fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .current_dir(&dir)
        .arg(&path)
        .output()
        .expect("run native ADJ CLI");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("native proof JSON")
}

fn answers<'a>(out: &'a Value, query: &str) -> &'a [Value] {
    out["recall"]
        .as_array()
        .expect("recall results")
        .iter()
        .find(|result| result["query"] == query)
        .expect("expected query")["answers"]
        .as_array()
        .expect("query answers")
}

fn check_proof(answers: &[Value], bindings: Value, expected: &[Value]) {
    let answer = answers
        .iter()
        .find(|answer| answer["bindings"] == bindings)
        .unwrap_or_else(|| panic!("missing {bindings} in {answers:?}"));
    let citations = answer["citations"].as_array().expect("proof citations");
    assert_eq!(citations.len(), expected.len(), "{bindings}");
    for citation in expected {
        assert!(citations.contains(citation), "{bindings}: {citations:?}");
    }
}

#[test]
fn offered_extents_keep_field_local_witnesses_and_withhold_ambiguous_owner() {
    let selected_query = "selected_event(Field, Extent, Event)";
    let gap_query = "scope_gap(Field, Reason)";
    let lamp_binding = json!({"Field": "lamp", "Extent": "extended", "Event": "lamp_extended"});
    let lamp_citations = [
        citation("lamp-focus", "lamp focus", "É7"),
        citation("lamp-owner", "lamp owner", "É7"),
        citation("lamp-extended", "lamp extended", "ring bell twice"),
    ];
    let cart_focus = citation("cart-focus", "cart focus", "É7");
    let cart_owner = citation("cart-owner", "cart owner", "é7");

    // Both cart extents are offered. Its competing owner declarations must
    // block both choices while leaving the lamp's evidence unchanged.
    let ambiguous = run(ALTERNATE);
    let selected = answers(&ambiguous, selected_query);
    assert_eq!(selected.len(), 1, "{selected:?}");
    check_proof(selected, lamp_binding.clone(), &lamp_citations);
    let gaps = answers(&ambiguous, gap_query);
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    check_proof(
        gaps,
        json!({"Field": "cart", "Reason": "ambiguous_owner"}),
        &[
            cart_focus.clone(),
            cart_owner.clone(),
            citation("cart-alternate", "cart alternate", "É7"),
        ],
    );

    // Withdraw only the alternate candidate, retaining the note bytes and
    // the other offers. The case-distinct primary owner permits the cart's
    // core extent and proves it from its own occurrence of the focus key.
    let resolved = run("");
    let selected = answers(&resolved, selected_query);
    assert_eq!(selected.len(), 2, "{selected:?}");
    check_proof(selected, lamp_binding, &lamp_citations);
    check_proof(
        selected,
        json!({"Field": "cart", "Extent": "core", "Event": "cart_core"}),
        &[
            cart_focus,
            cart_owner,
            citation("cart-core", "cart core", "park cart"),
        ],
    );
    assert!(answers(&resolved, gap_query).is_empty());
}
