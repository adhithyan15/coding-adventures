//! The 23 negative controls of the prototype gate (`check_pilots.py`), ported.
//! Each changes one thing, in a contract or in a component source, and
//! requires the diagnostic that names it, under the code UI95 gives it.

mod common;

use common::{contract_text, edit, report};
use mosaic_warrant_gate::{check_component, Code, ComponentFiles};

#[derive(Clone, Copy)]
enum Where {
    Contract,
    Mil,
    Mll,
    LightTheme,
    Stories,
}

fn mutate(mut files: ComponentFiles, place: Where, old: &str, new: &str) -> ComponentFiles {
    match place {
        Where::Contract => {
            files.contract = edit(&contract_text(&files), "--", "--|", old, new).into_bytes();
        }
        Where::Mil => files.sources.mil.1 = edit(&files.sources.mil.1, "//", "", old, new),
        Where::Mll => files.sources.mll.1 = edit(&files.sources.mll.1, "//", "", old, new),
        Where::LightTheme => {
            let theme = files.sources.themes.get_mut("light").expect("light theme");
            theme.1 = edit(&theme.1, "//", "", old, new);
        }
        Where::Stories => {
            let stories = files.stories.as_mut().expect("stories");
            assert!(stories.1.contains(old), "{old}");
            stories.1 = stories.1.replacen(old, new, 1);
        }
    }
    files
}

#[track_caller]
fn caught(files: ComponentFiles, place: Where, old: &str, new: &str, code: Code, needle: &str) {
    let found = check_component(&mutate(files, place, old, new));
    assert!(
        found
            .iter()
            .any(|d| d.code == code && d.message.contains(needle)),
        "expected {} `{needle}`, got:\n{}",
        code.name(),
        report(&found)
    );
}

#[test]
fn the_three_pilots_conform_as_they_are() {
    for files in common::pilots() {
        let found = check_component(&files);
        assert!(found.is_empty(), "{}:\n{}", files.export, report(&found));
    }
}

macro_rules! control {
    ($name:ident, $component:ident, $place:ident, $old:expr, $new:expr, $code:ident, $needle:expr) => {
        #[test]
        fn $name() {
            caught(
                common::$component(),
                Where::$place,
                $old,
                $new,
                Code::$code,
                $needle,
            );
        }
    };
}

control!(
    b01_contract_misspells_a_part,
    button,
    Contract,
    "n\"#button\"",
    "n\"#buton\"",
    C101,
    "`#buton` is in the contract"
);
control!(
    b02_contract_misspells_a_one_of_value,
    button,
    Contract,
    "n\".primary\"",
    "n\".primray\"",
    C101,
    "`.primray` is in the contract"
);
control!(
    b03_contract_drops_a_slot,
    button,
    Contract,
    ", disabled: Bool)",
    ")",
    C102,
    "declares `disabled`"
);
control!(
    b04_contract_misspells_a_state,
    button,
    Contract,
    "n\"disabled\" | n\"sm\"",
    "n\"disabeld\" | n\"sm\"",
    C101,
    "`disabeld` is in the contract"
);
control!(
    b05_component_adds_a_one_of_value,
    button,
    Mil,
    "light dark ;",
    "light dark outline ;",
    C102,
    "declares `.outline`"
);
control!(
    b06_component_renames_the_part_in_the_layout,
    button,
    Mll,
    "[ button ]",
    "[ buton ]",
    C102,
    "does not style `#buton`"
);
control!(
    b07_component_adds_an_event,
    button,
    Mil,
    "emit onClick ;",
    "emit onClick ;\n  emit onHover ;",
    C102,
    "declares `onHover`"
);
control!(
    b08_component_retypes_a_slot,
    button,
    Mil,
    "slot disabled : bool",
    "slot disabled : text",
    C104,
    "slot `disabled`"
);
control!(
    b09_one_hex_digit_is_wrong,
    button,
    Contract,
    "b\"5072696d617279\"",
    "b\"5072696d617278\"",
    C106,
    "is not t\"Primary\""
);
control!(
    b10_a_stand_in_drifts_from_its_line,
    button,
    Contract,
    "| Variant_dark",
    "| Variant_drak",
    C105,
    "variant Variant"
);
control!(
    b11_a_story_fixture_changes,
    button,
    Stories,
    "\"variant\": \"danger\"",
    "\"variant\": \"warning\"",
    C108,
    "`Danger`: `variant`"
);
control!(
    b12_a_story_exists_in_the_stories_file_only,
    button,
    Stories,
    "\"name\": \"Disabled\"",
    "\"name\": \"Disabld\"",
    C108,
    "no `story_disabld` model"
);

