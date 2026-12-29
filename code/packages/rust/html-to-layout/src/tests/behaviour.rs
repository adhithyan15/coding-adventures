//! How browser render-node facts reach the layout tree.
//!
//! The render tree is a public structure, so these tests build the exact node
//! each branch is about rather than hoping some markup produces it.

use super::super::*;
use coding_adventures_html_parser::parse_browser_render_tree;

fn tree(html: &str) -> BrowserRenderTree {
    parse_browser_render_tree(html).unwrap()
}

fn node(html: &str) -> BrowserRenderNode {
    tree(html).children.remove(0)
}

/// A bare element node with nothing set but its role.
fn blank(role: &str) -> BrowserRenderNode {
    let mut node = node("<p>x</p>");
    node.role = role.into();
    node.name = Some("x".into());
    node.display = "block".into();
    node.children.clear();
    node.text = None;
    node.accessible_name = None;
    node
}

fn layout_of(children: Vec<BrowserRenderNode>, css: &str) -> LayoutNode {
    let context = HtmlStyleContext::with_author_stylesheets(mosaic_html_theme(), [css]).unwrap();
    html_render_tree_to_layout_with_style_context(
        &BrowserRenderTree {
            children,
            diagnostics: Vec::new(),
        },
        &context,
        &never_visited,
    )
}

fn all<'a>(node: &'a LayoutNode, into: &mut Vec<&'a LayoutNode>) {
    into.push(node);
    for child in &node.children {
        all(child, into);
    }
}

fn texts(node: &LayoutNode) -> Vec<String> {
    let mut nodes = Vec::new();
    all(node, &mut nodes);
    nodes
        .iter()
        .filter_map(|node| match &node.content {
            Some(Content::Text(text)) => Some(text.value.clone()),
            _ => None,
        })
        .collect()
}

fn html_of(node: &LayoutNode) -> &HashMap<String, ExtValue> {
    match node.ext.get("html") {
        Some(ExtValue::Map(values)) => values,
        other => panic!("no html metadata: {other:?}"),
    }
}

fn with_key<'a>(root: &'a LayoutNode, key: &str) -> Vec<&'a LayoutNode> {
    let mut nodes = Vec::new();
    all(root, &mut nodes);
    nodes
        .into_iter()
        .filter(|node| node.ext.contains_key(key))
        .collect()
}

#[test]
fn every_readable_attribute_answers_an_attribute_selector() {
    let mut full = blank("generic");
    let text = || Some("v".to_string());
    full.id = text();
    full.classes = vec!["v".into()];
    full.style = text();
    full.title = text();
    full.lang = text();
    full.dir = text();
    full.href = text();
    full.target = text();
    full.rel = text();
    full.src = text();
    full.alt = text();
    full.width = text();
    full.height = text();
    full.type_hint = text();
    full.media = text();
    full.value = text();
    full.placeholder = text();
    full.disabled = true;
    full.required = true;
    full.readonly = true;
    full.checked = true;
    full.selected = true;
    full.multiple = true;
    full.hidden = true;
    full.open = true;
    let strings = [
        "id",
        "class",
        "style",
        "title",
        "lang",
        "dir",
        "href",
        "target",
        "rel",
        "src",
        "alt",
        "width",
        "height",
        "type",
        "media",
        "value",
        "placeholder",
    ];
    let flags = [
        "disabled", "required", "readonly", "checked", "selected", "multiple", "hidden", "open",
    ];
    for name in strings {
        assert_eq!(node_attribute(&full, name).as_deref(), Some("v"), "{name}");
    }
    for name in flags {
        assert_eq!(node_attribute(&full, name).as_deref(), Some(""), "{name}");
        assert_eq!(node_attribute(&blank("generic"), name), None, "{name}");
    }
    assert_eq!(node_attribute(&full, "data-x"), None);
}

