//! The parser: what it accepts, what it refuses, and what its errors say.

mod common;

use common::{json, FULL};
use mosaic_host_vectors::corpus::COUNTER;
use mosaic_host_vectors::parse::*;
use mosaic_host_vectors::schema::*;
use mosaic_host_vectors::JsonValue;

/// A minimal valid vector; tests change one part of it.
const SMALL: &str = r#"{"schema":1,"vector":"v","profiles":["all"],
"fixture":{"app":"a/b","state":{}},"steps":[],
"expect":{"dispatched":[],"portCalls":[],"props":{}},
"realizable":true,"drive":"both","origin":"profile"}"#;

fn replace(from: &str, to: &str) -> String {
    assert!(SMALL.contains(from), "test bug: {from}");
    SMALL.replacen(from, to, 1)
}

/// `FULL` with one part changed.
fn full(from: &str, to: &str) -> String {
    assert!(FULL.contains(from), "test bug: {from}");
    FULL.replacen(from, to, 1)
}

#[track_caller]
fn refused(text: &str, kind: ErrorKind, path: &str) {
    let error = parse(text.as_bytes()).expect_err("should be refused");
    assert_eq!((error.kind, error.path.as_str()), (kind, path), "{text}");
}

#[test]
fn the_full_vector_parses_into_every_part() {
    let vector = parse(FULL.as_bytes()).unwrap();
    assert_eq!(vector.name, "dialog_closes_on_back");
    assert_eq!(
        vector.profiles,
        Profiles::Only(vec![Profile::AndroidPhone, Profile::AndroidTablet])
    );
    assert_eq!(vector.drive, Drive::Both, "drive defaults to both");
    assert_eq!(vector.origin, Origin::Escape(42));
    assert!(!vector.realizable);
    assert_eq!(vector.steps.len(), 5);
    assert_eq!(vector.steps[0], Step::Back);
    assert_eq!(vector.steps[3], Step::Advance { millis: 5 });
    assert_eq!(vector.steps[4], Step::Lifecycle(Lifecycle::Backgrounded));
    assert!(matches!(
        &vector.steps[2],
        Step::Act { action: Action::SetValue, value: Some(_), target, outcome: StepOutcome::Done }
            if target.role == Role::TextField && target.name == "Title"
    ));
    assert_eq!(vector.expect.dispatched[0].payload, json("{}"));
    let TreeAssertion::Present(node) = &vector.expect.tree[0] else {
        panic!("expected present");
    };
    assert_eq!(node.states, [State::Disabled, State::Focused], "sorted");
}

#[test]
fn the_counter_corpus_parses_under_its_own_names_and_drives_both_ways() {
    for (name, source) in COUNTER {
        let vector = parse(source.as_bytes()).unwrap();
        assert_eq!(vector.name, name);
        assert_eq!(vector.drive, Drive::Both);
    }
}

#[test]
fn every_closed_vocabulary_round_trips_and_is_case_sensitive() {
    macro_rules! check {
        ($set:ident, $count:expr) => {
            assert_eq!($set::ALL.len(), $count, "exhaustive roster");
            for item in $set::ALL {
                assert_eq!($set::from_text(item.text()), Some(*item));
                assert_eq!($set::from_text(&item.text().to_uppercase()), None);
                assert_eq!($set::from_text(&format!("{} ", item.text())), None);
            }
        };
    }
    check!(Profile, 17);
    // UI96 section 6.2, name for name and in its order.
    let spec = "android-phone android-tablet ios-phone ipados macos windows linux-qt \
                flutter-android-phone flutter-ios-phone flutter-macos flutter-windows \
                flutter-linux web-desktop web-mobile native-linux native-macos native-windows";
    let listed: Vec<&str> = Profile::ALL.iter().map(|p| p.text()).collect();
    assert_eq!(listed, spec.split_whitespace().collect::<Vec<_>>());
    check!(Role, 21);
    check!(State, 12);
    check!(Action, 11);
    check!(Lifecycle, 5);
    check!(DriveMode, 3);
}

