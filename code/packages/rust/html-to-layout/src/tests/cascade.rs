//! What each CSS property does to a computed style, including the values it
//! must ignore.

use super::super::*;
use coding_adventures_html_parser::parse_browser_render_tree;

/// The element every table below styles.
fn paragraph() -> BrowserRenderNode {
    parse_browser_render_tree("<p>x</p>")
        .unwrap()
        .children
        .remove(0)
}

fn context_for(css: &str) -> HtmlStyleContext {
    HtmlStyleContext::with_author_stylesheets(mosaic_html_theme(), [css])
        .unwrap_or_else(|error| panic!("{css}: {error}"))
        .with_viewport(1000.0, 500.0)
}

fn style_in(context: &HtmlStyleContext, node: &BrowserRenderNode) -> HtmlComputedStyle {
    let root = root_computed_style(context);
    style_for_node(
        node,
        &Cascade::new(context, u64::MAX),
        &root,
        &[],
        None,
        &never_visited,
    )
}

/// The computed style of a paragraph carrying `declarations`.
fn style(declarations: &str) -> HtmlComputedStyle {
    style_in(&context_for(&format!("p{{{declarations}}}")), &paragraph())
}

/// `value` of one field after `declarations`.
fn field<T>(declarations: &str, pick: impl Fn(HtmlComputedStyle) -> T) -> T {
    pick(style(declarations))
}

#[track_caller]
fn table<T: PartialEq + std::fmt::Debug>(
    property: &str,
    cases: &[(&str, T)],
    pick: impl Fn(&HtmlComputedStyle) -> T,
) {
    for (value, expected) in cases {
        let declarations = format!("{property}:{value};");
        assert_eq!(&pick(&style(&declarations)), expected, "{declarations}");
    }
}

#[test]
fn keyword_properties() {
    table(
        "position",
        &[
            ("relative", Position::Relative),
            ("absolute", Position::Absolute),
            ("fixed", Position::Fixed),
            ("sticky", Position::Sticky),
            ("banana", Position::Static),
        ],
        |style| style.positioned.position,
    );
    table(
        "float",
        &[
            ("left", FloatSide::Left),
            ("right", FloatSide::Right),
            ("up", FloatSide::None),
        ],
        |style| style.float.side,
    );
    table(
        "clear",
        &[
            ("left", Clear::Left),
            ("right", Clear::Right),
            ("both", Clear::Both),
            ("neither", Clear::None),
        ],
        |style| style.float.clear,
    );
    table(
        "object-fit",
        &[
            ("contain", ImageFit::Contain),
            ("scale-down", ImageFit::Contain),
            ("cover", ImageFit::Cover),
            ("none", ImageFit::None),
            ("fill", ImageFit::Fill),
        ],
        |style| style.object_fit,
    );
    table(
        "appearance",
        &[
            ("none", ControlAppearance::None),
            ("auto", ControlAppearance::Auto),
        ],
        |style| style.appearance,
    );
    table(
        "table-layout",
        &[("fixed", TableLayout::Fixed), ("auto", TableLayout::Auto)],
        |style| style.table_container.layout,
    );
    table(
        "border-collapse",
        &[
            ("collapse", BorderCollapse::Collapse),
            ("separate", BorderCollapse::Separate),
        ],
        |style| style.table_container.border_collapse,
    );
    table(
        "caption-side",
        &[("bottom", CaptionSide::Bottom), ("top", CaptionSide::Top)],
        |style| style.table_container.caption_side,
    );
    table(
        "vertical-align",
        &[
            ("top", VerticalAlign::Top),
            ("text-bottom", VerticalAlign::Bottom),
            ("middle", VerticalAlign::Middle),
        ],
        |style| style.table_item.vertical_align,
    );
    table(
        "text-align",
        &[
            ("center", TextAlign::Center),
            ("right", TextAlign::End),
            ("end", TextAlign::End),
            ("left", TextAlign::Start),
        ],
        |style| style.text_align,
    );
    table(
        "white-space",
        &[
            ("nowrap", "nowrap".to_string()),
            ("pre", "pre".to_string()),
            ("sideways", "normal".to_string()),
        ],
        |style| style.white_space.clone(),
    );
    table(
        "box-sizing",
        &[
            ("border-box", "border-box".to_string()),
            ("padding-box", "content-box".to_string()),
        ],
        |style| style.box_sizing.clone(),
    );
    table(
        "box-decoration-break",
        &[
            ("clone", BoxDecorationBreak::Clone),
            ("slice", BoxDecorationBreak::Slice),
        ],
        |style| style.box_decoration_break,
    );
    table(
        "list-style-position",
        &[
            ("inside", MarkerPosition::Inside),
            ("outside", MarkerPosition::Outside),
        ],
        |style| style.list_style_position,
    );
    table(
        "list-style",
        &[
            ("inside square", MarkerPosition::Inside),
            ("outside", MarkerPosition::Outside),
        ],
        |style| style.list_style_position,
    );
    table(
        "list-style",
        &[
            ("square inside", Some(CounterStyle::Square)),
            ("nonsense", None),
        ],
        |style| style.list_style_type,
    );
    table(
        "mix-blend-mode",
        &[
            ("multiply", EffectBlendMode::Multiply),
            ("screen", EffectBlendMode::Screen),
            ("overlay", EffectBlendMode::Overlay),
            ("darken", EffectBlendMode::Darken),
            ("lighten", EffectBlendMode::Lighten),
            ("color-dodge", EffectBlendMode::ColorDodge),
            ("color-burn", EffectBlendMode::ColorBurn),
            ("hard-light", EffectBlendMode::HardLight),
            ("soft-light", EffectBlendMode::SoftLight),
            ("difference", EffectBlendMode::Difference),
            ("exclusion", EffectBlendMode::Exclusion),
            ("hue", EffectBlendMode::Hue),
            ("saturation", EffectBlendMode::Saturation),
            ("color", EffectBlendMode::Color),
            ("luminosity", EffectBlendMode::Luminosity),
            ("normal", EffectBlendMode::Normal),
        ],
        |style| style.effects.blend_mode,
    );
    table(
        "isolation",
        &[("isolate", true), ("auto", false)],
        |style| style.effects.isolation,
    );
}

