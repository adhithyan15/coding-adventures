//! The smaller parsers, on the inputs that take their less travelled paths.

use super::super::values::resolve_css_value;
use super::super::*;

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(String::from).collect()
}

fn style() -> HtmlComputedStyle {
    root_computed_style(&HtmlStyleContext::new(mosaic_html_theme()))
}

#[test]
fn background_sources_and_lengths() {
    assert_eq!(parse_background_source(" none "), None);
    assert_eq!(parse_background_source("nothing"), None);
    let stops = |source: &str| match parse_background_source(source) {
        Some(BackgroundSource::LinearGradient {
            angle_degrees,
            stops,
        }) => (angle_degrees, stops.len()),
        other => panic!("{source}: {other:?}"),
    };
    assert_eq!(stops("linear-gradient(red, blue)"), (180.0, 2));
    assert_eq!(
        stops("linear-gradient(90deg, red 10%, nonsense)"),
        (90.0, 1)
    );
    assert_eq!(stops("linear-gradient()"), (180.0, 0));

    let style = style();
    let length = |value| parse_background_length(value, &style);
    assert_eq!(length(None), None);
    assert_eq!(length(Some("auto")), None);
    assert_eq!(length(Some("x")), None);
    assert_eq!(length(Some("x%")), None);
    assert_eq!(length(Some("50%")), Some(LengthPercent::percent(0.5)));
    assert_eq!(length(Some("3")), Some(LengthPercent::length(3.0)));
    assert_eq!(length(Some("3px")), Some(LengthPercent::length(3.0)));
    assert_eq!(
        length(Some("2em")),
        Some(LengthPercent::length(2.0 * style.font.size))
    );
}

#[test]
fn background_layer_lists() {
    let mut styled = style();
    let mut set = |name: &str, value: &str| {
        styled
            .background_properties
            .insert(name.into(), words(value));
    };
    set("background-image", "url(a) , url(b) , url(c)");
    set("background-repeat", "repeat-y , repeat-x , space round");
    set("background-position", "");
    set("background-clip", "");
    let background = background_style_for_layout(&styled, Edges::default());
    let repeats = background
        .layers
        .iter()
        .map(|layer| (layer.repeat_x, layer.repeat_y))
        .collect::<Vec<_>>();
    assert_eq!(
        repeats,
        [
            (BackgroundRepeat::NoRepeat, BackgroundRepeat::Repeat),
            (BackgroundRepeat::Repeat, BackgroundRepeat::NoRepeat),
            (BackgroundRepeat::Space, BackgroundRepeat::Round),
        ]
    );
    assert_eq!(background.color_clip, BackgroundBox::Border);
}

#[test]
fn generated_functions_without_arguments_add_nothing() {
    // A call that names nothing is not a part, so no counter renders "0".
    for source in ["attr( )", "counter( )", "counters( )", "unknown( x )"] {
        assert_eq!(parse_generated_content(&words(source)), None, "{source}");
    }
    let parts = parse_generated_content(&words("counters( n )")).unwrap();
    assert_eq!(parts.len(), 1);
    // An unclosed call is not content at all.
    assert_eq!(parse_generated_content(&words("counter( n")), None);
}

#[test]
fn component_text_spacing() {
    assert_eq!(css_component_text(&words("a ( b , c ) d")), "a(b,c) d");
    assert_eq!(css_component_text(&words("rgb( 1 , 2 )")), "rgb(1,2)");
}

#[test]
fn import_forms() {
    let import = |source: &str| parse_stylesheet_import(words(source)).map(|found| found.href);
    assert_eq!(import("url( 'a' )"), Some("a".into()));
    assert_eq!(import("url 'b'"), Some("b".into()));
    assert_eq!(import("url(c)"), Some("c".into()));
    assert_eq!(import("\"d\" screen"), Some("d".into()));
    assert_eq!(import("e"), Some("e".into()));
    assert_eq!(import("url("), None);
    assert_eq!(import("\"\""), None);
    assert_eq!(import(""), None);
}

#[test]
fn quoted_strings() {
    assert_eq!(unquote_css_string("plain"), "plain");
    assert_eq!(unquote_css_string("'a\\'b' tail"), "a'b");
    assert_eq!(unquote_css_string("\"open\\"), "open\\");
}

#[test]
fn lengths_ratios_and_edges() {
    assert_eq!(parse_css_length(&words("0")), Some(0.0));
    assert_eq!(parse_css_length(&[]), None);
    assert_eq!(parse_css_length_in_context(&[], 1.0, 1.0, 1.0), None);
    assert_eq!(
        parse_css_length_in_context(&words("2REM"), 1.0, 5.0, 1.0),
        Some(10.0)
    );
    for (source, ratio) in [
        ("4 / 2", Some(2.0)),
        ("auto 3", Some(3.0)),
        ("0", None),
        ("-1", None),
        ("1 / 0", None),
        ("x / 1", None),
        ("1 / x", None),
    ] {
        assert_eq!(parse_aspect_ratio(&words(source)), ratio, "{source}");
    }
    let expand = |property: &str, value: &str| {
        expand_declaration(&Declaration {
            property: property.into(),
            value: words(value),
            important: false,
        })
        .len()
    };
    assert_eq!(expand("margin", ""), 0);
    assert_eq!(expand("margin", "1px"), 4);
    assert_eq!(expand("border-width", ""), 0);
    assert_eq!(expand("border-color", "red"), 4);
}

#[test]
fn a_custom_property_may_be_used_before_the_font_size() {
    let mut styled = style();
    let context = HtmlStyleContext::new(mosaic_html_theme());
    let priority = CascadePriority {
        important: false,
        specificity: Specificity::default(),
        order: 0,
    };
    let before = styled.font.size;
    let winners = HashMap::from([(
        "font-size".to_string(),
        (priority, words("var( --missing )")),
    )]);
    apply_declaration_winners(&mut styled, winners, &context);
    assert_eq!(styled.font.size, before);
    assert_eq!(
        resolve_css_value(&words("var( --missing"), &HashMap::new()),
        None
    );
}