control!(
    s13_contract_uses_the_camel_case_spelling,
    segmented,
    Contract,
    "n\"selected-index\"",
    "n\"selectedIndex\"",
    C101,
    "`selectedIndex` is in the contract"
);
control!(
    s14_contract_misspells_a_part,
    segmented,
    Contract,
    "n\"#segmented-vertical-option-selected\"",
    "n\"#segmented-vertical-option-slected\"",
    C101,
    "`#segmented-vertical-option-slected` is in the contract"
);
control!(
    s15_component_adds_a_part,
    segmented,
    Mll,
    "Row [ segmented ]",
    "Row [ segmented-row ]",
    C102,
    "`#segmented-row`"
);
control!(
    s16_component_adds_a_payload_field,
    segmented,
    Mil,
    "emit onSelect ( index : number )",
    "emit onSelect ( index : number , label : text )",
    C102,
    "declares `label`"
);
control!(
    s17_component_uses_a_new_tag,
    segmented,
    Mll,
    "Row [ segmented ]",
    "Box [ segmented ]",
    C102,
    "declares `Box`"
);
control!(
    s18_a_theme_adds_a_state,
    segmented,
    LightTheme,
    "part segmented {",
    "part segmented {\n    state disabled { opacity : 0.5 ; }",
    C103,
    "mosaic.state(#segmented)"
);
control!(
    s19_a_story_fixture_changes,
    segmented,
    Stories,
    "\"selected-index\": 7",
    "\"selected-index\": 6",
    C108,
    "`Eight options`: `selected-index`"
);

control!(
    a20_contract_misspells_an_event,
    accordion,
    Contract,
    "mosaic.event = n\"onToggle\"",
    "mosaic.event = n\"onTogle\"",
    C101,
    "`onTogle` is in the contract"
);
control!(
    a21_contract_drops_a_tag,
    accordion,
    Contract,
    " | n\"Text\"",
    "",
    C102,
    "declares `Text`"
);
control!(
    a22_component_drops_a_slot,
    accordion,
    Mil,
    "slot open-index : number ;",
    "",
    C101,
    "`open-index` is in the contract"
);
control!(
    a23_a_theme_misspells_a_part,
    accordion,
    LightTheme,
    "part accordion-body",
    "part accordion-bdy",
    C101,
    "theme `light` styles `#accordion-bdy`"
);

// ---- one control for each check the prototype did not have ------------------

control!(
    x_prelude_byte_changes,
    button,
    Contract,
    "model max_list_items() -> Nat = 1024",
    "model max_list_items() -> Nat = 1025",
    C107,
    "byte-identical"
);
control!(
    x_node_shape_changes,
    button,
    Contract,
    "role: Role, name: Bytes, text: Bytes, disabled",
    "role: Role, text: Bytes, name: Bytes, disabled",
    C109,
    "node shape 1"
);
control!(
    x_module_names_another_package,
    button,
    Contract,
    "warrant mosaic_pkg_toolkit_Button v1",
    "warrant mosaic_pkg_toolkits_Button v1",
    C101,
    "is `mosaic_pkg_toolkit_Button`; did you mean"
);
control!(
    x_a_model_example_is_false,
    button,
    Contract,
    "m_focus(story_primary()) == [0]",
    "m_focus(story_primary()) == [1]",
    C109,
    "`model_focus` is false"
);
control!(
    x_slot_order_differs,
    button,
    Contract,
    "(label: Text, variant: Variant,",
    "(variant: Variant, label: Text,",
    C104,
    "slot order"
);
control!(
    x_an_unreadable_proposed_line_is_not_skipped,
    button,
    Contract,
    "--| [VER04aa] variant Theme",
    "--| [VER04a] variant Theme",
    C103,
    "mosaic.theme"
);
/// Claim groups and section headings need their own edits: one renames every
/// claim of a group, the other edits a comment.
#[test]
fn x_a_claim_group_is_missing() {
    let mut files = common::button();
    let text = contract_text(&files).replace("claim paint_", "claim colour_");
    files.contract = text.into_bytes();
    let found = check_component(&files);
    assert!(
        found
            .iter()
            .any(|d| d.code == Code::C109 && d.message.contains("`paint_`")),
        "{}",
        report(&found)
    );
}

#[test]
fn x_a_section_heading_is_dropped() {
    let mut files = common::button();
    let text = contract_text(&files).replacen("-- 7. CWE MAP", "-- 7. CWE MAQ", 1);
    files.contract = text.into_bytes();
    let found = check_component(&files);
    assert!(
        found
            .iter()
            .any(|d| d.code == Code::C109 && d.message.contains("7. CWE MAP")),
        "{}",
        report(&found)
    );
}

#[test]
fn x_a_hostile_fixture_is_dropped() {
    let mut files = common::button();
    let text = contract_text(&files).replace("hostile_bidi_override", "spare_bidi_override");
    let text = text.replace("e280ae7478742e657865", "61");
    let text = text.replace("t\"\\u{202e}txt.exe\"", "t\"a\"");
    files.contract = text.into_bytes();
    let found = check_component(&files);
    assert!(
        found
            .iter()
            .any(|d| d.code == Code::C109 && d.message.contains("U+202E")),
        "{}",
        report(&found)
    );
}