#[test]
fn colour_and_font_properties() {
    let red = Some(rgb(255, 0, 0));
    table(
        "background-color",
        &[
            ("black", Some(rgb(0, 0, 0))),
            ("white", Some(rgb(255, 255, 255))),
            ("red", red),
            ("green", Some(rgb(0, 128, 0))),
            ("blue", Some(rgb(0, 0, 255))),
            ("yellow", Some(rgb(255, 255, 0))),
            ("grey", Some(rgb(128, 128, 128))),
            ("silver", Some(rgb(192, 192, 192))),
            ("maroon", Some(rgb(128, 0, 0))),
            ("navy", Some(rgb(0, 0, 128))),
            ("purple", Some(rgb(128, 0, 128))),
            ("teal", Some(rgb(0, 128, 128))),
            ("#f00", red),
            ("#FF0000", red),
            ("#ff00", None),
            ("#gg0000", None),
            ("#ggg", None),
            ("transparent", None),
        ],
        |style| style.background,
    );
    table(
        "font-family",
        &[
            ("Courier", "Courier".to_string()),
            ("'A B'", "A B".to_string()),
            ("var(--none,)", "Times New Roman".to_string()),
        ],
        |style| style.font.family.clone(),
    );
    table(
        "font-weight",
        &[
            ("bold", 700),
            ("1", 1),
            ("1000", 1000),
            ("0", 400),
            ("1001", 400),
            ("65535", 400),
            ("heavy", 400),
        ],
        |style| style.font.weight,
    );
    table(
        "font-style",
        &[("italic", true), ("oblique", true), ("normal", false)],
        |style| style.font.italic,
    );
    table(
        "line-height",
        &[
            ("2", 2.0),
            ("100000", 1000.0),
            ("0", 1.4),
            ("-1", 1.4),
            ("inf", 1.4),
            ("nan", 1.4),
        ],
        |style| style.font.line_height,
    );
    table(
        "font-size",
        &[
            ("20px", 20.0),
            ("2em", 28.0),
            ("2rem", 28.0),
            ("50%", 50.0 * (14.0 / 100.0)),
            ("0", 0.0),
            ("1e308px", 10_000.0),
            ("9999999em", 10_000.0),
            ("-1px", 14.0),
            ("large", 14.0),
            ("infpx", 14.0),
        ],
        |style| style.font.size,
    );
    assert_eq!(
        field("text-decoration: underline;", |style| style.decoration),
        Some(TextDecoration::underline())
    );
    assert_eq!(
        field("text-decoration-line: none;", |style| style.decoration),
        None
    );
}

#[test]
fn box_model_properties() {
    table(
        "width",
        &[("10px", Some(10.0)), ("auto", None), ("50%", None)],
        |style| style.width,
    );
    assert!(field("width:auto;", |style| style.width_auto));
    assert_eq!(field("width:50%;", |style| style.width_percent), Some(0.5));
    table("width", &[("-1%", None)], |style| style.width_percent);
    table(
        "height",
        &[("10%", Some(50.0)), ("1e300px", Some(limits::MAX_LENGTH))],
        |style| style.height,
    );
    assert_eq!(
        field("min-width:10%;", |style| style.min_width),
        Some(100.0)
    );
    assert_eq!(field("max-width:2em;", |style| style.max_width), Some(28.0));
    assert_eq!(
        field("min-height:10%;", |style| style.min_height),
        Some(50.0)
    );
    assert_eq!(
        field("max-height:3px;", |style| style.max_height),
        Some(3.0)
    );

    let edges = |top, right, bottom, left| {
        Some(Edges {
            top,
            right,
            bottom,
            left,
        })
    };
    table(
        "margin",
        &[
            ("1px", edges(1.0, 1.0, 1.0, 1.0)),
            ("1px 2px", edges(1.0, 2.0, 1.0, 2.0)),
            ("1px 2px 3px", edges(1.0, 2.0, 3.0, 2.0)),
            ("1px 2px 3px 4px", edges(1.0, 2.0, 3.0, 4.0)),
            ("1px, 2px", edges(1.0, 2.0, 1.0, 2.0)),
            ("var(--none,)", None),
            ("wide", None),
        ],
        |style| style.margin,
    );
    assert_eq!(
        field("margin: 0 auto;", |style| style.margin_auto),
        [false, true, false, true]
    );
    table(
        "padding",
        &[
            ("4px", edges(4.0, 4.0, 4.0, 4.0)),
            ("var(--none,)", None),
            ("auto", None),
        ],
        |style| style.padding,
    );
}