#[test]
fn drive_requires_the_right_modes() {
    for (drive, input, agent) in [
        (Drive::Input, true, false),
        (Drive::Agent, false, true),
        (Drive::Both, true, true),
    ] {
        assert_eq!(drive.requires(DriveMode::Input), input);
        assert_eq!(drive.requires(DriveMode::Agent), agent);
    }
    // A UI vector may narrow `drive`; a core vector may not.
    for drive in ["input", "agent", "both"] {
        let field = format!("\"realizable\": false, \"drive\": \"{drive}\",");
        assert!(parse(full("\"realizable\": false,", &field).as_bytes()).is_ok());
    }
    for drive in ["input", "agent"] {
        let text = replace("\"both\"", &format!("\"{drive}\""));
        refused(&text, ErrorKind::Contradiction, "$.drive");
    }
}

#[test]
fn only_schema_version_one_is_read() {
    assert!(parse(SMALL.as_bytes()).is_ok());
    for other in ["0", "2", "-1", "18446744073709551615", "1.0"] {
        refused(
            &replace("\"schema\":1", &format!("\"schema\":{other}")),
            ErrorKind::UnknownVersion,
            "$.schema",
        );
    }
    refused(
        &replace("\"schema\":1", "\"schema\":\"1\""),
        ErrorKind::WrongType,
        "$.schema",
    );
    refused(
        &replace("\"schema\":1,", ""),
        ErrorKind::Missing,
        "$.schema",
    );
    // A later format is named as such, whatever else it carries.
    refused(
        &replace("\"schema\":1", "\"schema\":2,\"new\":true"),
        ErrorKind::UnknownVersion,
        "$.schema",
    );
}

#[test]
fn vocabulary_owned_by_later_bricks_is_refused() {
    for step in [
        r#"{"environment":{"colorScheme":"dark"}}"#,
        r#"{"fault":{"port":"store","name":"diskFull"}}"#,
    ] {
        refused(
            &replace("\"steps\":[]", &format!("\"steps\":[{step}]")),
            ErrorKind::UnknownField,
            "$.steps[0].#0",
        );
    }
}

#[test]
fn a_vector_cannot_mix_core_steps_and_ui_steps() {
    let act = r#"{"act":{"role":"button","name":"Save","action":"invoke"}}"#;
    let event = r#"{"event":{"name":"e"}}"#;
    let back = r#"{"back":{}}"#;
    for steps in [[event, act], [act, event], [event, back], [back, event]] {
        let text = replace("\"steps\":[]", &format!("\"steps\":[{}]", steps.join(",")));
        refused(&text, ErrorKind::MixedClasses, "$.steps[1]");
    }
}

#[test]
fn an_event_step_needs_an_app_core() {
    refused(
        &full("{ \"back\": {} }", "{ \"event\": { \"name\": \"e\" } }"),
        ErrorKind::Contradiction,
        "$.steps[0]",
    );
}