/// The layout compiler accepts both of these; the gate does not.
#[test]
fn x_a_layout_reading_a_name_nothing_declares() {
    for (files, old, new) in [
        (common::button(), "slot: label", "slot: label.text"),
        (common::accordion(), "( bodies[", "( bobies["),
    ] {
        let mut files = files;
        assert!(files.sources.mll.1.contains(old), "{old}");
        files.sources.mll.1 = files.sources.mll.1.replacen(old, new, 1);
        let found = mosaic_warrant_gate::check_component(&files);
        assert!(
            found
                .iter()
                .any(|d| d.code == mosaic_warrant_gate::Code::C101),
            "{new}: {}",
            common::report(&found)
        );
    }
}

/// A member read, on a slot or a binding: nothing the gate admits has members.
#[test]
fn x_a_layout_reading_a_member_that_does_not_exist() {
    for (old, new) in [
        ("( bodies[i] )", "( bodies[i].lenght )"),
        ("( bodies[i] )", "( bodies.typo )"),
        ("( bodies[i] )", "( header.typo )"),
    ] {
        let mut files = common::accordion();
        assert!(files.sources.mll.1.contains(old), "{old}");
        files.sources.mll.1 = files.sources.mll.1.replacen(old, new, 1);
        let found = mosaic_warrant_gate::check_component(&files);
        assert!(
            found
                .iter()
                .any(|d| d.code == mosaic_warrant_gate::Code::C101 && d.message.contains("member")),
            "{new}: {}",
            common::report(&found)
        );
    }
}

/// The kernel's `mosaic.role` line is skipped only inside the prelude.
#[test]
fn x_a_role_roster_outside_the_prelude() {
    let mut files = common::button();
    let text = common::contract_text(&files);
    let line = text
        .lines()
        .find(|l| l.contains("of mosaic.role"))
        .expect("the kernel's line");
    files.contract = format!("{text}\n{line}\n").into_bytes();
    let found = mosaic_warrant_gate::check_component(&files);
    assert!(
        found
            .iter()
            .any(|d| d.message.contains("belongs to the kernel prelude")),
        "{}",
        common::report(&found)
    );
}

#[test]
fn x_a_proposed_line_after_code() {
    let mut files = common::button();
    let text = common::contract_text(&files);
    let changed = text.replacen(
        "model m_count(s: Slots) -> Int = 1",
        "model m_count(s: Slots) -> Int = 1  --| [VER04aa] variant Part of mosaic.part = n\"#x\"",
        1,
    );
    assert_ne!(changed, text);
    files.contract = changed.into_bytes();
    let found = mosaic_warrant_gate::check_component(&files);
    assert!(
        found.iter().any(|d| d.message.contains("after code")),
        "{}",
        common::report(&found)
    );
}

#[test]
fn x_a_hostile_file_name_cannot_forge_a_line() {
    let d = mosaic_warrant_gate::Diagnostic::file(
        mosaic_warrant_gate::Code::C101,
        "a\n::error::x\u{202e}\u{2028}\u{200b}.msl",
        "b\u{202e}",
    );
    let line = d.to_string();
    assert!(line.bytes().all(|b| (0x20..0x7f).contains(&b)), "{line:?}");
    assert!(
        line.starts_with("a\\n::error::x\\u{202e}\\u{2028}\\u{200b}.msl:"),
        "{line}"
    );
}

/// A member read spelt as an index.
#[test]
fn x_a_layout_indexing_with_a_string() {
    for new in [
        "( bodies[i][\"lenght\"] )",
        "( bodies[\"lenght\"] )",
        "( bodies[((\"lenght\"))] )",
        "( bodies[false || \"lenght\"] )",
        "( bodies[0 || \"lenght\"] )",
        "( bodies[i && \"lenght\"] )",
        "( bodies[i][!i || \"lenght\"] )",
        "( bodies[(false) || (\"lenght\")] )",
        "( bodies[!\"x\"] )",
        // Still inside the outer index after an inner one has closed.
        "( bodies[bodies[i] || \"lenght\"] )",
    ] {
        let mut files = common::accordion();
        assert!(files.sources.mll.1.contains("( bodies[i] )"));
        files.sources.mll.1 = files.sources.mll.1.replacen("( bodies[i] )", new, 1);
        let found = mosaic_warrant_gate::check_component(&files);
        assert!(
            found
                .iter()
                .any(|d| d.code == mosaic_warrant_gate::Code::C101
                    && d.message.contains("indexes with the string")),
            "{new}: {}",
            common::report(&found)
        );
    }
}

/// Strings outside an index, and indexes without strings, are not member reads.
#[test]
fn a_string_outside_an_index_is_not_a_member_read() {
    for new in [
        "( bodies[i] == \"x\" )",
        "( bodies[0.5] )",
        "( bodies[bodies[i]] )",
    ] {
        let mut files = common::accordion();
        files.sources.mll.1 = files.sources.mll.1.replacen("( bodies[i] )", new, 1);
        assert!(files.sources.mll.1.contains(new), "{new}");
        let found = mosaic_warrant_gate::check_component(&files);
        assert!(found.is_empty(), "{new}: {}", common::report(&found));
    }
}