#[test]
fn border_properties() {
    let widths = |style: &HtmlComputedStyle| {
        let edges = style.border_width;
        [edges.top, edges.right, edges.bottom, edges.left]
    };
    table(
        "border-width",
        &[
            ("1px 2px 3px 4px", [1.0, 2.0, 3.0, 4.0]),
            ("thick", [0.0; 4]),
            ("var(--none,)", [0.0; 4]),
        ],
        widths,
    );
    table(
        "border",
        &[("2px solid red", [2.0; 4]), ("banana", [0.0; 4])],
        widths,
    );
    table("border-left", &[("3px", [0.0, 0.0, 0.0, 3.0])], widths);
    let red = Some(rgb(255, 0, 0));
    table(
        "border-color",
        &[("red", [red; 4]), ("banana", [None; 4])],
        |style| style.border_color,
    );
    for side in ["top", "right", "bottom", "left"] {
        let computed = style(&format!("border-{side}: 1px dotted red;"));
        let at = ["top", "right", "bottom", "left"]
            .iter()
            .position(|name| *name == side)
            .unwrap();
        assert_eq!(computed.border_color[at], red, "{side}");
        assert_eq!(computed.border_style[at], "dotted", "{side}");
        assert_eq!(widths(&computed)[at], 1.0, "{side}");
        // A side shorthand with nothing usable changes nothing.
        assert_eq!(
            style(&format!("border-{side}: banana;")).border_style[at],
            "none"
        );
    }
    for keyword in ["none", "hidden", "solid", "dashed", "dotted", "double"] {
        assert_eq!(
            field(&format!("border-style:{keyword};"), |style| style
                .border_style[0]
                .clone()),
            keyword
        );
    }
    assert_eq!(
        field("border-style:wavy;", |style| style.border_style[0].clone()),
        "none"
    );
    assert_eq!(
        field("border-radius: 4px / 8px;", |style| style.corner_radius),
        Some(4.0)
    );
    assert_eq!(
        field("border-radius: var(--none,);", |style| style.corner_radius),
        None
    );
    table(
        "border-spacing",
        &[
            ("2px", (2.0, 2.0)),
            ("2px 5px", (2.0, 5.0)),
            ("2px wide", (2.0, 2.0)),
            ("wide", (2.0, 2.0)),
            ("var(--none,)", (2.0, 2.0)),
        ],
        |style| {
            let table = &style.table_container;
            (table.border_spacing_x, table.border_spacing_y)
        },
    );
}

#[test]
fn positioning_properties() {
    let insets = |style: &HtmlComputedStyle| {
        let insets = style.positioned.insets;
        [insets.top, insets.right, insets.bottom, insets.left]
    };
    let all = |value| [Some(value); 4];
    table("inset", &[("1px", all(1.0))], insets);
    table(
        "inset",
        &[
            ("1px 2px", [Some(1.0), Some(2.0), Some(1.0), Some(2.0)]),
            ("1px 2px 3px", [Some(1.0), Some(2.0), Some(3.0), Some(2.0)]),
            (
                "1px 2px 3px 4px",
                [Some(1.0), Some(2.0), Some(3.0), Some(4.0)],
            ),
            ("var(--none,)", [None; 4]),
            ("auto", [None; 4]),
        ],
        insets,
    );
    assert_eq!(
        insets(&style("top:1px;right:10%;bottom:2px;left:auto;")),
        [Some(1.0), Some(100.0), Some(2.0), None]
    );
    table(
        "z-index",
        &[
            ("7", Some(7)),
            ("auto", None),
            ("front", None),
            ("9223372036854775807", Some(i64::from(i32::MAX))),
        ],
        |style| style.positioned.z_index,
    );
    table(
        "overflow",
        &[
            ("hidden", (Overflow::Hidden, Overflow::Hidden)),
            ("auto scroll", (Overflow::Auto, Overflow::Scroll)),
            ("clip", (Overflow::Visible, Overflow::Visible)),
        ],
        |style| (style.positioned.overflow_x, style.positioned.overflow_y),
    );
    assert_eq!(
        field("overflow-x:scroll;overflow-y:hidden;", |style| (
            style.positioned.overflow_x,
            style.positioned.overflow_y
        )),
        (Overflow::Scroll, Overflow::Hidden)
    );
}