#[test]
fn attribute_matchers() {
    let mut node = blank("generic");
    node.title = Some("One two-three".into());
    let matches = |selector: &str| {
        let layout = layout_of(
            vec![{
                let mut node = node.clone();
                node.text = Some("t".into());
                node
            }],
            &format!("{selector}{{color:red;}}"),
        );
        let mut nodes = Vec::new();
        all(&layout, &mut nodes);
        nodes.iter().any(|node| {
            matches!(&node.content, Some(Content::Text(text)) if text.color == rgb(255, 0, 0))
        })
    };
    for yes in [
        "[title]",
        "[title=\"One two-three\"]",
        "[title=\"one TWO-THREE\" i]",
        "[title~=two-three]",
        "[title|=\"One two\"]",
        "[title^=One]",
        "[title$=three]",
        "[title*=\" two\"]",
    ] {
        assert!(matches(yes), "{yes}");
    }
    for no in [
        "[lang]",
        "[title=One]",
        "[title=\"one two-three\"]",
        "[title~=two]",
        "[title|=One]",
        "[title^=two]",
        "[title$=One]",
        "[title*=four]",
        "[title^=\"\"]",
        "[title$=\"\"]",
        "[title*=\"\"]",
    ] {
        assert!(!matches(no), "{no}");
    }
}