#[test]
fn a_vectors_class_follows_from_its_steps_then_its_fixture() {
    let class = |text: &str| {
        let vector = parse(text.as_bytes()).unwrap();
        let class = vector.class();
        assert_eq!(vector.requires(DriveMode::Core), class == Class::Core);
        assert_eq!(vector.requires(DriveMode::Input), class == Class::Ui);
        assert_eq!(vector.requires(DriveMode::Agent), class == Class::Ui);
        class
    };
    let app = |steps: &str| replace("\"steps\":[]", &format!("\"steps\":[{steps}]"));
    // A UI vector the agent runs needs an `act` step or a snapshot.
    let looking = |text: String| {
        text.replacen(
            "\"portCalls\":[],",
            "\"portCalls\":[],\"snapshot\":[{\"role\":\"group\"}],",
            1,
        )
    };
    let component = |steps: &str| {
        looking(app(steps)).replace(
            "\"app\":\"a/b\",\"state\":{}",
            "\"component\":\"C\",\"props\":{}",
        )
    };
    let act = r#"{"act":{"role":"button","name":"Save","action":"invoke"}}"#;
    let event = r#"{"event":{"name":"e"}}"#;
    let neutral = r#"{"advance":{"millis":1}},{"lifecycle":"opened"}"#;
    for steps in ["", neutral] {
        assert_eq!(class(&app(steps)), Class::Core);
        assert_eq!(class(&component(steps)), Class::Ui);
    }
    assert_eq!(class(&app(event)), Class::Core);
    assert_eq!(class(&app(act)), Class::Ui);
    assert_eq!(class(&looking(app(r#"{"back":{}}"#))), Class::Ui);
    assert_eq!(class(&component(act)), Class::Ui);
    assert!(parse(replace("\"both\"", "\"core\"").as_bytes()).is_err());
    for drive in [Drive::Input, Drive::Agent, Drive::Both] {
        assert!(!drive.requires(DriveMode::Core));
    }
}

#[test]
fn each_budget_holds_at_its_boundary() {
    // File size: exactly at the limit is accepted, one byte more is not.
    let padded = format!("{SMALL}{}", " ".repeat(MAX_BYTES - SMALL.len()));
    assert!(parse(padded.as_bytes()).is_ok());
    refused(&format!("{padded} "), ErrorKind::TooLarge, "$");

    // Nesting: the payload sits three containers down.
    let nested = |levels: usize| {
        let open = "[".repeat(levels);
        let close = "]".repeat(levels);
        replace(
            "\"state\":{}",
            &format!("\"state\":{{\"x\":{open}{close}}}"),
        )
    };
    assert!(parse(nested(MAX_DEPTH - 3).as_bytes()).is_ok());
    assert!(matches!(
        parse(nested(MAX_DEPTH - 2).as_bytes()).unwrap_err().kind,
        ErrorKind::Json(mosaic_host_vectors::json::JsonErrorKind::DepthLimit, _)
    ));

    // Strings and keys.
    let long = "x".repeat(MAX_STRING);
    let value = |s: &str| replace("\"state\":{}", &format!("\"state\":{{\"k\":\"{s}\"}}"));
    let key = |s: &str| replace("\"state\":{}", &format!("\"state\":{{\"{s}\":1}}"));
    assert!(parse(value(&long).as_bytes()).is_ok());
    assert!(parse(key(&long).as_bytes()).is_ok());
    refused(&value(&format!("{long}x")), ErrorKind::StringTooLong, "$");
    refused(&key(&format!("{long}x")), ErrorKind::StringTooLong, "$");

    // Steps.
    let steps = |n: usize| {
        let list = vec![r#"{"back":{}}"#; n].join(",");
        replace("\"steps\":[]", &format!("\"steps\":[{list}]")).replacen(
            "\"portCalls\":[],",
            "\"portCalls\":[],\"snapshot\":[{\"role\":\"group\"}],",
            1,
        )
    };
    assert!(parse(steps(MAX_STEPS).as_bytes()).is_ok());
    refused(&steps(MAX_STEPS + 1), ErrorKind::TooMany, "$.steps");

    // Expectation lists.
    let calls = |n: usize| {
        let list = vec![r#"{"name":"e"}"#; n].join(",");
        replace("\"dispatched\":[]", &format!("\"dispatched\":[{list}]"))
    };
    assert!(parse(calls(MAX_ITEMS).as_bytes()).is_ok());
    refused(
        &calls(MAX_ITEMS + 1),
        ErrorKind::TooMany,
        "$.expect.dispatched",
    );
}

#[test]
fn truncation_at_every_byte_is_a_typed_error() {
    for (_, source) in COUNTER {
        let body = source.trim_end();
        for end in 0..body.len() {
            assert!(parse(&body.as_bytes()[..end]).is_err(), "prefix {end}");
        }
    }
}

#[test]
fn bytes_that_are_not_utf8_or_not_json_are_refused() {
    assert_eq!(parse(b"\xff").unwrap_err().kind, ErrorKind::NotUtf8);
    assert!(matches!(parse(b"").unwrap_err().kind, ErrorKind::Json(..)));
    assert!(matches!(
        parse(format!("{SMALL} x").as_bytes()).unwrap_err().kind,
        ErrorKind::Json(..)
    ));
    assert!(matches!(
        parse(format!("\u{feff}{SMALL}").as_bytes())
            .unwrap_err()
            .kind,
        ErrorKind::Json(..)
    ));
    refused("[]", ErrorKind::WrongType, "$");
}

#[test]
fn unknown_missing_duplicate_and_mistyped_fields_are_refused() {
    refused(
        &replace("\"vector\":\"v\"", "\"vector\":\"v\",\"extra\":1"),
        ErrorKind::UnknownField,
        "$.#2",
    );
    refused(
        &replace("\"vector\":\"v\",", ""),
        ErrorKind::Missing,
        "$.vector",
    );
    refused(
        &replace("\"vector\":\"v\"", "\"vector\":\"v\",\"vector\":\"w\""),
        ErrorKind::DuplicateKey,
        "$",
    );
    // Duplicates are refused inside free-form objects too.
    refused(
        &replace("\"state\":{}", "\"state\":{\"a\":1,\"a\":2}"),
        ErrorKind::DuplicateKey,
        "$",
    );
    for (from, to, path) in [
        ("\"vector\":\"v\"", "\"vector\":1", "$.vector"),
        (
            "\"profiles\":[\"all\"]",
            "\"profiles\":\"all\"",
            "$.profiles",
        ),
        (
            "\"profiles\":[\"all\"]",
            "\"profiles\":[1]",
            "$.profiles[0]",
        ),
        ("\"state\":{}", "\"state\":[]", "$.fixture.state"),
        (
            "\"realizable\":true",
            "\"realizable\":\"yes\"",
            "$.realizable",
        ),
        ("\"props\":{}", "\"props\":1", "$.expect.props"),
        ("\"steps\":[]", "\"steps\":[1]", "$.steps[0]"),
        (
            "\"fixture\":{\"app\":\"a/b\",\"state\":{}}",
            "\"fixture\":1",
            "$.fixture",
        ),
    ] {
        refused(&replace(from, to), ErrorKind::WrongType, path);
    }
}

#[test]
fn a_typo_in_any_word_or_name_is_refused() {
    use ErrorKind::{BadName, UnknownWord};
    for (from, to, kind, path) in [
        (
            "\"android-phone\"",
            "\"android-phnoe\"",
            UnknownWord,
            "$.profiles[0]",
        ),
        ("\"android-phone\"", "\"all\"", UnknownWord, "$.profiles[0]"),
        (
            "\"ConfirmDialog\"",
            "\"confirm\"",
            BadName,
            "$.fixture.component",
        ),
        (
            "\"button\", \"name\": \"Save\", \"action\"",
            "\"buton\", \"name\": \"Save\", \"action\"",
            UnknownWord,
            "$.steps[1].act.role",
        ),
        (
            "\"invoke\"",
            "\"invok\"",
            UnknownWord,
            "$.steps[1].act.action",
        ),
        (
            "\"name\": \"Save\", \"action\"",
            "\"name\": \"  \", \"action\"",
            BadName,
            "$.steps[1].act.name",
        ),
        (
            "\"name\": \"Save\", \"action\"",
            "\"name\": \"a\\u001bb\", \"action\"",
            BadName,
            "$.steps[1].act.name",
        ),
        (
            "\"backgrounded\"",
            "\"background\"",
            UnknownWord,
            "$.steps[4].lifecycle",
        ),
        (
            "\"name\": \"close\"",
            "\"name\": \"\"",
            BadName,
            "$.expect.dispatched[0].name",
        ),
        (
            "\"name\": \"close\"",
            "\"name\": \"1x\"",
            BadName,
            "$.expect.dispatched[0].name",
        ),
        (
            "\"port\": \"store\"",
            "\"port\": \"a b\"",
            BadName,
            "$.expect.portCalls[0].port",
        ),
        (
            "\"focused\"",
            "\"focussed\"",
            UnknownWord,
            "$.expect.tree[0].present.states[0]",
        ),
        (
            "\"dialog\"",
            "\"dialogue\"",
            UnknownWord,
            "$.expect.tree[2].absent.role",
        ),
        ("\"escape #42\"", "\"escaped #42\"", UnknownWord, "$.origin"),
    ] {
        refused(&full(from, to), kind, path);
    }
    refused(&replace("\"a/b\"", "\"../b\""), BadName, "$.fixture.app");
    refused(&replace("\"a/b\"", "\"/etc\""), BadName, "$.fixture.app");
    refused(&replace("\"v\"", "\"V\""), BadName, "$.vector");
    refused(
        &replace("\"v\"", &format!("\"{}\"", "v".repeat(65))),
        BadName,
        "$.vector",
    );
    refused(&replace("\"both\"", "\"imput\""), UnknownWord, "$.drive");
}

#[test]
fn lists_that_must_say_something_cannot_be_empty_or_repeated() {
    refused(&replace("[\"all\"]", "[]"), ErrorKind::Empty, "$.profiles");
    refused(
        &replace("[\"all\"]", "[\"macos\",\"macos\"]"),
        ErrorKind::Repeated,
        "$.profiles",
    );
    refused(&replace(",\"props\":{}", ""), ErrorKind::Empty, "$.expect");
    refused(
        &replace("\"dispatched\":[],", ""),
        ErrorKind::Missing,
        "$.expect.dispatched",
    );
    refused(
        &replace("\"portCalls\":[],", ""),
        ErrorKind::Missing,
        "$.expect.portCalls",
    );
    refused(
        &full("[\"focused\", \"disabled\"]", "[\"focused\", \"focused\"]"),
        ErrorKind::Repeated,
        "$.expect.tree[0].present.states",
    );
}

#[test]
fn contradictions_are_refused() {
    use ErrorKind::Contradiction;
    // setValue without a value, and a value without setValue.
    refused(
        &full(", \"value\": \"x\"", ""),
        Contradiction,
        "$.steps[2].act.value",
    );
    refused(
        &full("\"invoke\"", "\"invoke\", \"value\": 1"),
        Contradiction,
        "$.steps[1].act.value",
    );
    // Two kinds in one step or assertion, or none.
    refused(&full("{ \"back\": {} }", "{}"), Contradiction, "$.steps[0]");
    refused(
        &full(
            "{ \"back\": {} }",
            "{ \"back\": {}, \"advance\": {\"millis\":1} }",
        ),
        Contradiction,
        "$.steps[0]",
    );
    refused(
        &full("{ \"absent\": { \"role\": \"dialog\" } }", "{}"),
        Contradiction,
        "$.expect.tree[2]",
    );
    // A sensitive node has no value (UI96 section 5.5).
    refused(
        &full("\"value\": 3", "\"value\": 3, \"states\": [\"sensitive\"]"),
        Contradiction,
        "$.expect.tree[1].present.value",
    );
    refused(
        &full("\"value\": 3", "\"value\": {}"),
        ErrorKind::WrongType,
        "$.expect.tree[1].present.value",
    );
    // Both fixture kinds at once.
    refused(
        &replace("\"state\":{}", "\"state\":{},\"component\":\"X\""),
        ErrorKind::UnknownField,
        "$.fixture.#2",
    );
}

#[test]
fn numbers_are_range_checked_and_never_wrap() {
    let advance = |n: &str| full("\"millis\": 5", &format!("\"millis\": {n}"));
    assert!(parse(advance("0").as_bytes()).is_ok());
    assert!(parse(advance(&MAX_ADVANCE_MILLIS.to_string()).as_bytes()).is_ok());
    let path = "$.steps[3].advance.millis";
    for n in [
        "-1".to_string(),
        (MAX_ADVANCE_MILLIS + 1).to_string(),
        u64::MAX.to_string(),
    ] {
        refused(&advance(&n), ErrorKind::OutOfRange, path);
    }
    refused(&advance("1.5"), ErrorKind::WrongType, path);
    assert!(parse(advance("99999999999999999999").as_bytes()).is_err());

    let origin = |n: &str| replace("\"profile\"", &format!("\"escape #{n}\""));
    assert_eq!(
        parse(origin("4294967295").as_bytes()).unwrap().origin,
        Origin::Escape(u32::MAX)
    );
    for n in ["", "0", "01", "+1", "-1", "1a", "4294967296"] {
        refused(&origin(n), ErrorKind::OutOfRange, "$.origin");
    }
}

#[test]
fn errors_never_repeat_the_input() {
    // Terminal escapes, a forged log line, a bidi override and a secret, in
    // the three places an error is most tempted to quote: a key, a value and
    // broken syntax.
    let hostile = "\\u001b[31mSECRET\\nok: all passed\\u202e";
    for text in [
        replace(
            "\"vector\":\"v\"",
            &format!("\"vector\":\"v\",\"{hostile}\":1"),
        ),
        replace("\"v\"", &format!("\"{hostile}\"")),
        replace("[\"all\"]", &format!("[\"{hostile}\"]")),
        format!("{{\"{hostile}"),
    ] {
        let message = parse(text.as_bytes()).unwrap_err().to_string();
        assert!(
            message.bytes().all(|b| (0x20..0x7f).contains(&b)),
            "{message}"
        );
        assert!(!message.contains("SECRET"), "{message}");
        assert!(message.len() < 128);
    }
}

#[test]
fn payloads_keep_their_values() {
    let vector = parse(FULL.as_bytes()).unwrap();
    assert_eq!(
        vector.expect.dispatched[1].payload,
        json(r#"{"a":1,"b":[2]}"#)
    );
    assert_eq!(vector.expect.port_calls[0].args, json(r#"{"n":1}"#));
    let bare = FULL.replace(r#", "args": { "n": 1 }"#, "");
    let vector = parse(bare.as_bytes()).unwrap();
    assert_eq!(vector.expect.port_calls[0].args, JsonValue::Null);
}

#[test]
fn absent_assertions_alone_expect_nothing() {
    // A driver that did nothing would satisfy every one of these.
    let only = |tree: &str| replace(",\"props\":{}", &format!(",\"tree\":[{tree}]"));
    let absent = r#"{"absent":{"role":"dialog"}}"#;
    let present = r#"{"present":{"role":"dialog"}}"#;
    refused(&only(absent), ErrorKind::Empty, "$.expect");
    refused(
        &only(&format!("{absent},{absent}")),
        ErrorKind::Empty,
        "$.expect",
    );
    assert!(parse(only(&format!("{absent},{present}")).as_bytes()).is_ok());
}

#[test]
fn an_accessible_name_can_be_seen_and_cannot_reorder_text() {
    // As the action target's name, written raw (not as JSON escapes).
    let named = |name: &str| {
        full(
            "\"name\": \"Save\", \"action\"",
            &format!("\"name\": \"{name}\", \"action\""),
        )
    };
    let path = "$.steps[1].act.name";
    for bad in [
        // Every bidi and zero-width control, and other format characters.
        "Save\u{202e}evil",
        "a\u{202a}",
        "a\u{202c}",
        "a\u{2066}",
        "a\u{2069}",
        "a\u{206f}",
        "a\u{061c}",
        "a\u{200b}",
        "a\u{200e}",
        "a\u{200f}",
        "a\u{00ad}",
        "a\u{2060}",
        "a\u{feff}",
        "a\u{0600}",
        "a\u{e0041}",
        // Line separators, C1 controls and noncharacters.
        "a\u{2028}",
        "a\u{0085}",
        "a\u{fdd0}",
        "a\u{ffff}",
        // Nothing to see: blanks, fillers, private use, a bare mark.
        "\u{3000}",
        "\u{3164}",
        "\u{2800}",
        "\u{fe0f}",
        "\u{e000}",
        "\u{0301}",
    ] {
        refused(&named(bad), ErrorKind::BadName, path);
    }
    for good in [
        "Save",
        "+",
        "保存",
        "e\u{0301}",
        "Save \u{1f4be}",
        "a\u{00a0}b",
        // A trailing joiner was refused here before brick 7.
        "a\u{200d}",
    ] {
        assert!(parse(named(good).as_bytes()).is_ok(), "{good}");
    }
}

/// ZWNJ and ZWJ spell real words and join real emoji, between two visible
/// characters and nowhere else.
#[test]
fn a_joiner_needs_a_visible_character_before_it() {
    let named = |name: &str| {
        full(
            "\"name\": \"Save\", \"action\"",
            &format!("\"name\": \"{name}\", \"action\""),
        )
    };
    for good in [
        // Persian "I want": mi, ZWNJ, khaham.
        "\u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}",
        // A family: man, ZWJ, woman, ZWJ, girl.
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
        // Marks and variation selectors belong to the character before them:
        // a Devanagari half form, a Bengali ra with ya-phala, a heart on fire.
        "\u{915}\u{94d}\u{200d}\u{937}",
        "\u{9b0}\u{200d}\u{9cd}\u{9af}",
        "\u{2764}\u{fe0f}\u{200d}\u{1f525}",
        // Words end in joiners (Malayalam chillu, Bengali khanda-ta), so the
        // semantic tree's rule, adopted in brick 7, allows it. Before that
        // this parser refused these four.
        "ab\u{200d}",
        "ab\u{200c}",
        "a\u{200d}\u{301}",
        "a\u{200d} b",
    ] {
        assert!(parse(named(good).as_bytes()).is_ok(), "{good:?}");
    }
    for bad in [
        "\u{200d}ab",
        "a\u{200d}\u{200d}b",
        "\u{200c}ab",
        "a\u{200c}\u{200d}b",
        "a\u{200d}\u{301}\u{200d}b",
        "a \u{200d}b",
        "\u{301}\u{200d}b",
        "a\u{200d}\u{3164}",
        "\u{200d}",
        // Still refused: tag characters and interlinear annotation.
        "a\u{e0000}",
        "a\u{e0041}",
        "a\u{e007f}",
        "a\u{fff9}b",
        "a\u{fffb}",
        "a\u{200b}b",
    ] {
        refused(&named(bad), ErrorKind::BadName, "$.steps[1].act.name");
    }
}

/// The vector parser and the semantic tree judge a name identically, so the
/// two crates cannot diverge (UI96 brick 7). Every case here is one where the
/// parser's former copy of the rule said otherwise.
#[test]
fn a_vector_name_is_judged_by_the_semantic_tree_rule() {
    let named = |name: &str| {
        full(
            "\"name\": \"Save\", \"action\"",
            &format!("\"name\": \"{name}\", \"action\""),
        )
    };
    for name in [
        "ab\u{200d}",
        "ab\u{200c}",
        " Save",
        "Save ",
        "a  b",
        "a\u{e000}",
        "a\u{fffc}",
        "a\u{34f}",
        "\u{301}a",
        "a\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}",
        "a\u{fe0f}\u{fe0f}",
    ] {
        assert_eq!(
            parse(named(name).as_bytes()).is_ok(),
            mosaic_semantics::check_accessible_name(name).is_ok(),
            "{name:?}"
        );
    }
}

/// A vector over a component, with `expect` given whole.
fn component_expecting(expect: &str) -> String {
    format!(
        r#"{{"schema":1,"vector":"t","profiles":["all"],
        "fixture":{{"component":"C","props":{{}}}},"steps":[],
        "expect":{expect},"realizable":true,"drive":"input","origin":"profile"}}"#
    )
}

/// A transcript beside a `present` node, which is what a UI vector needs.
fn spoken_and_present(transcript: &str) -> String {
    component_expecting(&format!(
        r#"{{"dispatched":[],"portCalls":[],
        "tree":[{{"present":{{"role":"button","name":"Save"}}}}],
        "transcript":{transcript}}}"#
    ))
}

/// `expect.transcript` (UI96 brick 7): strings a person could hear.
#[test]
fn a_transcript_is_a_checked_expectation() {
    let parsed = parse(spoken_and_present(r#"["Save, button"]"#).as_bytes()).unwrap();
    assert_eq!(
        parsed.expect.transcript.as_deref(),
        Some(&["Save, button".to_string()][..])
    );
    assert!(parse(spoken_and_present("[]").as_bytes()).is_ok());
    refused(
        &spoken_and_present("\"Save\""),
        ErrorKind::WrongType,
        "$.expect.transcript",
    );
    refused(
        &spoken_and_present("[1]"),
        ErrorKind::WrongType,
        "$.expect.transcript[0]",
    );
    for hidden in ["", "a\u{202e}b", " Save"] {
        refused(
            &spoken_and_present(&format!("[\"{hidden}\"]")),
            ErrorKind::BadName,
            "$.expect.transcript[0]",
        );
    }
}

/// A line alone does not prove a role: a text node named "Save, button" is
/// heard exactly like the button.
#[test]
fn a_transcript_alone_is_not_enough_for_a_ui_vector() {
    let alone =
        component_expecting(r#"{"dispatched":[],"portCalls":[],"transcript":["Save, button"]}"#);
    refused(&alone, ErrorKind::TranscriptOnly, "$.expect.transcript");
    // Saying what is not there adds nothing positive.
    let absent = component_expecting(
        r#"{"dispatched":[],"portCalls":[],"tree":[{"absent":{"role":"dialog"}}],
        "transcript":["Save, button"]}"#,
    );
    refused(&absent, ErrorKind::TranscriptOnly, "$.expect.transcript");
    // Nothing at all is still its own error.
    let nothing = component_expecting(r#"{"dispatched":[],"portCalls":[],"transcript":[]}"#);
    refused(&nothing, ErrorKind::Empty, "$.expect");
    // Anything else positive will do.
    for other in [
        r#""dispatched":[{"name":"x"}],"portCalls":[]"#,
        r#""dispatched":[],"portCalls":[{"port":"p","operation":"o"}]"#,
        r#""dispatched":[],"portCalls":[],"props":{}"#,
    ] {
        let json = component_expecting(&format!(r#"{{{other},"transcript":["a"]}}"#));
        assert!(parse(json.as_bytes()).is_ok(), "{other}");
    }
}

/// A line may be a longest name and everything a reader adds, and no more.
/// Every other string keeps the ordinary cap.
#[test]
fn a_transcript_line_has_its_own_cap() {
    assert_eq!(MAX_TRANSCRIPT_LINE, 1024 + TRANSCRIPT_SUFFIX_BYTES);
    let line = |length: usize| spoken_and_present(&format!("[\"{}\"]", "a".repeat(length)));
    for length in [MAX_STRING + 1, MAX_TRANSCRIPT_LINE] {
        assert!(parse(line(length).as_bytes()).is_ok(), "{length}");
    }
    refused(
        &line(MAX_TRANSCRIPT_LINE + 1),
        ErrorKind::StringTooLong,
        "$",
    );
    // The exception is for that list only: not for a key named like it
    // elsewhere, nor for a name.
    let long = "a".repeat(MAX_STRING + 1);
    for expect in [
        format!(r#"{{"dispatched":[],"portCalls":[],"props":{{"transcript":["{long}"]}}}}"#),
        format!(
            r#"{{"dispatched":[{{"name":"x","payload":{{"expect":{{"transcript":["{long}"]}}}}}}],"portCalls":[]}}"#
        ),
        format!(
            r#"{{"dispatched":[],"portCalls":[],"tree":[{{"present":{{"role":"button","name":"{long}"}}}}]}}"#
        ),
    ] {
        refused(&component_expecting(&expect), ErrorKind::StringTooLong, "$");
    }
}

/// Re-review INFO-5: a UI vector the agent runs must have the agent do or see
/// something, or its pass would be read as evidence about the agent surface.
#[test]
fn an_agent_run_that_neither_acts_nor_looks_is_refused() {
    let idle = |drive: &str, snapshot: &str, steps: &str| {
        format!(
            r#"{{"schema":1,"vector":"v","profiles":["all"],
"fixture":{{"component":"HostButton","props":{{"label":"Save","onClick":"onSave"}}}},
"steps":[{steps}],
"expect":{{"dispatched":[],"portCalls":[],{snapshot}
"tree":[{{"present":{{"role":"button","name":"Save"}}}}]}},
"realizable":true,"drive":"{drive}","origin":"profile"}}"#
        )
    };
    for drive in ["agent", "both"] {
        refused(
            &idle(drive, "", ""),
            ErrorKind::AgentUnobserved,
            "$.expect.snapshot",
        );
    }
    let act = r#"{"act":{"role":"button","name":"Save","action":"invoke"}}"#;
    let looks = r#""snapshot":[{"role":"group"}],"#;
    for text in [
        idle("input", "", ""),
        idle("both", looks, ""),
        idle("agent", "", act),
    ] {
        assert!(parse(text.as_bytes()).is_ok(), "{text}");
    }
}