#[test]
fn flex_properties() {
    table(
        "flex-direction",
        &[
            ("row-reverse", FlexDirection::RowReverse),
            ("column", FlexDirection::Column),
            ("column-reverse", FlexDirection::ColumnReverse),
            ("row", FlexDirection::Row),
        ],
        |style| style.flex_container.direction,
    );
    table(
        "flex-flow",
        &[
            ("row", FlexDirection::Row),
            ("row-reverse", FlexDirection::RowReverse),
            ("column", FlexDirection::Column),
            ("column-reverse wrap", FlexDirection::ColumnReverse),
            ("diagonal", FlexDirection::Row),
        ],
        |style| style.flex_container.direction,
    );
    for (property, value, wrap) in [
        ("flex-wrap", "wrap", FlexWrap::Wrap),
        ("flex-wrap", "wrap-reverse", FlexWrap::WrapReverse),
        ("flex-wrap", "nowrap", FlexWrap::NoWrap),
        ("flex-flow", "wrap", FlexWrap::Wrap),
        ("flex-flow", "wrap-reverse", FlexWrap::WrapReverse),
        ("flex-flow", "nowrap", FlexWrap::NoWrap),
    ] {
        assert_eq!(
            field(&format!("{property}:{value};"), |style| style
                .flex_container
                .wrap),
            wrap
        );
    }
    table(
        "justify-content",
        &[
            ("flex-end", JustifyContent::End),
            ("center", JustifyContent::Center),
            ("space-between", JustifyContent::SpaceBetween),
            ("space-around", JustifyContent::SpaceAround),
            ("space-evenly", JustifyContent::SpaceEvenly),
            ("normal", JustifyContent::Start),
        ],
        |style| style.flex_container.justify_content,
    );
    table(
        "align-items",
        &[
            ("start", AlignItems::Start),
            ("flex-end", AlignItems::End),
            ("center", AlignItems::Center),
            ("normal", AlignItems::Stretch),
        ],
        |style| style.flex_container.align_items,
    );
    table(
        "align-self",
        &[
            ("self-start", AlignSelf::Start),
            ("end", AlignSelf::End),
            ("center", AlignSelf::Center),
            ("stretch", AlignSelf::Stretch),
            ("auto", AlignSelf::Auto),
        ],
        |style| style.flex_item.align_self,
    );
    table(
        "align-content",
        &[
            ("start", AlignContent::Start),
            ("flex-end", AlignContent::End),
            ("center", AlignContent::Center),
            ("space-between", AlignContent::SpaceBetween),
            ("space-around", AlignContent::SpaceAround),
            ("space-evenly", AlignContent::SpaceEvenly),
            ("normal", AlignContent::Stretch),
        ],
        |style| style.flex_container.align_content,
    );
    let item = |style: &HtmlComputedStyle| {
        let item = &style.flex_item;
        (item.grow, item.shrink, item.basis)
    };
    table(
        "flex",
        &[
            ("none", (0.0, 0.0, FlexBasis::Auto)),
            ("auto", (1.0, 1.0, FlexBasis::Auto)),
            ("initial", (0.0, 1.0, FlexBasis::Auto)),
            ("2", (2.0, 1.0, FlexBasis::Percent(0.0))),
            ("2 3 10px", (2.0, 3.0, FlexBasis::Points(10.0))),
            ("-2", (0.0, 1.0, FlexBasis::Auto)),
            ("inf", (0.0, 1.0, FlexBasis::Auto)),
        ],
        item,
    );
    table(
        "flex-basis",
        &[
            ("auto", FlexBasis::Auto),
            ("content", FlexBasis::Content),
            ("min-content", FlexBasis::MinContent),
            ("50%", FlexBasis::Percent(0.5)),
            ("-5%", FlexBasis::Percent(0.0)),
            ("2em", FlexBasis::Points(28.0)),
            ("huge", FlexBasis::Auto),
            ("var(--none,)", FlexBasis::Auto),
        ],
        |style| style.flex_item.basis,
    );
    assert_eq!(
        item(&style("flex-grow:3;flex-shrink:4;")),
        (3.0, 4.0, FlexBasis::Auto)
    );
    assert_eq!(
        item(&style("flex-grow:-3;flex-shrink:var(--none,);")),
        (0.0, 1.0, FlexBasis::Auto)
    );
    assert_eq!(field("order:-3;", |style| style.flex_item.order), -3);
    assert_eq!(field("order:first;", |style| style.grid_item.order), 0);
    table(
        "gap",
        &[
            ("4px", (4.0, 4.0)),
            ("4px 6px", (4.0, 6.0)),
            ("4px, 6px", (4.0, 6.0)),
            ("4px wide", (4.0, 4.0)),
            ("wide", (0.0, 0.0)),
        ],
        |style| {
            let grid = &style.grid_container;
            (grid.row_gap, grid.column_gap)
        },
    );
    assert_eq!(
        field("row-gap:3px;column-gap:5px;", |style| (
            style.flex_container.row_gap,
            style.flex_container.column_gap
        )),
        (3.0, 5.0)
    );
    assert_eq!(
        field("row-gap:wide;column-gap:wide;", |style| (
            style.flex_container.row_gap,
            style.flex_container.column_gap
        )),
        (0.0, 0.0)
    );
}