#[test]
fn hidden_subtrees_still_advance_the_indices_that_identify_later_ones() {
    let layout = layout_of(
        vec![
            node("<div hidden><details><summary>a</summary></details><dialog>b</dialog></div>"),
            node("<details><summary>c</summary></details>"),
            node("<dialog open>d</dialog>"),
        ],
        "",
    );
    let mut nodes = Vec::new();
    all(&layout, &mut nodes);
    let ints = |key: &str| {
        nodes
            .iter()
            .filter(|node| node.ext.contains_key("html"))
            .filter_map(|node| match html_of(node).get(key) {
                Some(ExtValue::Int(value)) => Some(*value),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(ints("disclosureIndex"), vec![1]);
    assert_eq!(ints("topLayerIndex"), vec![1]);
    assert_eq!(texts(&layout), ["•", "c", "d"]);
}

#[test]
fn a_hidden_control_is_not_laid_out() {
    let mut control = blank("control");
    control.control_type = Some("hidden".into());
    control.value = Some("secret".into());
    assert!(texts(&layout_of(vec![control], "")).is_empty());
}

#[test]
fn top_layer_surfaces_keep_authored_insets() {
    let surfaces = vec![
        node("<dialog open aria-modal=true>m</dialog>"),
        node("<dialog open>n</dialog>"),
    ];
    let layout = layout_of(
        surfaces,
        "dialog{top:1px;right:2px;} dialog{box-shadow:1px 1px;}",
    );
    // One backdrop for the modal dialog, then the two surfaces.
    assert_eq!(layout.children.len(), 3);
    for surface in &layout.children[1..] {
        let style = PositionedStyle::from_layout(surface);
        assert_eq!(style.insets.top, Some(1.0));
        assert_eq!(style.insets.right, Some(2.0));
        assert_eq!(style.insets.left, None);
        assert_eq!(style.insets.bottom, None);
    }
    let defaulted = layout_of(vec![node("<dialog open>n</dialog>")], "");
    let style = PositionedStyle::from_layout(&defaulted.children[0]);
    assert_eq!(
        (style.insets.top, style.insets.left),
        (Some(24.0), Some(24.0))
    );
    let other_sides = layout_of(
        vec![node("<dialog open>n</dialog>")],
        "dialog{bottom:3px;left:4px;}",
    );
    let style = PositionedStyle::from_layout(&other_sides.children[0]);
    assert_eq!((style.insets.top, style.insets.left), (None, Some(4.0)));
}

#[test]
fn elements_without_children_fall_back_to_their_own_text() {
    let with = |set: fn(&mut BrowserRenderNode)| {
        let mut element = blank("generic");
        set(&mut element);
        texts(&layout_of(vec![element], ""))
    };
    assert_eq!(with(|node| node.text = Some("text".into())), ["text"]);
    assert_eq!(
        with(|node| node.accessible_name = Some("name".into())),
        ["name"]
    );
    assert_eq!(with(|node| node.value = Some("value".into())), ["value"]);
    assert_eq!(with(|node| node.alt = Some("alt".into())), ["alt"]);
    assert!(with(|node| node.alt = Some(String::new())).is_empty());
    assert!(with(|_| {}).is_empty());
}

#[test]
fn flattening_beyond_the_depth_limit_keeps_text_in_order_and_hidden_text_out() {
    fn wrap(mut inner: BrowserRenderNode, levels: usize) -> BrowserRenderNode {
        for _ in 0..levels {
            let mut outer = blank("generic");
            outer.children = vec![inner];
            inner = outer;
        }
        inner
    }
    let text = |value: &str| {
        let mut node = blank("generic");
        node.text = Some(value.into());
        node
    };
    let depth_of = |root: &LayoutNode| {
        fn depth(node: &LayoutNode) -> usize {
            1 + node.children.iter().map(depth).max().unwrap_or(0)
        }
        depth(root)
    };
    let mut bottom = blank("generic");
    let mut hidden = blank("generic");
    hidden.hidden = true;
    hidden.children = vec![text("no-hidden")];
    let mut closed = blank("generic");
    closed.disclosure_kind = Some("details".into());
    closed.children = vec![text("no-closed")];
    let mut popover = blank("generic");
    popover.popover = Some("auto".into());
    popover.children = vec![text("no-popover")];
    bottom.children = vec![text("one"), hidden, closed, popover, wrap(text("two"), 5)];

    let limit = limits::MAX_TREE_DEPTH;
    // One below, at and above the limit: the text is the same either way.
    for levels in [limit - 3, limit - 2, limit - 1, limit, limit + 1] {
        let layout = layout_of(vec![wrap(bottom.clone(), levels)], "");
        assert_eq!(texts(&layout), ["one", "Details", "two"], "{levels}");
        // The root, at most `limit + 1` levels of elements, and a text box.
        assert!(depth_of(&layout) <= limit + 3, "{levels}");
    }
}

#[test]
fn generated_boxes_are_optional_and_bounded() {
    let item = || node("<ul><li>i</li></ul>");
    let of = |css: &str| texts(&layout_of(vec![item()], css));
    assert_eq!(of(""), ["•", "i"]);
    assert_eq!(of("li::marker{display:none;}"), ["i"]);
    assert_eq!(of("li::marker{content:\"m\";}"), ["m", "i"]);
    assert_eq!(of("li::marker{content:attr(title);}"), ["i"]);
    assert_eq!(of("li{list-style:none;}"), ["i"]);
    assert_eq!(of("li{list-style-position:inside;}"), ["• ", "i"]);
    assert_eq!(of("li::before{content:\"b\";display:none;}"), ["•", "i"]);
    assert_eq!(of("li::after{content:attr(title);}"), ["•", "i"]);
    assert_eq!(of("li::after{content:\"a\";}"), ["•", "i", "a"]);

    let long = "x".repeat(limits::MAX_GENERATED_TEXT_BYTES);
    let titled = |title: &str, css: &str| {
        let mut list = item();
        list.children[0].title = Some(title.into());
        texts(&layout_of(vec![list], css))
    };
    for css in [
        "li::after{content:attr(title);}",
        "li::marker{content:attr(title);}",
    ] {
        assert_eq!(titled(&long, css).iter().filter(|t| **t == long).count(), 1);
        let longer = format!("{long}x");
        assert!(!titled(&longer, css).contains(&longer), "{css}");
    }

    let parts = |count: usize| "\"a\" ".repeat(count);
    let max = limits::MAX_CONTENT_PARTS;
    for (count, shown) in [(max - 1, true), (max, true), (max + 1, false)] {
        let css = format!("li::after{{content:{};}}", parts(count));
        assert_eq!(of(&css).len() == 3, shown, "{count}");
    }
}

#[test]
fn generated_boxes_carry_their_own_paint_and_wrap_leaf_content() {
    let css = "p::after{content:\"a\";filter:blur(1px);border-radius:2px;background:red;}";
    let layout = layout_of(vec![node("<p>t</p>")], css);
    assert_eq!(texts(&layout), ["t", "a"]);
    let generated = with_key(&layout, "generated");
    assert_eq!(generated.len(), 1);
    assert!(generated[0].ext.contains_key("effects"));
    assert!(generated[0].ext.contains_key("backgrounds"));

    // A leaf with content of its own becomes the first child of a new box.
    let mut leaf = blank("generic");
    leaf.text = Some("leaf".into());
    let layout = layout_of(vec![leaf], "x::before{content:\"b\";}");
    assert_eq!(texts(&layout), ["b", "leaf"]);
    assert!(layout.children[0].content.is_none());
}

#[test]
fn document_level_effects_and_backgrounds_apply_to_the_root() {
    let layout = layout_of(
        vec![],
        "body{opacity:0.5;border-top:1px solid;} :root{color:red;}",
    );
    assert!(layout.ext.contains_key("effects"));
    assert!(layout.ext.contains_key("backgrounds"));
    let plain = layout_of(vec![], "");
    assert!(!plain.ext.contains_key("effects"));
    assert!(!plain.ext.contains_key("backgrounds"));
    let rounded = layout_of(vec![], "body{border-radius:2px;}");
    assert!(rounded.ext.contains_key("backgrounds"));
}

#[test]
fn list_ordinals() {
    let markers = |html: &str| {
        texts(&layout_of(vec![node(html)], ""))
            .into_iter()
            .filter(|text| text.ends_with('.'))
            .collect::<Vec<_>>()
    };
    assert_eq!(markers("<ol><li>a<li>b</ol>"), ["1.", "2."]);
    assert_eq!(markers("<ol reversed><li>a<li>b</ol>"), ["2.", "1."]);
    assert_eq!(
        markers("<ol start=5><li>a<li value=9>b<li>c</ol>"),
        ["5.", "9.", "10."]
    );
    assert_eq!(markers("<ol start=x><li value=y>a</ol>"), ["1."]);
    // Other children of a list do not count, and a lone item starts at one.
    let mut list = node("<ol><li>a<li>b</ol>");
    list.children.insert(1, blank("generic"));
    let stray = list.children[2].clone();
    assert_eq!(
        ConversionState::default().list_item_ordinal(&list.children[2], &[&list]),
        2
    );
    assert_eq!(ConversionState::default().list_item_ordinal(&stray, &[]), 1);
    // An item that is not a child of the list counts past the last one.
    assert_eq!(
        ConversionState::default().list_item_ordinal(&stray, &[&list]),
        3
    );
}

#[test]
fn marker_style_comes_from_the_item_then_the_list() {
    let mut item = blank("list_item");
    let mut list = blank("list");
    assert_eq!(html_marker_style(&item, &[&list]), None);
    assert_eq!(html_marker_style(&item, &[]), None);
    for (kind, expected) in [
        ("ordered", CounterStyle::Decimal),
        ("unordered", CounterStyle::Disc),
        ("menu", CounterStyle::Disc),
        ("directory", CounterStyle::Disc),
    ] {
        list.list_kind = Some(kind.into());
        assert_eq!(html_marker_style(&item, &[&list]), Some(expected), "{kind}");
    }
    list.list_marker_type = Some("I".into());
    assert_eq!(
        html_marker_style(&item, &[&list]),
        Some(CounterStyle::UpperRoman)
    );
    item.list_marker_type = Some("square".into());
    assert_eq!(
        html_marker_style(&item, &[&list]),
        Some(CounterStyle::Square)
    );
}

#[test]
fn control_defaults_reflect_state() {
    let style_of = |set: fn(&mut BrowserRenderNode)| {
        let mut control = blank("control");
        set(&mut control);
        let context = HtmlStyleContext::new(mosaic_html_theme());
        let root = root_computed_style(&context);
        style_for_node(
            &control,
            &Cascade::new(&context, u64::MAX),
            &root,
            &[],
            None,
            &never_visited,
        )
    };
    let grey = rgb(112, 112, 112);
    let text = style_of(|_| {});
    assert_eq!(text.background, Some(rgb(255, 255, 255)));
    assert_eq!(text.border_width, edges_all(1.0));
    for name in ["button", "select"] {
        let mut control = blank("control");
        control.name = Some(name.into());
        let mut style = root_computed_style(&HtmlStyleContext::new(mosaic_html_theme()));
        apply_control_ua_defaults(&mut style, &control);
        assert_eq!(style.background, Some(rgb(224, 224, 224)), "{name}");
    }
    assert_eq!(
        style_of(|node| node.placeholder = Some("p".into())).color,
        grey
    );
    assert_ne!(
        style_of(|node| {
            node.placeholder = Some("p".into());
            node.value = Some("v".into());
        })
        .color,
        grey
    );
    assert_eq!(
        style_of(|node| node.control_focused = true).border_width,
        edges_all(2.0)
    );
    let disabled = style_of(|node| node.disabled = true);
    assert_eq!(disabled.color, grey);
    assert_eq!(disabled.background, Some(rgb(235, 235, 235)));
    // ARIA describes a control; it does not change how it is drawn.
    assert_ne!(
        style_of(|node| node.aria_disabled = Some("true".into())).color,
        grey
    );
    let mut untouched = root_computed_style(&HtmlStyleContext::new(mosaic_html_theme()));
    let before = untouched.clone();
    apply_control_ua_defaults(&mut untouched, &blank("generic"));
    assert_eq!(untouched, before);

    assert_eq!(control_kind(&blank("control")), ControlKind::Text);
    let mut area = blank("control");
    area.name = Some("textarea".into());
    assert_eq!(control_kind(&area), ControlKind::TextArea);

    // An empty control still has a line to put a caret on.
    let mut empty = blank("control");
    empty.control_type = Some("text".into());
    assert_eq!(texts(&layout_of(vec![empty], "")), ["\u{200b}"]);
}

#[test]
fn size_hints() {
    let widths = |css: &str, set: fn(&mut BrowserRenderNode)| {
        let mut element = blank("generic");
        set(&mut element);
        let layout = layout_of(vec![element], css);
        let child = &layout.children[0];
        (child.width, child.height)
    };
    let fixed = |value| Some(SizeValue::Fixed(value));
    let none: fn(&mut BrowserRenderNode) = |_| {};
    assert_eq!(widths("", none).0, Some(SizeValue::Fill));
    for display in ["list-item", "flex", "grid", "table-row"] {
        let css = format!("x{{display:{display};}}");
        assert_eq!(widths(&css, none).0, Some(SizeValue::Fill), "{display}");
    }
    assert_eq!(widths("x{display:inline;}", none).0, Some(SizeValue::Wrap));
    assert_eq!(
        widths("x{width:10px;padding:1px;border-left:2px;}", none).0,
        fixed(14.0)
    );
    assert_eq!(
        widths("x{width:10px;padding:1px;box-sizing:border-box;}", none).0,
        fixed(10.0)
    );
    assert_eq!(
        widths("x{width:25%;}", none).0,
        Some(SizeValue::Percent(0.25))
    );
    let attributes: fn(&mut BrowserRenderNode) = |node| {
        node.width = Some("30px".into());
        node.height = Some("40".into());
    };
    assert_eq!(widths("", attributes), (fixed(30.0), fixed(40.0)));
    let invalid: fn(&mut BrowserRenderNode) = |node| {
        node.width = Some("-3".into());
        node.height = Some("inf".into());
    };
    assert_eq!(
        widths("", invalid),
        (Some(SizeValue::Fill), Some(SizeValue::Wrap))
    );
}

#[test]
fn table_spans_come_from_attributes_and_are_bounded() {
    let style = root_computed_style(&HtmlStyleContext::new(mosaic_html_theme()));
    let item = |colspan: Option<&str>, span: Option<&str>, rowspan: Option<&str>| {
        let mut cell = blank("table_cell");
        cell.colspan = colspan.map(String::from);
        cell.span = span.map(String::from);
        cell.rowspan = rowspan.map(String::from);
        let item = table_item_for_node(&cell, &style);
        (item.column_span, item.row_span)
    };
    assert_eq!(item(None, None, None), (1, 1));
    assert_eq!(item(Some("2"), Some("9"), Some("3")), (2, 3));
    assert_eq!(item(Some("0"), Some("4"), Some("x")), (4, 1));
    assert_eq!(item(Some("99999"), None, Some("99999")), (1024, 65_534));
}

#[test]
fn html_metadata_records_activation_access_and_focus() {
    let mut button = blank("control");
    button.command_for = Some("menu".into());
    button.command = Some("show".into());
    button.accesskey = vec!["k".into()];
    let mut popover_button = blank("control");
    popover_button.popover_target = Some("pop".into());
    let mut explicit = popover_button.clone();
    explicit.popover_target_action = Some("hide".into());
    let layout = layout_of(vec![button, popover_button, explicit], "");
    let string = |index: usize, key: &str| match html_of(&layout.children[index]).get(key) {
        Some(ExtValue::Str(value)) => value.clone(),
        other => panic!("{key}: {other:?}"),
    };
    assert_eq!(string(0, "activationTarget"), "menu");
    assert_eq!(string(0, "activationCommand"), "show");
    assert_eq!(string(1, "activationCommand"), "popover-toggle");
    assert_eq!(string(2, "activationCommand"), "popover-hide");
    assert_eq!(
        html_of(&layout.children[0]).get("accessOrder"),
        Some(&ExtValue::Int(0))
    );
    assert!(html_of(&layout.children[0]).contains_key("accessKeys"));
}

/// Anything that makes an element inert takes it out of both orders.
#[test]
fn inert_hidden_and_disabled_elements_are_not_reachable() {
    let reachable = |set: fn(&mut BrowserRenderNode)| {
        let mut control = blank("control");
        control.accesskey = vec!["k".into()];
        set(&mut control);
        (
            sequential_focus_order(&control).is_some(),
            access_key_eligible(&control),
        )
    };
    assert_eq!(reachable(|_| {}), (true, true));
    assert_eq!(reachable(|node| node.disabled = true), (false, false));
    assert_eq!(reachable(|node| node.hidden = true), (false, false));
    assert_eq!(reachable(|node| node.inert = true), (false, false));
    // ARIA takes nothing out of either order.
    assert_eq!(reachable(|node| node.aria_hidden = true), (true, true));
    assert_eq!(
        reachable(|node| node.aria_disabled = Some("true".into())),
        (true, true)
    );
    assert_eq!(reachable(|node| node.accesskey.clear()), (true, false));
    assert_eq!(
        reachable(|node| node.tabindex = Some("-1".into())),
        (false, true)
    );

    let focusable = |set: fn(&mut BrowserRenderNode)| {
        let mut element = blank("generic");
        set(&mut element);
        sequential_focus_order(&element)
    };
    assert_eq!(focusable(|_| {}), None);
    assert_eq!(focusable(|node| node.focusable = Some(true)), Some(0));
    assert_eq!(
        focusable(|node| node.editing_mode = Some("true".into())),
        Some(0)
    );
    assert_eq!(
        focusable(|node| node.disclosure_kind = Some("summary".into())),
        Some(0)
    );
    assert_eq!(focusable(|node| node.role = "link".into()), None);
    assert_eq!(
        focusable(|node| {
            node.role = "image_map_area".into();
            node.href = Some(String::new());
        }),
        None
    );
}

#[test]
fn image_maps() {
    let map = |name: &str, areas: Vec<BrowserRenderNode>| {
        let mut map = blank("image_map");
        map.image_map_name = Some(name.into());
        map.children = areas;
        map
    };
    let area = |href: Option<&str>, id: Option<&str>, keys: &[&str], inert: bool| {
        let mut area = blank("image_map_area");
        area.href = href.map(String::from);
        area.id = id.map(String::from);
        area.accesskey = keys.iter().map(|key| key.to_string()).collect();
        area.inert = inert;
        area
    };
    let image = |usemap: Option<&str>, id: Option<&str>, width: &str| {
        let mut image = blank("image");
        image.name = Some("img".into());
        image.display = "inline-replaced".into();
        image.src = Some("i.png".into());
        image.usemap = usemap.map(String::from);
        image.id = id.map(String::from);
        image.width = Some(width.into());
        image.height = Some(width.into());
        image
    };
    let areas = vec![
        area(Some("a"), Some("first"), &["x"], false),
        area(Some("b"), Some(""), &["y"], true),
        area(Some(""), None, &[], false),
        area(None, None, &[], false),
    ];
    let layout = layout_of(
        vec![
            map("m", areas),
            map(" ", vec![]),
            image(Some("#m"), Some("pic"), "10"),
            image(Some("#m"), Some(""), "0"),
            image(Some("#missing"), None, "1"),
            image(Some("m"), None, "1"),
            image(Some("# "), None, "1"),
            image(None, None, "1"),
        ],
        "",
    );
    let maps = with_key(&layout, "imageMap");
    assert_eq!(maps.len(), 2);
    let read = |node: &LayoutNode| {
        let Some(ExtValue::Map(values)) = node.ext.get("imageMap") else {
            panic!("no map")
        };
        let Some(ExtValue::List(areas)) = values.get("areas") else {
            panic!("no areas")
        };
        let keys = areas
            .iter()
            .map(|area| match area {
                ExtValue::Map(area) => match &area["key"] {
                    ExtValue::Str(key) => (
                        key.clone(),
                        area.contains_key("accessOrder"),
                        area.contains_key("focusOrder"),
                    ),
                    other => panic!("{other:?}"),
                },
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>();
        (values.contains_key("coordinateWidth"), keys)
    };
    let (sized, keys) = read(maps[0]);
    assert!(sized);
    assert_eq!(
        keys,
        [
            ("image-map:id:pic:map:m:id:first".to_string(), true, true),
            ("image-map:id:pic:map:m:area:1".to_string(), false, false),
        ]
    );
    let (sized, keys) = read(maps[1]);
    assert!(!sized);
    assert_eq!(keys[1].0, "image-map:index:1:map:m:area:1");

    // A `usemap` on something that is not an image does nothing.
    let mut state = ConversionState::default();
    let mut not_image = blank("generic");
    not_image.usemap = Some("#m".into());
    assert_eq!(image_map_ext(&not_image, &mut state, Some(0)), None);
    let held = map("m", vec![]);
    let mut state = ConversionState {
        image_maps: collect_image_maps(std::slice::from_ref(&held)),
        ..ConversionState::default()
    };
    assert_eq!(
        image_map_ext(&image(Some("#m"), None, "1"), &mut state, None),
        None
    );
}

/// The context's fields are public, so what the builders refuse can still be
/// written into them.
#[test]
fn non_finite_context_values_are_cleaned() {
    let mut theme = mosaic_html_theme();
    theme.page_padding = f64::NAN;
    theme.block_spacing = f64::INFINITY;
    theme.heading_spacing = -1.0;
    theme.body_font.size = 1e300;
    theme.body_font.line_height = f64::NAN;
    theme.code_font.size = f64::NEG_INFINITY;
    theme.heading_fonts[0].size = f64::NAN;
    let mut context = HtmlStyleContext::new(theme);
    context.viewport_width = f64::NAN;
    context.viewport_height = 1e300;
    context
        .image_intrinsics
        .insert("bad".into(), (f64::NAN, 1.0));
    context.image_intrinsics.insert("zero".into(), (0.0, 1.0));
    context.image_intrinsics.insert("good".into(), (2.0, 3.0));
    let clean = sanitized(&context);
    assert_eq!(clean.theme.page_padding, 0.0);
    assert_eq!(clean.theme.block_spacing, 0.0);
    assert_eq!(clean.theme.heading_spacing, 0.0);
    assert_eq!(clean.theme.body_font.size, limits::MAX_FONT_SIZE);
    assert_eq!(clean.theme.body_font.line_height, 0.0);
    assert_eq!(clean.theme.code_font.size, 0.0);
    assert_eq!(clean.theme.heading_fonts[0].size, 0.0);
    assert_eq!(clean.viewport_width, 0.0);
    assert_eq!(clean.viewport_height, limits::MAX_LENGTH);
    assert_eq!(clean.image_intrinsics.keys().collect::<Vec<_>>(), ["good"]);

    let layout = html_render_tree_to_layout_with_style_context(
        &tree("<h1>h</h1><pre>p</pre><p>q</p>"),
        &context,
        &never_visited,
    );
    assert_eq!(layout.padding, Some(edges_all(0.0)));

    // Each kind of bad value alone is enough to need a clean copy.
    let good = HtmlStyleContext::new(mosaic_html_theme());
    assert!(matches!(sanitized(&good), Cow::Borrowed(_)));
    for spoil in [
        (|context: &mut HtmlStyleContext| context.viewport_width = -1.0)
            as fn(&mut HtmlStyleContext),
        |context| context.viewport_height = -1.0,
        |context| {
            context.image_intrinsics.insert("big".into(), (1e300, 1.0));
        },
    ] {
        let mut context = good.clone();
        spoil(&mut context);
        assert!(matches!(sanitized(&context), Cow::Owned(_)));
    }
    let filtered = good.clone().with_image_intrinsics([
        ("w".to_string(), f64::NAN, 1.0),
        ("h".to_string(), 1.0, f64::NAN),
        ("z".to_string(), 0.0, 1.0),
        ("y".to_string(), 1.0, -1.0),
        ("ok".to_string(), 1.0, 1.0),
    ]);
    assert_eq!(filtered.image_intrinsics.len(), 1);
}

/// The injected `is_visited` callback is the crate's only collaborator. It is
/// called with resolved link targets and nothing else, and a callback that
/// panics unwinds cleanly without leaving shared state behind.
#[test]
fn is_visited_sees_only_link_targets_and_its_faults_do_not_persist() {
    let page = tree("<base href='https://e.test/'><p class=a>t</p><a href=x>x</a><a>no href</a>");
    let context =
        HtmlStyleContext::with_author_stylesheets(mosaic_html_theme(), ["a:visited{color:red;}"])
            .unwrap();
    let seen = std::cell::RefCell::new(Vec::new());
    let spy = |url: &str| {
        seen.borrow_mut().push(url.to_string());
        true
    };
    let expected = html_render_tree_to_layout_with_style_context(&page, &context, &spy);
    assert!(!seen.borrow().is_empty());
    assert!(seen.borrow().iter().all(|url| url == "https://e.test/x"));

    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        html_render_tree_to_layout_with_style_context(&page, &context, &|_: &str| {
            panic!("history store unavailable")
        })
    }));
    assert!(panicked.is_err());
    assert_eq!(
        html_render_tree_to_layout_with_style_context(&page, &context, &spy),
        expected
    );

    // An answer that changes between calls still yields a whole tree.
    let flip = std::cell::Cell::new(false);
    let unstable = html_render_tree_to_layout_with_style_context(&page, &context, &|_: &str| {
        flip.set(!flip.get());
        flip.get()
    });
    assert_eq!(texts(&unstable), texts(&expected));
}