#[test]
fn grid_alignment_properties() {
    table(
        "justify-items",
        &[
            ("left", GridAlignment::Start),
            ("right", GridAlignment::End),
            ("center", GridAlignment::Center),
            ("stretch", GridAlignment::Stretch),
        ],
        |style| style.grid_container.justify_items,
    );
    table(
        "justify-self",
        &[
            ("start", GridSelfAlignment::Start),
            ("end", GridSelfAlignment::End),
            ("center", GridSelfAlignment::Center),
            ("stretch", GridSelfAlignment::Stretch),
            ("auto", GridSelfAlignment::Auto),
        ],
        |style| style.grid_item.justify_self,
    );
    table(
        "justify-content",
        &[
            ("left", GridContentAlignment::Start),
            ("right", GridContentAlignment::End),
            ("center", GridContentAlignment::Center),
            ("space-between", GridContentAlignment::SpaceBetween),
            ("space-around", GridContentAlignment::SpaceAround),
            ("space-evenly", GridContentAlignment::SpaceEvenly),
            ("stretch", GridContentAlignment::Stretch),
        ],
        |style| style.grid_container.justify_content,
    );
    table(
        "place-items",
        &[
            ("center", (GridAlignment::Center, GridAlignment::Center)),
            ("start end", (GridAlignment::Start, GridAlignment::End)),
            (
                "var(--none,)",
                (GridAlignment::Stretch, GridAlignment::Stretch),
            ),
        ],
        |style| {
            let grid = &style.grid_container;
            (grid.align_items, grid.justify_items)
        },
    );
    table(
        "place-self",
        &[
            (
                "center",
                (GridSelfAlignment::Center, GridSelfAlignment::Center),
            ),
            (
                "start end",
                (GridSelfAlignment::Start, GridSelfAlignment::End),
            ),
            (
                "var(--none,)",
                (GridSelfAlignment::Auto, GridSelfAlignment::Auto),
            ),
        ],
        |style| (style.grid_item.align_self, style.grid_item.justify_self),
    );
    table(
        "place-content",
        &[
            (
                "center",
                (GridContentAlignment::Center, GridContentAlignment::Center),
            ),
            (
                "start end",
                (GridContentAlignment::Start, GridContentAlignment::End),
            ),
            (
                "var(--none,)",
                (GridContentAlignment::Stretch, GridContentAlignment::Stretch),
            ),
        ],
        |style| {
            let grid = &style.grid_container;
            (grid.align_content, grid.justify_content)
        },
    );
    table(
        "grid-auto-flow",
        &[
            ("row", GridAutoFlow::Row),
            ("column", GridAutoFlow::Column),
            ("dense", GridAutoFlow::RowDense),
            ("column dense", GridAutoFlow::ColumnDense),
        ],
        |style| style.grid_container.auto_flow,
    );
}

#[test]
fn grid_track_properties() {
    let points = GridTrack::Points;
    // An invalid list leaves the initial value.
    let kept = || GridContainerStyle::default().template_columns;
    table(
        "grid-template-columns",
        &[
            ("0 2em 1rem", vec![points(0.0), points(28.0), points(14.0)]),
            ("repeat(3, 1px)", vec![points(1.0); 3]),
            ("remem", kept()),
            ("repeat(0, 1px)", kept()),
            ("repeat(two, 1px)", kept()),
            ("repeat(2)", kept()),
            ("repeat(2, )", kept()),
            ("repeat(2, banana)", kept()),
            ("repeat(2, repeat(2, 1px))", kept()),
            (
                "minmax(1px, 1e300px)",
                vec![GridTrack::MinMax(
                    Box::new(points(1.0)),
                    Box::new(points(limits::MAX_LENGTH)),
                )],
            ),
            ("minmax(minmax(1px, 2px), 3px)", kept()),
            ("1e300fr", vec![GridTrack::Fraction(limits::MAX_LENGTH)]),
            ("99999999999%", vec![GridTrack::Percent(limits::MAX_LENGTH)]),
            ("auto", vec![GridTrack::Auto]),
            ("var(--none,)", kept()),
        ],
        |style| style.grid_container.template_columns.clone(),
    );
    table(
        "grid-template-rows",
        &[
            ("5px", vec![points(5.0)]),
            ("banana", GridContainerStyle::default().template_rows),
        ],
        |style| style.grid_container.template_rows.clone(),
    );
    for property in ["grid-template", "grid"] {
        let tracks = |value: &str| {
            let style = style(&format!("{property}:{value};"));
            (
                style.grid_container.template_rows,
                style.grid_container.template_columns,
            )
        };
        assert_eq!(tracks("1px / 2px"), (vec![points(1.0)], vec![points(2.0)]));
        assert_eq!(
            tracks("1px"),
            (GridContainerStyle::default().template_rows, kept())
        );
        assert_eq!(
            tracks("banana / banana"),
            (GridContainerStyle::default().template_rows, kept())
        );
    }
    table(
        "grid-auto-columns",
        &[("5px", points(5.0)), ("banana", GridTrack::Auto)],
        |style| style.grid_container.auto_columns.clone(),
    );
    table(
        "grid-auto-rows",
        &[("5px", points(5.0)), ("banana", GridTrack::Auto)],
        |style| style.grid_container.auto_rows.clone(),
    );
    let name = |name: &str| Some(name.to_string());
    assert_eq!(
        field("grid-template-areas: \"a .\" \"b b\";", |style| style
            .grid_container
            .template_areas),
        vec![vec![name("a"), None], vec![name("b"), name("b")]]
    );
    assert!(field("grid-template-areas: none;", |style| style
        .grid_container
        .template_areas)
    .is_empty());
}

#[test]
fn grid_placement_properties() {
    let columns = |style: &HtmlComputedStyle| {
        let item = &style.grid_item;
        (item.column_start, item.column_end, item.column_span)
    };
    let rows = |style: &HtmlComputedStyle| {
        let item = &style.grid_item;
        (item.row_start, item.row_end, item.row_span)
    };
    table(
        "grid-column",
        &[
            ("2", (Some(2), None, 1)),
            ("2 / 4", (Some(2), Some(4), 1)),
            ("2 / span 3", (Some(2), None, 3)),
            ("span 3", (None, None, 3)),
            ("auto", (None, None, 1)),
            ("0", (None, None, 1)),
            ("-1", (None, None, 1)),
            ("span 0", (None, None, 1)),
            // Clamped to the 1000-track grid.
            ("1000", (Some(1000), None, 1)),
            ("1001", (Some(1000), None, 1)),
            ("1 / 1001", (Some(1), Some(1001), 1)),
            ("1 / 1002", (Some(1), Some(1001), 1)),
            ("span 1000", (None, None, 1000)),
            ("span 1001", (None, None, 1000)),
            ("999 / span 5", (Some(999), None, 2)),
            ("99999999999999999999999999", (Some(1000), None, 1)),
        ],
        columns,
    );
    table("grid-row", &[("999 / span 5", (Some(999), None, 2))], rows);
    assert_eq!(
        columns(&style("grid-column-start:2;grid-column-end:5;")),
        (Some(2), Some(5), 1)
    );
    assert_eq!(
        rows(&style("grid-row-start:2;grid-row-end:auto;")),
        (Some(2), None, 1)
    );
    let area = style("grid-area: 1 / 2 / 3 / 4;");
    assert_eq!(rows(&area), (Some(1), Some(3), 1));
    assert_eq!(columns(&area), (Some(2), Some(4), 1));
    // Fewer and more than four parts.
    assert_eq!(rows(&style("grid-area: 2 / 3;")), (Some(2), None, 1));
    assert_eq!(
        columns(&style("grid-area: 1 / 2 / 3 / 4 / 5;")),
        (Some(2), Some(4), 1)
    );
    table(
        "grid-area",
        &[("header", Some("header".to_string())), ("auto", None)],
        |style| style.grid_item.area.clone(),
    );
}

#[test]
fn visual_effect_properties() {
    table(
        "opacity",
        &[
            ("0.5", 0.5),
            ("7", 1.0),
            ("-1", 0.0),
            ("nan", 1.0),
            ("half", 1.0),
        ],
        |style| style.effects.opacity,
    );
    let transform = |value: &str| style(&format!("transform:{value};")).effects.transform;
    assert_eq!(transform("none"), IDENTITY);
    assert_eq!(
        transform("matrix(1, 2, 3, 4, 5, 6)"),
        [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
    );
    assert_eq!(transform("translate(3px)"), translation(3.0, 0.0));
    assert_eq!(transform("translate(3px, 4px)"), translation(3.0, 4.0));
    assert_eq!(transform("translateX(3px)"), translation(3.0, 0.0));
    assert_eq!(transform("translateY(3px)"), translation(0.0, 3.0));
    assert_eq!(transform("scale(2)"), scale(2.0, 2.0));
    assert_eq!(transform("scale(2, 3)"), scale(2.0, 3.0));
    assert_eq!(transform("scaleX(2)"), scale(2.0, 1.0));
    assert_eq!(transform("scaleY(2)"), scale(1.0, 2.0));
    assert_eq!(transform("rotate(90deg)"), rotation(90.0));
    assert_eq!(transform("rotate(0.25turn)"), rotation(90.0));
    assert_eq!(transform("rotate(90)"), rotation(90.0));
    assert_eq!(transform("rotate(1rad)"), rotation(1.0f64.to_degrees()));
    let tangent = 45.0f64.to_radians().tan();
    assert_eq!(
        transform("skewX(45deg)"),
        [1.0, 0.0, tangent, 1.0, 0.0, 0.0]
    );
    assert_eq!(
        transform("skewY(45deg)"),
        [1.0, tangent, 0.0, 1.0, 0.0, 0.0]
    );
    assert_eq!(
        transform("translate(1px) scale(2)"),
        multiply(translation(1.0, 0.0), scale(2.0, 2.0))
    );
    for invalid in [
        "matrix(1, 2)",
        "matrix(1, 2, 3, 4, 5, x)",
        "translate()",
        "translate(x)",
        "translateX(x)",
        "translateY()",
        "scale(x)",
        "scaleX()",
        "scaleY(inf)",
        "rotate(x)",
        "rotate(1e308turn)",
        "skewX(x)",
        "skewY()",
        "scale(1e200) scale(1e200)",
        "wobble(1)",
        "rotate",
        "3px",
        "var(--none,)",
    ] {
        assert_eq!(transform(invalid), IDENTITY, "{invalid}");
    }

    let origin = |value: &str| {
        style(&format!("transform-origin:{value};"))
            .effects
            .transform_origin
    };
    let percent = OriginComponent::percent;
    let at = |x, y| TransformOrigin { x, y };
    assert_eq!(origin("left top"), at(percent(0.0), percent(0.0)));
    assert_eq!(origin("right bottom"), at(percent(1.0), percent(1.0)));
    assert_eq!(origin("top left"), at(percent(0.0), percent(0.0)));
    assert_eq!(origin("bottom"), at(percent(0.5), percent(1.0)));
    assert_eq!(origin("top wat"), at(percent(0.5), percent(0.0)));
    assert_eq!(origin("center"), at(percent(0.5), percent(0.5)));
    assert_eq!(
        origin("25% 3px"),
        at(percent(0.25), OriginComponent::length(3.0))
    );
    assert_eq!(
        origin("5px wat"),
        at(OriginComponent::length(5.0), percent(0.5))
    );
    let unchanged = TransformOrigin::default();
    for invalid in ["wat", "var(--none,)"] {
        assert_eq!(origin(invalid), unchanged, "{invalid}");
    }
}

#[test]
fn filters_and_shadows() {
    let filters = |value: &str| style(&format!("filter:{value};")).effects.filters;
    assert_eq!(
        filters(
            "blur(2px) brightness(50%) contrast(2) saturate(-1) hue-rotate(90deg) \
             invert(7) opacity(0.5)"
        ),
        vec![
            EffectFilter::Blur { radius: 2.0 },
            EffectFilter::Brightness { amount: 0.5 },
            EffectFilter::Contrast { amount: 2.0 },
            EffectFilter::Saturate { amount: 0.0 },
            EffectFilter::HueRotate { angle: 90.0 },
            EffectFilter::Invert { amount: 1.0 },
            EffectFilter::Opacity { amount: 0.5 },
        ]
    );
    for nothing in [
        "none",
        "var(--none,)",
        "sepia(1)",
        "blur()",
        "blur(x)",
        "brightness(x)",
        "brightness()",
        "contrast()",
        "saturate(inf)",
        "saturate()",
        "hue-rotate(x)",
        "hue-rotate()",
        "invert(x)",
        "invert()",
        "opacity(x)",
        "opacity()",
        "drop-shadow(1px)",
    ] {
        assert!(filters(nothing).is_empty(), "{nothing}");
    }
    let shadow = |dx, dy, blur, (r, g, b)| EffectFilter::DropShadow {
        dx,
        dy,
        blur,
        color: EffectColor { r, g, b, a: 255 },
    };
    assert_eq!(
        filters("drop-shadow(1px 2px 3px red)"),
        vec![shadow(1.0, 2.0, 3.0, (255, 0, 0))]
    );
    assert_eq!(
        field("box-shadow: inset 1px 2px red, 9px 9px;", |style| style
            .box_shadow),
        Some(shadow(1.0, 2.0, 0.0, (255, 0, 0)))
    );
    assert_eq!(
        field("text-shadow: 1px 2px;", |style| style.text_shadow),
        Some(shadow(1.0, 2.0, 0.0, (0, 0, 0)))
    );
    for nothing in ["none", "1px", "red", "var(--none,)"] {
        assert_eq!(
            field(&format!("box-shadow:{nothing};"), |style| style.box_shadow),
            None,
            "{nothing}"
        );
    }
    // A text box paints both shadows ahead of its own filters.
    let both = style("box-shadow:1px 1px;text-shadow:2px 2px;filter:blur(1px);");
    assert_eq!(effect_style_for_layout(&both, true).filters.len(), 3);
    assert_eq!(effect_style_for_layout(&both, false).filters.len(), 2);
}

#[test]
fn counters_and_generated_content() {
    let change = |name: &str, value| CounterChange {
        name: name.into(),
        value,
    };
    table(
        "counter-reset",
        &[
            ("a", vec![change("a", 0)]),
            ("a 3 b", vec![change("a", 3), change("b", 0)]),
            ("3 a, b 2", vec![change("a", 0), change("b", 2)]),
            (
                "a 9223372036854775807",
                vec![change("a", i64::from(i32::MAX))],
            ),
            ("none", vec![]),
        ],
        |style| style.counter_reset.clone(),
    );
    assert_eq!(
        field("counter-set: a 2;", |style| style.counter_set),
        vec![change("a", 2)]
    );
    assert_eq!(
        field("counter-increment: a;", |style| style.counter_increment),
        vec![change("a", 1)]
    );

    let text = |value: &str| ContentPart::Text(value.into());
    let counter = |name: &str, style| ContentPart::Counter {
        name: name.into(),
        style,
    };
    let content = |value: &str| style(&format!("content:{value};")).generated_content;
    assert_eq!(
        content("\"a\\\"b\" 'c'"),
        Some(vec![text("a\"b"), text("c")])
    );
    assert_eq!(
        content("attr(TITLE)"),
        Some(vec![ContentPart::Attribute("title".into())])
    );
    assert_eq!(
        content("counter(n), counter(n, upper-roman) counter(n, bogus)"),
        Some(vec![
            counter("n", CounterStyle::Decimal),
            counter("n", CounterStyle::UpperRoman),
            counter("n", CounterStyle::Decimal),
        ])
    );
    assert_eq!(
        content("counters(n, \".\", lower-alpha) counters(m)"),
        Some(vec![
            ContentPart::Counters {
                name: "n".into(),
                separator: ".".into(),
                style: CounterStyle::LowerAlpha,
            },
            ContentPart::Counters {
                name: "m".into(),
                separator: String::new(),
                style: CounterStyle::Decimal,
            },
        ])
    );
    for nothing in [
        "none",
        "normal",
        "open-quote",
        "url(x)",
        "var(--none,)",
        "5",
    ] {
        assert_eq!(content(nothing), None, "{nothing}");
    }
}

/// The scanner under `content` also sees values `var()` assembled, so it must
/// cope with text the grammar would never hand it directly.
#[test]
fn generated_content_scanner_copes_with_stray_text() {
    let parse = |tokens: &[&str]| {
        parse_generated_content(
            &tokens
                .iter()
                .map(|token| token.to_string())
                .collect::<Vec<_>>(),
        )
    };
    let text = |value: &str| Some(vec![ContentPart::Text(value.into())]);
    assert_eq!(parse(&["'open"]), text("open"));
    assert_eq!(parse(&["'a\\'b' * "]), text("a'b"));
    assert_eq!(parse(&["'a\\"]), text("a\\"));
    assert_eq!(parse(&["attr (", ")"]), None);
    assert_eq!(parse(&["attr", "x"]), None);
    assert_eq!(parse(&["wat(", "x", ")"]), None);
    // A quoted parenthesis does not close the function.
    assert_eq!(
        parse(&["counters(", "n", ",", "')\\'('", ",", "f(", ")", ")"]),
        Some(vec![ContentPart::Counters {
            name: "n".into(),
            separator: ")'(".into(),
            style: CounterStyle::Decimal,
        }])
    );
    assert_eq!(parse(&[]), None);
}

#[test]
fn media_query_entry_point() {
    assert!(html_media_query_applies(None, 1.0, 1.0));
    assert!(html_media_query_applies(Some("  "), 1.0, 1.0));
    for (query, applies) in [
        ("screen and (min-width: 0)", true),
        ("screen and (min-width: 101px)", false),
        ("screen and (max-height: 100px)", true),
        ("screen and (max-height: 99px)", false),
        ("(min-width: 10em)", false),
        ("(min-width: xpx)", false),
        ("(min-width: 10px) (max-width: 200px)", false),
        ("(min-width 10px)", false),
        ("screen screen", false),
        ("not screen", false),
        ("", true),
    ] {
        assert_eq!(
            html_media_query_applies(Some(query), 100.0, 100.0),
            applies,
            "{query}"
        );
    }
}

#[test]
fn imports_are_reported_with_their_media() {
    let imports = |css: &str| {
        HtmlAuthorStylesheet::parse(css)
            .unwrap()
            .imports()
            .iter()
            .map(|import| (import.href.clone(), import.media.clone()))
            .collect::<Vec<_>>()
    };
    let entry = |href: &str, media: Option<&str>| (href.to_string(), media.map(String::from));
    assert_eq!(
        imports("@import \"a.css\";@import url('b.css') screen;@import 'c.css' print;"),
        vec![
            entry("a.css", None),
            entry("b.css", Some("screen")),
            entry("c.css", Some("print")),
        ]
    );
    assert_eq!(imports("@import url('d.css');"), vec![entry("d.css", None)]);
    // A media feature keeps both its parentheses. Only the one that closes
    // `url(` belongs to the address; dropping them all left a query that no
    // longer parsed, so the sheet was never fetched.
    let wide = "screen and ( min-width : 200px )";
    for css in [
        "@import \"e.css\" screen and (min-width: 200px);",
        "@import url('e.css') screen and (min-width: 200px);",
    ] {
        assert_eq!(imports(css), vec![entry("e.css", Some(wide))], "{css}");
    }
    assert!(html_media_query_applies(Some(wide), 200.0, 1.0));
    assert!(!html_media_query_applies(Some(wide), 199.0, 1.0));
    assert_eq!(imports("@import bare.css;")[0].0, "bare");
    assert!(imports("@import \"\";").is_empty());
    assert!(imports("@import;").is_empty());
    assert!(imports("@charset \"utf-8\";p{color:red;}").is_empty());
}

#[test]
fn errors_display_their_message() {
    let error = HtmlAuthorStylesheet::parse("$").unwrap_err();
    assert_eq!(error.to_string(), error.message);
    assert!(!error.message.is_empty());
    let dynamic: &dyn std::error::Error = &error;
    assert!(dynamic.source().is_none());
}

/// Rules nested in a block are not supported and must not leak into the outer
/// rule.
#[test]
fn nested_rules_inside_a_block_are_skipped() {
    assert_eq!(
        field(
            "color:red; & b{color:blue;} @media screen{color:green;}",
            |style| style.color
        ),
        rgb(255, 0, 0)
    );
}
