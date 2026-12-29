mod behaviour;
mod branches;
mod cascade;
mod complexity;
mod history;
mod limit_boundaries;
mod sat_bounds;

use super::*;
use coding_adventures_html_parser::parse_browser_render_tree;
use layout_block::layout_block;
use layout_ir::{constraints_width, Content, MeasureResult, PositionedNode, TextMeasurer};

struct TestMeasurer;

impl TextMeasurer for TestMeasurer {
    fn measure(&self, text: &str, font: &FontSpec, max_width: Option<f64>) -> MeasureResult {
        let width = text.chars().count() as f64 * font.size * 0.5;
        MeasureResult {
            width: max_width.map_or(width, |limit| width.min(limit)),
            height: font.size * font.line_height,
            baseline: font.size * 0.8,
            line_count: 1,
        }
    }
}

#[test]
fn mosaic_theme_uses_era_defaults() {
    let theme = mosaic_html_theme();
    assert_eq!(theme.body_font.family, "Times New Roman");
    assert_eq!(theme.link_color, rgb(0, 0, 238));
    assert_eq!(theme.visited_link_color, rgb(85, 26, 139));
    assert_eq!(theme.link_decoration, Some(TextDecoration::underline()));
    assert_eq!(theme.page_background, rgb(192, 192, 192));
}

#[test]
fn link_state_colors_and_underlines_nested_text_without_leaking_policy() {
    let render = parse_browser_render_tree(
        "<base href='https://example.test/docs/'>\
             <p><a href='seen'><strong>Seen</strong> page</a> and \
             <a href='new'>new</a>.</p>",
    )
    .unwrap();
    let layout =
        html_render_tree_to_layout_with_link_state(&render, &mosaic_html_theme(), &|url| {
            url == "https://example.test/docs/seen"
        });

    let seen = find_by_href(&layout, "https://example.test/docs/seen").unwrap();
    let unseen = find_by_href(&layout, "https://example.test/docs/new").unwrap();
    let seen_text = first_text(seen).unwrap();
    assert_eq!(seen_text.color, rgb(85, 26, 139));
    assert_eq!(seen_text.decoration, Some(TextDecoration::underline()));
    assert_eq!(seen_text.font.weight, 700);
    assert_eq!(first_text(unseen).unwrap().color, rgb(0, 0, 238));
    assert_eq!(
        first_text(unseen).unwrap().decoration,
        Some(TextDecoration::underline())
    );

    let default_layout = html_render_tree_to_layout(&render, &mosaic_html_theme());
    assert_eq!(
        first_text(find_by_href(&default_layout, "https://example.test/docs/seen").unwrap())
            .unwrap()
            .color,
        rgb(0, 0, 238)
    );
}

#[test]
fn legacy_anchor_names_survive_as_navigation_metadata() {
    let render = parse_browser_render_tree("<a name='legacy-target'>Old section</a>").unwrap();
    let layout = html_render_tree_to_layout(&render, &mosaic_html_theme());
    let anchor = find_by_html_role(&layout, "link").unwrap();

    assert_eq!(html_string(anchor, "tag"), Some("a"));
    assert_eq!(html_string(anchor, "name"), Some("legacy-target"));
}

#[test]
fn author_cascade_resolves_specificity_inheritance_and_display() {
    let render = parse_browser_render_tree(
        "<main><p id='hero' class='lead'>Styled</p><p class='hidden'>Gone</p></main>",
    )
    .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["p { color: red; } .lead { color: blue; } \
                 #hero { color: #00ff00 !important; font-size: 20px; } \
                 .hidden { display: none; } body { background-color: white; padding: 8px; }"],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);

    let hero = find_by_id(&layout, "hero").unwrap();
    let text = first_text(hero).unwrap();
    assert_eq!(text.color, rgb(0, 255, 0));
    assert_eq!(text.font.size, 20.0);
    assert!(!all_text(&layout).contains(&"Gone"));
    assert_eq!(layout.padding, Some(edges_all(8.0)));
    assert_eq!(
        layout.ext.get("paint"),
        Some(&background_ext(rgb(255, 255, 255)))
    );
}

#[test]
fn visited_pseudo_class_stays_session_owned() {
    let render = parse_browser_render_tree("<a href='https://example.test/seen'>Seen</a>").unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["a:link { color: blue; } a:visited { color: maroon; }"],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &|url| {
        url == "https://example.test/seen"
    });
    assert_eq!(first_text(&layout).unwrap().color, rgb(128, 0, 0));
}

#[test]
fn stylesheet_media_rules_apply_only_to_the_screen_profile() {
    let render = parse_browser_render_tree("<p>Screen</p>").unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["@media print { p { color: red; } } @media screen { p { color: green; } }"],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    assert_eq!(first_text(&layout).unwrap().color, rgb(0, 128, 0));
    assert!(HtmlAuthorStylesheet::parse("p { color: ; }").is_err());
}

#[test]
fn element_styles_custom_properties_and_edge_shorthands_share_the_cascade() {
    let render = parse_browser_render_tree(
            "<main style='--accent: #123456'><p id='hero' \
             style='color: var(--accent); margin: 1px 2px 3px 4px; padding: 5px 6px'>Inline</p></main>",
        )
        .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["#hero { color: red; margin-left: 99px; }"],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let hero = find_by_id(&layout, "hero").unwrap();
    assert_eq!(first_text(hero).unwrap().color, rgb(18, 52, 86));
    assert_eq!(
        hero.margin,
        Some(Edges {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0,
        })
    );
    assert_eq!(
        hero.padding,
        Some(Edges {
            top: 5.0,
            right: 6.0,
            bottom: 5.0,
            left: 6.0,
        })
    );
}

#[test]
fn computed_box_values_project_relative_sizes_flow_and_border_paint() {
    let render = parse_browser_render_tree(
        "<main><p id='box'>Centered text that must stay together</p></main>",
    )
    .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["#box { width: 50%; min-width: 120px; max-width: 240px; \
              margin: 1em auto; padding: 1em 2rem; border: 2px solid blue; \
              box-sizing: border-box; font-size: 20px; text-align: center; \
              white-space: nowrap; }"],
    )
    .unwrap()
    .with_viewport(400.0, 300.0);
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let box_node = find_by_id(&layout, "box").unwrap();
    assert_eq!(box_node.width, Some(SizeValue::Percent(0.5)));
    assert_eq!(box_node.min_width, Some(120.0));
    assert_eq!(box_node.max_width, Some(240.0));
    assert_eq!(
        box_node.padding,
        Some(Edges {
            top: 20.0,
            right: 28.0,
            bottom: 20.0,
            left: 28.0,
        })
    );
    let text = first_text(box_node).unwrap();
    assert_eq!(text.text_align, TextAlign::Center);
    assert!(!text.wrap);
    assert!(matches!(
        box_node.ext.get("paint"),
        Some(ExtValue::Map(values))
            if values.get("borderTopWidth") == Some(&ExtValue::Float(2.0))
                && values.get("borderTopStyle") == Some(&ExtValue::Str("solid".into()))
    ));

    let positioned = layout_block(&layout, constraints_width(400.0), &TestMeasurer);
    let positioned_box = find_positioned_by_id(&positioned, "box").unwrap();
    assert_eq!(positioned_box.width, 184.0);
    assert_eq!(positioned_box.x, 92.0);
}

#[test]
fn computed_visual_effects_project_to_the_shared_contract() {
    let render =
        parse_browser_render_tree("<div id='effect'>Layered <a href='next.html'>link</a></div>")
            .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["#effect { width: 80px; height: 30px; background: red; \
              border-radius: 6px; opacity: 0.5; \
              transform: translate(10px, 4px) scale(1.5); \
              transform-origin: left top; filter: blur(2px) brightness(120%); \
              box-shadow: 3px 4px 5px #000; mix-blend-mode: multiply; \
              isolation: isolate; }"],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let effect = find_by_id(&layout, "effect").unwrap();
    let effects = EffectStyle::from_layout(effect);

    assert_eq!(effects.opacity, 0.5);
    assert_eq!(effects.transform_origin.x, OriginComponent::percent(0.0));
    assert_eq!(effects.transform_origin.y, OriginComponent::percent(0.0));
    assert_eq!(effects.filters.len(), 3);
    assert_eq!(effects.blend_mode, EffectBlendMode::Multiply);
    assert!(effects.isolation);
    assert!(matches!(
        effect.ext.get("paint"),
        Some(ExtValue::Map(values))
            if values.get("cornerRadius") == Some(&ExtValue::Float(6.0))
    ));
}

#[test]
fn computed_background_layers_project_to_the_shared_contract() {
    let render = parse_browser_render_tree("<div id='card'>Background</div>").unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        [
            "#card { width: 120px; height: 60px; padding: 4px; border: 2px solid black; \
              background-image: linear-gradient(90deg, red 0%, blue 100%), url(checker.gif); \
              background-position: center, 10px 20%; background-size: cover, 16px 12px; \
              background-repeat: no-repeat, repeat-x; background-origin: padding-box, content-box; \
              background-clip: border-box, padding-box; border-radius: 12px 8px / 6px 4px; }",
        ],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let card = find_by_id(&layout, "card").unwrap();
    let backgrounds = BackgroundStyle::from_layout(card);
    assert_eq!(backgrounds.layers.len(), 2);
    assert!(matches!(
        backgrounds.layers[0].source,
        BackgroundSource::LinearGradient { .. }
    ));
    assert_eq!(backgrounds.layers[1].repeat_x, BackgroundRepeat::Repeat);
    assert_eq!(backgrounds.layers[1].repeat_y, BackgroundRepeat::NoRepeat);
    assert_eq!(backgrounds.layers[1].origin, BackgroundBox::Content);
    assert_eq!(backgrounds.color_clip, BackgroundBox::Padding);
    assert_eq!(backgrounds.corners[0].x, LengthPercent::length(12.0));
    assert_eq!(backgrounds.corners[0].y, LengthPercent::length(6.0));
}

#[test]
fn computed_inline_box_edges_fragment_through_shared_layout() {
    let render = parse_browser_render_tree(
        "<p id='line'><a id='edge' href='next.html'>one two three four five</a></p>",
    )
    .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        [
            "#line { width: 70px; margin: 0; } #edge { margin: 0 2px; padding: 2px 4px; \
              border: 1px solid blue; background: red; box-decoration-break: clone; }",
        ],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let edge = find_by_id(&layout, "edge").unwrap();
    assert_eq!(
        layout_inline_box::InlineBoxStyle::from_layout(edge).decoration_break,
        BoxDecorationBreak::Clone
    );

    let positioned = layout_block(&layout, constraints_width(240.0), &TestMeasurer);
    let mut fragments = Vec::new();
    collect_positioned_by_href(&positioned, "next.html", &mut fragments);
    assert!(fragments.len() >= 2);
    assert!(fragments.iter().all(|fragment| {
        matches!(fragment.ext.get("paint"), Some(ExtValue::Map(values))
                if values.get("borderLeftWidth") == Some(&ExtValue::Float(1.0))
                    && values.get("borderRightWidth") == Some(&ExtValue::Float(1.0)))
    }));
    assert!(fragments.windows(2).all(|pair| pair[0].y < pair[1].y));
}

#[test]
fn decoded_intrinsics_and_css_ratio_project_replaced_geometry() {
    let render = parse_browser_render_tree("<img id='hero' src='hero.gif' alt='hero'>").unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["#hero { width: 80px; height: auto; aspect-ratio: 4 / 3; object-fit: cover; }"],
    )
    .unwrap()
    .with_image_intrinsics([("hero.gif".into(), 40.0, 80.0)]);
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let hero = find_by_id(&layout, "hero").unwrap();
    assert!(matches!(
        &hero.content,
        Some(Content::Image(image)) if image.fit == ImageFit::Cover
    ));
    assert_eq!(
        layout_replaced::IntrinsicSize::from_layout(hero),
        layout_replaced::IntrinsicSize {
            width: Some(40.0),
            height: Some(80.0),
            aspect_ratio: Some(4.0 / 3.0),
        }
    );
    let positioned = layout_block(&layout, constraints_width(200.0), &TestMeasurer);
    let hero = find_positioned_by_id(&positioned, "hero").unwrap();
    assert_eq!((hero.width, hero.height), (80.0, 60.0));
}

#[test]
fn computed_positioning_removes_items_from_flow_and_orders_stacking() {
    let render = parse_browser_render_tree(
        "<main id='stage'><div id='normal'>N</div><div id='front'>F</div>\
             <div id='back'>B</div><div id='shifted'>R</div></main>",
    )
    .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
            mosaic_html_theme(),
            ["#stage { position: relative; width: 200px; height: 100px; overflow: hidden; } \
              #normal { height: 20px; } \
              #front { position: absolute; inset: 10px auto auto 30px; width: 40px; height: 20px; z-index: 4; } \
              #back { position: absolute; left: 5px; top: 2px; width: 20px; height: 10px; z-index: -1; } \
              #shifted { position: relative; left: 5px; top: 3px; height: 10px; }"],
        )
        .unwrap()
        .with_viewport(240.0, 160.0);
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let stage = find_by_id(&layout, "stage").unwrap();
    let stage_style = PositionedStyle::from_layout(stage);
    assert_eq!(stage_style.position, Position::Relative);
    assert_eq!(stage_style.overflow_x, Overflow::Hidden);

    let positioned = layout_block(&layout, constraints_width(240.0), &TestMeasurer);
    let stage = find_positioned_by_id(&positioned, "stage").unwrap();
    assert_eq!(stage.height, 100.0);
    assert_eq!(find_positioned_by_id(stage, "normal").unwrap().y, 0.0);
    assert_eq!(find_positioned_by_id(stage, "shifted").unwrap().y, 23.0);
    assert_eq!(find_positioned_by_id(stage, "front").unwrap().x, 30.0);
    assert_eq!(find_positioned_by_id(stage, "front").unwrap().y, 10.0);
    assert_eq!(stage.children.first().unwrap().id.as_deref(), Some("back"));
    assert_eq!(stage.children.last().unwrap().id.as_deref(), Some("front"));
}

#[test]
fn computed_float_and_clear_values_drive_exclusion_geometry() {
    let render = parse_browser_render_tree(
        "<main id='stage'><div id='left'>L</div><div id='right'>R</div>\
             <p id='flow'>one two three four five six</p><div id='clear'>C</div></main>",
    )
    .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["#stage { width: 240px; } \
              #left { float: left; width: 70px; height: 48px; } \
              #right { float: right; width: 50px; height: 36px; } \
              #flow { margin: 0; } #clear { clear: both; height: 20px; }"],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    assert_eq!(
        FloatStyle::from_layout(find_by_id(&layout, "left").unwrap()).side,
        FloatSide::Left
    );
    assert_eq!(
        FloatStyle::from_layout(find_by_id(&layout, "clear").unwrap()).clear,
        Clear::Both
    );

    let positioned = layout_block(&layout, constraints_width(240.0), &TestMeasurer);
    let stage = find_positioned_by_id(&positioned, "stage").unwrap();
    assert_eq!(find_positioned_by_id(stage, "left").unwrap().x, 0.0);
    assert_eq!(
        find_positioned_by_id(stage, "right").unwrap().x,
        stage.width - 50.0
    );
    let flow = find_positioned_by_id(stage, "flow").unwrap();
    assert!(flow.x >= 70.0);
    assert!(flow.x + flow.width <= stage.width - 50.0);
    assert!(find_positioned_by_id(stage, "clear").unwrap().y >= 48.0);
}

#[test]
fn computed_flex_values_drive_shared_wrapped_geometry() {
    let render = parse_browser_render_tree(
        "<div id='deck'><div id='a'>A</div><div id='b'>B</div><div id='c'>C</div></div>",
    )
    .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["#deck { display: flex; width: 240px; height: 100px; \
                flex-flow: row wrap; gap: 10px; align-content: space-between; \
                align-items: center; } \
              #deck > div { flex: 0 0 100px; height: 20px; } \
              #a { order: 2; } #b { order: 0; } #c { order: 1; }"],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let deck = find_by_id(&layout, "deck").unwrap();
    let flex = FlexContainerStyle::from_node(deck);
    assert_eq!(flex.wrap, FlexWrap::Wrap);
    assert_eq!(flex.row_gap, 10.0);
    assert_eq!(flex.column_gap, 10.0);
    assert_eq!(flex.align_content, AlignContent::SpaceBetween);
    assert_eq!(
        FlexItemStyle::from_node(find_by_id(&layout, "a").unwrap()).order,
        2
    );

    let positioned = layout_block(&layout, constraints_width(640.0), &TestMeasurer);
    let deck = find_positioned_by_id(&positioned, "deck").unwrap();
    assert_eq!(deck.children.len(), 3);
    assert_eq!(deck.children[0].id.as_deref(), Some("b"));
    assert_eq!(deck.children[1].id.as_deref(), Some("c"));
    assert_eq!(deck.children[2].id.as_deref(), Some("a"));
    assert_eq!(deck.children[0].x, 0.0);
    assert_eq!(deck.children[1].x, 110.0);
    assert_eq!(deck.children[2].y, 80.0);
    assert_eq!(deck.children[2].width, 100.0);
}

#[test]
fn computed_grid_values_drive_named_track_geometry() {
    let render = parse_browser_render_tree(
            "<div id='grid'><div id='head'>Head</div><div id='main'>Main</div><div id='side'>Side</div></div>",
        )
        .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["#grid { display: grid; width: 300px; height: 120px; \
                grid-template-columns: 80px minmax(50px, 1fr) 1fr; \
                grid-template-rows: 40px 1fr; gap: 10px; \
                grid-template-areas: 'head head side' 'main main side'; } \
              #head { grid-area: head; } #main { grid-area: main; } \
              #side { grid-area: side; order: -1; justify-self: center; }"],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let grid = find_by_id(&layout, "grid").unwrap();
    let style = GridContainerStyle::from_node(grid);
    assert_eq!(style.template_columns.len(), 3);
    assert_eq!(style.template_areas.len(), 2);
    assert_eq!(style.row_gap, 10.0);
    assert_eq!(
        GridItemStyle::from_node(find_by_id(&layout, "side").unwrap()).order,
        -1
    );

    let positioned = layout_block(&layout, constraints_width(640.0), &TestMeasurer);
    let grid = find_positioned_by_id(&positioned, "grid").unwrap();
    assert_eq!(grid.children[0].id.as_deref(), Some("side"));
    assert_eq!((grid.children[0].x, grid.children[0].y), (236.0, 0.0));
    assert_eq!((grid.children[1].x, grid.children[1].y), (0.0, 0.0));
    assert_eq!((grid.children[2].x, grid.children[2].y), (0.0, 50.0));
    assert_eq!(grid.children[2].width, 190.0);
}

#[test]
fn computed_table_values_drive_sections_spans_and_caption_geometry() {
    let render = parse_browser_render_tree(
            "<table id='prices'><tfoot><tr id='foot'><td id='total' colspan='2'>Total</td></tr></tfoot>\
             <tbody><tr id='body'><td id='item'>Tea</td><td>$4</td></tr></tbody>\
             <thead><tr id='head'><th id='label'>Item</th><th>Price</th></tr></thead>\
             <caption id='caption'>Menu</caption></table>",
        )
        .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        [
            "#prices { width: 240px; table-layout: fixed; border-collapse: separate; \
                border-spacing: 4px 6px; caption-side: bottom; } \
              #label { width: 80px; } td { vertical-align: bottom; }",
        ],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let table = find_by_id(&layout, "prices").unwrap();
    let table_style = TableContainerStyle::from_node(table);
    assert_eq!(table_style.layout, TableLayout::Fixed);
    assert_eq!(table_style.border_spacing_x, 4.0);
    assert_eq!(table_style.border_spacing_y, 6.0);
    assert_eq!(
        TableItemStyle::from_node(find_by_id(&layout, "total").unwrap()).column_span,
        2
    );

    let positioned = layout_block(&layout, constraints_width(640.0), &TestMeasurer);
    let table = find_positioned_by_id(&positioned, "prices").unwrap();
    assert_eq!(table.width, 240.0);
    assert_eq!(table.children[0].id.as_deref(), Some("head"));
    assert_eq!(table.children[1].id.as_deref(), Some("body"));
    assert_eq!(table.children[2].id.as_deref(), Some("foot"));
    assert_eq!(table.children[3].id.as_deref(), Some("caption"));
    let head = &table.children[0];
    assert_eq!(head.children[0].width, 80.0);
    assert_eq!(head.children[1].x, 88.0);
    assert_eq!(table.children[2].children[0].width, 232.0);
}

#[test]
fn list_markers_resolve_html_ordinals_authored_style_and_outside_gutters() {
    let render = parse_browser_render_tree(
        "<ol start='3' reversed><li id='first'>Tea</li><li id='second' value='7'>Cake</li></ol>",
    )
    .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["ol { list-style: upper-alpha outside; } li::marker { color: blue; }"],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let first = find_by_id(&layout, "first").unwrap();
    let second = find_by_id(&layout, "second").unwrap();
    assert!(matches!(
        &first.children[0].content,
        Some(Content::Text(text)) if text.value == "C." && text.color == rgb(0, 0, 255)
    ));
    assert!(matches!(
        &second.children[0].content,
        Some(Content::Text(text)) if text.value == "G."
    ));
    assert_eq!(
        layout_generated::generated_kind(&first.children[0]),
        Some(GeneratedKind::Marker)
    );

    let positioned = layout_block(&layout, constraints_width(240.0), &TestMeasurer);
    let first = find_positioned_by_id(&positioned, "first").unwrap();
    assert!(first.children[0].x < first.children[1].x);
    assert_eq!(first.children[0].y, first.children[1].y);
}

#[test]
fn pseudo_content_evaluates_scoped_counters_attributes_and_source_order() {
    let render = parse_browser_render_tree(
            "<section><h2 id='one' title='Intro'>Alpha</h2><h2 id='two' title='Next'>Beta</h2></section>",
        )
        .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
            mosaic_html_theme(),
            ["section { counter-reset: chapter 0; } h2 { counter-increment: chapter; } \
              h2::before { content: 'Chapter ' counter(chapter, upper-roman) ': ' attr(title) ' — '; } \
              h2::after { content: '!'; color: red; }"],
        )
        .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let one = find_by_id(&layout, "one").unwrap();
    let two = find_by_id(&layout, "two").unwrap();
    let Some(Content::Text(one_before)) = &one.children[0].content else {
        panic!("expected generated text");
    };
    let Some(Content::Text(two_before)) = &two.children[0].content else {
        panic!("expected generated text");
    };
    assert_eq!(one_before.value, "Chapter I: Intro — ");
    assert_eq!(two_before.value, "Chapter II: Next — ");
    assert!(matches!(
        &one.children[2].content,
        Some(Content::Text(text)) if text.value == "!" && text.color == rgb(255, 0, 0)
    ));
    assert_eq!(
        layout_generated::generated_kind(&one.children[0]),
        Some(GeneratedKind::Before)
    );
    assert_eq!(
        layout_generated::generated_kind(&one.children[2]),
        Some(GeneratedKind::After)
    );
    assert!(one.children[0].id.is_none() && one.children[2].id.is_none());
}

#[test]
fn attribute_and_structural_selectors_match_rendered_element_positions() {
    let render = parse_browser_render_tree(
            "<section><p id='first' title='lead story'>One</p><p id='second'>Two</p><p id='last'>Three</p></section>",
        )
        .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["p[title~='story']:first-child { color: red; } \
              p:nth-child(2) { color: green; } p:last-child { color: blue; }"],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    assert_eq!(
        first_text(find_by_id(&layout, "first").unwrap())
            .unwrap()
            .color,
        rgb(255, 0, 0)
    );
    assert_eq!(
        first_text(find_by_id(&layout, "second").unwrap())
            .unwrap()
            .color,
        rgb(0, 128, 0)
    );
    assert_eq!(
        first_text(find_by_id(&layout, "last").unwrap())
            .unwrap()
            .color,
        rgb(0, 0, 255)
    );
}

#[test]
fn viewport_media_and_import_metadata_remain_parser_owned() {
    let stylesheet = HtmlAuthorStylesheet::parse(
        "@import url('base.css') screen and (min-width: 400px); \
             @media screen and (max-width: 500px) { p { color: red; } } \
             @media screen and (min-width: 501px) { p { color: blue; } }",
    )
    .unwrap();
    assert_eq!(stylesheet.imports().len(), 1);
    assert_eq!(stylesheet.imports()[0].href, "base.css");
    assert!(stylesheet.imports()[0]
        .media
        .as_deref()
        .is_some_and(|media| media.contains("min-width")));

    let render = parse_browser_render_tree("<p>Viewport</p>").unwrap();
    let mut narrow = HtmlStyleContext::new(mosaic_html_theme()).with_viewport(480.0, 320.0);
    narrow.author_stylesheets.push(stylesheet.clone());
    let mut wide = HtmlStyleContext::new(mosaic_html_theme()).with_viewport(800.0, 600.0);
    wide.author_stylesheets.push(stylesheet);
    assert_eq!(
        first_text(&html_render_tree_to_layout_with_style_context(
            &render,
            &narrow,
            &never_visited,
        ))
        .unwrap()
        .color,
        rgb(255, 0, 0)
    );
    assert_eq!(
        first_text(&html_render_tree_to_layout_with_style_context(
            &render,
            &wide,
            &never_visited,
        ))
        .unwrap()
        .color,
        rgb(0, 0, 255)
    );
}

#[test]
fn maps_heading_link_and_resolved_image_metadata() {
    let render = parse_browser_render_tree(
        r#"<base href="https://example.test/docs/">
               <h2 id="intro">Hello</h2>
               <p>Read <a href="next.html">next</a>.</p>
               <img src="logo.gif" alt="Logo" width="64" height="32">"#,
    )
    .unwrap();
    let layout = html_render_tree_to_layout(&render, &mosaic_html_theme());

    let heading = find_by_id(&layout, "intro").unwrap();
    let heading_text = first_text(heading).unwrap();
    assert_eq!(heading_text.value, "Hello");
    assert_eq!(heading_text.font.size, 20.0);

    let link = find_by_html_role(&layout, "link").unwrap();
    assert_eq!(
        html_string(link, "href"),
        Some("https://example.test/docs/next.html")
    );
    assert_eq!(first_text(link).unwrap().color, rgb(0, 0, 238));

    let image = find_by_html_role(&layout, "image").unwrap();
    assert_eq!(image.width, Some(SizeValue::Fixed(64.0)));
    assert_eq!(image.height, Some(SizeValue::Fixed(32.0)));
    assert!(matches!(
        image.content.as_ref(),
        Some(Content::Image(content))
            if content.src == "https://example.test/docs/logo.gif"
    ));
}

#[test]
fn omits_hidden_browser_content() {
    let render = parse_browser_render_tree(
        "<p>shown</p><p aria-hidden=\"true\">visual</p><p hidden>hidden</p>",
    )
    .unwrap();
    let layout = html_render_tree_to_layout(&render, &mosaic_html_theme());
    let text = all_text(&layout);
    assert_eq!(text, vec!["shown", "visual"]);
}

#[test]
fn details_only_lays_out_its_summary_until_opened() {
    let closed =
        parse_browser_render_tree("<details><summary>More</summary><p>Hidden body</p></details>")
            .unwrap();
    let open = parse_browser_render_tree(
        "<details open><summary>More</summary><p>Visible body</p></details>",
    )
    .unwrap();
    let fallback = parse_browser_render_tree("<details><p>Hidden body</p></details>").unwrap();

    let closed_layout = html_render_tree_to_layout(&closed, &mosaic_html_theme());
    let closed_text = all_text(&closed_layout);
    assert!(closed_text.contains(&"More"));
    assert!(!closed_text.contains(&"Hidden body"));
    let open_layout = html_render_tree_to_layout(&open, &mosaic_html_theme());
    let open_text = all_text(&open_layout);
    assert!(open_text.contains(&"More"));
    assert!(open_text.contains(&"Visible body"));
    assert_eq!(
        all_text(&html_render_tree_to_layout(&fallback, &mosaic_html_theme())),
        vec!["Details"]
    );
}

#[test]
fn closed_surfaces_are_hidden_and_open_surfaces_join_the_root_top_layer() {
    let render = parse_browser_render_tree(
            "<main><dialog id='closed'>Closed</dialog><div><dialog id='modal' open aria-modal='true'>Modal</dialog></div><div id='menu' popover>Menu</div></main>",
        )
        .unwrap();
    let layout = html_render_tree_to_layout(&render, &mosaic_html_theme());

    assert!(find_by_id(&layout, "closed").is_none());
    assert!(find_by_id(&layout, "menu").is_none());
    let modal = find_by_id(&layout, "modal").expect("open dialog should be visible");
    assert!(matches!(
        modal.ext.get("html"),
        Some(ExtValue::Map(values))
            if values.get("topLayer") == Some(&ExtValue::Bool(true))
                && values.get("topLayerModal") == Some(&ExtValue::Bool(true))
    ));
    assert_eq!(
        PositionedStyle::from_layout(modal).position,
        Position::Fixed
    );
    assert!(layout.children.iter().any(|child| matches!(
        child.ext.get("html"),
        Some(ExtValue::Map(values))
            if values.get("topLayerBackdrop") == Some(&ExtValue::Bool(true))
    )));
    assert_eq!(
        layout.children.last().and_then(|node| node.id.as_deref()),
        Some("modal")
    );
}

#[test]
fn preformatted_content_projects_shared_white_space_policy() {
    let render = parse_browser_render_tree("<pre>one  two\nthree</pre>").unwrap();
    let layout = html_render_tree_to_layout(&render, &mosaic_html_theme());
    let pre = find_by_html_role(&layout, "preformatted").unwrap();
    assert!(matches!(
        pre.ext.get("block"),
        Some(ExtValue::Map(values))
            if values.get("whiteSpace") == Some(&ExtValue::Str("pre".into()))
    ));
}

#[test]
fn parser_to_positioned_layout_acceptance_path_is_executable() {
    let render = parse_browser_render_tree(
        r#"<base href="https://example.test/">
               <main><h1>Mosaic lives</h1>
               <p>The browser pipeline is <a href="status">connected</a>.</p></main>"#,
    )
    .unwrap();
    let layout = html_render_tree_to_layout(&render, &mosaic_html_theme());
    let positioned = layout_block(&layout, constraints_width(640.0), &TestMeasurer);

    assert_eq!(positioned.width, 640.0);
    assert!(positioned.height > 0.0);
    assert_eq!(
        positioned_text(&positioned),
        vec!["Mosaic lives", "The browser pipeline is", " connected", ".",]
    );
    let link = find_positioned_by_html_role(&positioned, "link").unwrap();
    let leading_text = find_positioned_text(&positioned, "The browser pipeline is").unwrap();
    let trailing_text = find_positioned_text(&positioned, ".").unwrap();
    assert_eq!(link.y, leading_text.y);
    assert_eq!(trailing_text.y, link.y);
    assert!(link.x > leading_text.x);
    assert!(trailing_text.x > link.x);
    assert_eq!(
        positioned_html_string(link, "href"),
        Some("https://example.test/status")
    );
}

fn find_by_id<'a>(node: &'a LayoutNode, id: &str) -> Option<&'a LayoutNode> {
    if node.id.as_deref() == Some(id) {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_by_id(child, id))
}

fn find_by_html_role<'a>(node: &'a LayoutNode, role: &str) -> Option<&'a LayoutNode> {
    if html_string(node, "role") == Some(role) {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_by_html_role(child, role))
}

fn find_by_href<'a>(node: &'a LayoutNode, href: &str) -> Option<&'a LayoutNode> {
    if html_string(node, "href") == Some(href) {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_by_href(child, href))
}

fn html_string<'a>(node: &'a LayoutNode, key: &str) -> Option<&'a str> {
    let ExtValue::Map(values) = node.ext.get("html")? else {
        return None;
    };
    let ExtValue::Str(value) = values.get(key)? else {
        return None;
    };
    Some(value)
}

fn first_text(node: &LayoutNode) -> Option<&TextContent> {
    if let Some(Content::Text(text)) = &node.content {
        return Some(text);
    }
    node.children.iter().find_map(first_text)
}

#[test]
fn form_controls_project_intrinsic_sizes_state_and_computed_appearance() {
    let render = parse_browser_render_tree(
        "<input id='query' name='q' value='hello' size='12'>\
             <textarea rows='4' cols='30'>memo</textarea>\
             <select><option>Short</option><option selected>Long option</option></select>\
             <input type='checkbox' checked disabled>",
    )
    .unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["#query { appearance: none; width: 120px; min-width: 100px; max-width: 140px; }"],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
    let controls = collect_layout_controls(&layout);

    assert_eq!(controls.len(), 4);
    assert_eq!(controls[0].0.key, "control:0:id:query");
    assert_eq!(controls[0].0.name.as_deref(), Some("q"));
    assert_eq!(controls[0].0.appearance, ControlAppearance::None);
    assert_eq!(controls[0].1.width, Some(SizeValue::Fixed(120.0)));
    assert_eq!(controls[0].1.min_width, Some(100.0));
    assert_eq!(controls[1].0.kind, ControlKind::TextArea);
    assert_eq!((controls[1].0.columns, controls[1].0.rows), (30, 4));
    assert_eq!(controls[2].0.display_value(), "Long option");
    assert!(controls[3].0.checked && controls[3].0.disabled);
}

fn collect_layout_controls(node: &LayoutNode) -> Vec<(layout_controls::ControlState, &LayoutNode)> {
    let mut values = Vec::new();
    if let Some(control) = layout_controls::control_state(node) {
        values.push((control, node));
    }
    for child in &node.children {
        values.extend(collect_layout_controls(child));
    }
    values
}

fn all_text(node: &LayoutNode) -> Vec<&str> {
    let mut values = Vec::new();
    if let Some(Content::Text(text)) = &node.content {
        values.push(text.value.as_str());
    }
    for child in &node.children {
        values.extend(all_text(child));
    }
    values
}

fn positioned_text(node: &PositionedNode) -> Vec<&str> {
    let mut values = Vec::new();
    if let Some(Content::Text(text)) = &node.content {
        values.push(text.value.as_str());
    }
    for child in &node.children {
        values.extend(positioned_text(child));
    }
    values
}

fn find_positioned_text<'a>(node: &'a PositionedNode, value: &str) -> Option<&'a PositionedNode> {
    if matches!(&node.content, Some(Content::Text(text)) if text.value == value) {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_positioned_text(child, value))
}

fn find_positioned_by_id<'a>(node: &'a PositionedNode, id: &str) -> Option<&'a PositionedNode> {
    if node.id.as_deref() == Some(id) {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_positioned_by_id(child, id))
}

fn collect_positioned_by_href<'a>(
    node: &'a PositionedNode,
    href: &str,
    matches: &mut Vec<&'a PositionedNode>,
) {
    if positioned_html_string(node, "href") == Some(href) {
        matches.push(node);
    }
    for child in &node.children {
        collect_positioned_by_href(child, href, matches);
    }
}

fn find_positioned_by_html_role<'a>(
    node: &'a PositionedNode,
    role: &str,
) -> Option<&'a PositionedNode> {
    if positioned_html_string(node, "role") == Some(role) {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_positioned_by_html_role(child, role))
}

fn positioned_html_string<'a>(node: &'a PositionedNode, key: &str) -> Option<&'a str> {
    let ExtValue::Map(values) = node.ext.get("html")? else {
        return None;
    };
    let ExtValue::Str(value) = values.get(key)? else {
        return None;
    };
    Some(value)
}

#[test]
fn client_side_image_maps_follow_usemap_into_layout_metadata() {
    let render = parse_browser_render_tree(
        "<img id='plan' src='plan.gif' width='200' height='100' usemap='#zones'>\
             <map name='zones'><area id='north' shape='rect' coords='0,0,80,50' \
             href='north.html' alt='North' target='preview'></map>",
    )
    .unwrap();
    let layout = html_render_tree_to_layout(&render, &mosaic_html_theme());
    let image = find_by_id(&layout, "plan").expect("mapped image should remain visible");
    let ExtValue::Map(map) = image.ext.get("imageMap").expect("image-map metadata") else {
        panic!("image-map metadata should be a map");
    };
    assert_eq!(map.get("name"), Some(&ExtValue::Str("zones".into())));
    assert_eq!(map.get("coordinateWidth"), Some(&ExtValue::Float(200.0)));
    let Some(ExtValue::List(areas)) = map.get("areas") else {
        panic!("mapped areas should be ordered");
    };
    let ExtValue::Map(area) = &areas[0] else {
        panic!("area metadata should be a map");
    };
    assert_eq!(
        area.get("key"),
        Some(&ExtValue::Str(
            "image-map:id:plan:map:zones:id:north".into()
        ))
    );
    assert_eq!(area.get("href"), Some(&ExtValue::Str("north.html".into())));
    assert_eq!(area.get("focusOrder"), Some(&ExtValue::Int(0)));
    assert_eq!(area.get("tabIndex"), Some(&ExtValue::Int(0)));
}

#[test]
fn authored_focusability_projects_generic_role_name_and_order() {
    let render = parse_browser_render_tree(
        "<div id='action' role='button' tabindex='3' aria-label='Run report'>Run</div>\
             <section id='editor' contenteditable aria-label='Notes'>Draft</section>\
             <div id='skipped' tabindex='-1'>Skip</div>",
    )
    .unwrap();
    let layout = html_render_tree_to_layout(&render, &mosaic_html_theme());
    let action = find_by_id(&layout, "action").unwrap();
    let editor = find_by_id(&layout, "editor").unwrap();
    let skipped = find_by_id(&layout, "skipped").unwrap();
    let ExtValue::Map(action_html) = action.ext.get("html").unwrap() else {
        panic!("generic focus metadata should be a map");
    };
    assert_eq!(
        action_html.get("authoredRole"),
        Some(&ExtValue::Str("button".into()))
    );
    assert_eq!(
        action_html.get("accessibleName"),
        Some(&ExtValue::Str("Run report".into()))
    );
    assert_eq!(action_html.get("focusOrder"), Some(&ExtValue::Int(0)));
    assert_eq!(action_html.get("tabIndex"), Some(&ExtValue::Int(3)));
    let ExtValue::Map(editor_html) = editor.ext.get("html").unwrap() else {
        panic!("editor focus metadata should be a map");
    };
    assert_eq!(
        editor_html.get("editingMode"),
        Some(&ExtValue::Str("richtext".into()))
    );
    assert_eq!(editor_html.get("focusOrder"), Some(&ExtValue::Int(1)));
    let ExtValue::Map(skipped_html) = skipped.ext.get("html").unwrap() else {
        panic!("skipped metadata should be a map");
    };
    assert!(!skipped_html.contains_key("focusOrder"));
}

#[test]
fn aria_states_take_nothing_out_of_the_focus_order() {
    for state in ["aria-disabled=true", "aria-hidden=true"] {
        let tree = coding_adventures_html_parser::parse_browser_render_tree(&format!(
            "<button accesskey=k {state}>go</button>"
        ))
        .unwrap();
        let mut nodes: Vec<&BrowserRenderNode> = tree.children.iter().collect();
        let button = loop {
            let node = nodes.pop().expect("a button");
            if node.role == "control" {
                break node;
            }
            nodes.extend(&node.children);
        };
        assert_eq!(sequential_focus_order(button), Some(0), "{state}");
        assert!(access_key_eligible(button), "{state}");
    }
}

// ---------------------------------------------------------------------
// Property-level cascade tables
//
// Each row is a declaration block and the computed value CSS gives it. The
// helper drives the real parse, expand, cascade and apply stages on the
// root style, without building a document around them.
// ---------------------------------------------------------------------

fn test_context() -> HtmlStyleContext {
    HtmlStyleContext::new(mosaic_html_theme()).with_viewport(400.0, 200.0)
}

/// The computed style of `css` applied on top of `style`.
fn cascade(mut style: HtmlComputedStyle, css: &str) -> HtmlComputedStyle {
    if css.is_empty() {
        return style;
    }
    let context = test_context();
    let mut winners = HashMap::new();
    let mut order = 0;
    let declarations = parse_inline_declarations(css).unwrap_or_else(|e| panic!("{css}: {e}"));
    record_declarations(
        &mut winners,
        &declarations,
        Specificity {
            types: 1,
            ..Specificity::default()
        },
        &mut order,
    );
    apply_declaration_winners(&mut style, winners, &context);
    style
}

fn computed(css: &str) -> HtmlComputedStyle {
    cascade(root_computed_style(&test_context()), css)
}

/// Assert one computed member per declaration block.
macro_rules! table {
        ($member:expr; $($css:literal => $expected:expr),+ $(,)?) => {
            $(
                let style = computed($css);
                assert_eq!($member(&style), $expected, "{}", $css);
            )+
        };
    }

#[test]
fn keyword_properties_compute_their_keyword_or_initial_value() {
    table!(|s: &HtmlComputedStyle| s.object_fit;
        "object-fit: contain" => ImageFit::Contain,
        "object-fit: scale-down" => ImageFit::Contain,
        "object-fit: cover" => ImageFit::Cover,
        "object-fit: none" => ImageFit::None,
        "object-fit: fill" => ImageFit::Fill,
    );
    table!(|s: &HtmlComputedStyle| s.appearance;
        "appearance: none" => ControlAppearance::None,
        "appearance: auto" => ControlAppearance::Auto,
    );
    table!(|s: &HtmlComputedStyle| s.float.side;
        "float: left" => FloatSide::Left,
        "float: right" => FloatSide::Right,
        "float: none" => FloatSide::None,
    );
    table!(|s: &HtmlComputedStyle| s.float.clear;
        "clear: left" => Clear::Left,
        "clear: right" => Clear::Right,
        "clear: both" => Clear::Both,
        "clear: none" => Clear::None,
    );
    table!(|s: &HtmlComputedStyle| s.positioned.position;
        "position: relative" => Position::Relative,
        "position: absolute" => Position::Absolute,
        "position: fixed" => Position::Fixed,
        "position: sticky" => Position::Sticky,
        "position: static" => Position::Static,
    );
    table!(|s: &HtmlComputedStyle| (s.positioned.overflow_x, s.positioned.overflow_y);
        "overflow: hidden" => (Overflow::Hidden, Overflow::Hidden),
        "overflow: auto scroll" => (Overflow::Auto, Overflow::Scroll),
        "overflow-x: scroll" => (Overflow::Scroll, Overflow::Visible),
        "overflow-y: auto" => (Overflow::Visible, Overflow::Auto),
        "overflow: visible" => (Overflow::Visible, Overflow::Visible),
    );
    table!(|s: &HtmlComputedStyle| s.table_container.layout;
        "table-layout: fixed" => TableLayout::Fixed,
        "table-layout: auto" => TableLayout::Auto,
    );
    table!(|s: &HtmlComputedStyle| s.table_container.border_collapse;
        "border-collapse: collapse" => BorderCollapse::Collapse,
        "border-collapse: separate" => BorderCollapse::Separate,
    );
    table!(|s: &HtmlComputedStyle| s.table_container.caption_side;
        "caption-side: bottom" => CaptionSide::Bottom,
        "caption-side: top" => CaptionSide::Top,
    );
    table!(|s: &HtmlComputedStyle| s.table_item.vertical_align;
        "vertical-align: top" => VerticalAlign::Top,
        "vertical-align: text-top" => VerticalAlign::Top,
        "vertical-align: bottom" => VerticalAlign::Bottom,
        "vertical-align: text-bottom" => VerticalAlign::Bottom,
        "vertical-align: middle" => VerticalAlign::Middle,
    );
    table!(|s: &HtmlComputedStyle| s.text_align;
        "text-align: center" => TextAlign::Center,
        "text-align: right" => TextAlign::End,
        "text-align: end" => TextAlign::End,
        "text-align: left" => TextAlign::Start,
    );
    table!(|s: &HtmlComputedStyle| s.white_space.clone();
        "white-space: pre" => "pre",
        "white-space: nowrap" => "nowrap",
        "white-space: bogus" => "normal",
    );
    table!(|s: &HtmlComputedStyle| s.box_decoration_break;
        "box-decoration-break: clone" => BoxDecorationBreak::Clone,
        "box-decoration-break: slice" => BoxDecorationBreak::Slice,
    );
    table!(|s: &HtmlComputedStyle| s.box_sizing.clone();
        "box-sizing: border-box" => "border-box",
        "box-sizing: content-box" => "content-box",
    );
}

#[test]
fn flex_and_grid_alignment_keywords_reach_both_layout_models() {
    table!(|s: &HtmlComputedStyle| s.flex_container.direction;
        "flex-direction: row" => FlexDirection::Row,
        "flex-direction: row-reverse" => FlexDirection::RowReverse,
        "flex-direction: column" => FlexDirection::Column,
        "flex-direction: column-reverse" => FlexDirection::ColumnReverse,
        "flex-flow: row" => FlexDirection::Row,
        "flex-flow: row-reverse" => FlexDirection::RowReverse,
        "flex-flow: column" => FlexDirection::Column,
        "flex-flow: column-reverse" => FlexDirection::ColumnReverse,
    );
    table!(|s: &HtmlComputedStyle| s.flex_container.wrap;
        "flex-wrap: wrap" => FlexWrap::Wrap,
        "flex-wrap: wrap-reverse" => FlexWrap::WrapReverse,
        "flex-wrap: nowrap" => FlexWrap::NoWrap,
        "flex-flow: nowrap" => FlexWrap::NoWrap,
        "flex-flow: column wrap" => FlexWrap::Wrap,
        "flex-flow: wrap-reverse bogus" => FlexWrap::WrapReverse,
    );
    table!(|s: &HtmlComputedStyle| (s.flex_container.justify_content, s.grid_container.justify_content);
        "justify-content: flex-end" => (JustifyContent::End, GridContentAlignment::End),
        "justify-content: center" => (JustifyContent::Center, GridContentAlignment::Center),
        "justify-content: space-between" => (JustifyContent::SpaceBetween, GridContentAlignment::SpaceBetween),
        "justify-content: space-around" => (JustifyContent::SpaceAround, GridContentAlignment::SpaceAround),
        "justify-content: space-evenly" => (JustifyContent::SpaceEvenly, GridContentAlignment::SpaceEvenly),
        "justify-content: start" => (JustifyContent::Start, GridContentAlignment::Start),
        "justify-content: stretch" => (JustifyContent::Start, GridContentAlignment::Stretch),
    );
    table!(|s: &HtmlComputedStyle| (s.flex_container.align_content, s.grid_container.align_content);
        "align-content: flex-start" => (AlignContent::Start, GridContentAlignment::Start),
        "align-content: end" => (AlignContent::End, GridContentAlignment::End),
        "align-content: center" => (AlignContent::Center, GridContentAlignment::Center),
        "align-content: space-between" => (AlignContent::SpaceBetween, GridContentAlignment::SpaceBetween),
        "align-content: space-around" => (AlignContent::SpaceAround, GridContentAlignment::SpaceAround),
        "align-content: space-evenly" => (AlignContent::SpaceEvenly, GridContentAlignment::SpaceEvenly),
        "align-content: stretch" => (AlignContent::Stretch, GridContentAlignment::Stretch),
    );
    table!(|s: &HtmlComputedStyle| (s.flex_container.align_items, s.grid_container.align_items);
        "align-items: flex-start" => (AlignItems::Start, GridAlignment::Start),
        "align-items: self-end" => (AlignItems::End, GridAlignment::End),
        "align-items: center" => (AlignItems::Center, GridAlignment::Center),
        "align-items: stretch" => (AlignItems::Stretch, GridAlignment::Stretch),
    );
    table!(|s: &HtmlComputedStyle| (s.flex_item.align_self, s.grid_item.align_self);
        "align-self: start" => (AlignSelf::Start, GridSelfAlignment::Start),
        "align-self: flex-end" => (AlignSelf::End, GridSelfAlignment::End),
        "align-self: center" => (AlignSelf::Center, GridSelfAlignment::Center),
        "align-self: stretch" => (AlignSelf::Stretch, GridSelfAlignment::Stretch),
        "align-self: auto" => (AlignSelf::Auto, GridSelfAlignment::Auto),
    );
    table!(|s: &HtmlComputedStyle| s.grid_container.justify_items;
        "justify-items: end" => GridAlignment::End,
    );
    table!(|s: &HtmlComputedStyle| s.grid_item.justify_self;
        "justify-self: center" => GridSelfAlignment::Center,
    );
    // CSS Box Alignment: a single value of a `place-*` shorthand is used
    // for both axes.
    table!(|s: &HtmlComputedStyle| (s.grid_container.align_items, s.grid_container.justify_items);
        "place-items: center" => (GridAlignment::Center, GridAlignment::Center),
        "place-items: start end" => (GridAlignment::Start, GridAlignment::End),
    );
    table!(|s: &HtmlComputedStyle| (s.grid_item.align_self, s.grid_item.justify_self);
        "place-self: center" => (GridSelfAlignment::Center, GridSelfAlignment::Center),
        "place-self: start end" => (GridSelfAlignment::Start, GridSelfAlignment::End),
    );
    table!(|s: &HtmlComputedStyle| (s.grid_container.align_content, s.grid_container.justify_content);
        "place-content: center" => (GridContentAlignment::Center, GridContentAlignment::Center),
        "place-content: start end" => (GridContentAlignment::Start, GridContentAlignment::End),
    );
    // An empty value list leaves the style alone.
    let mut style = computed("");
    apply_place_items(&mut style, &[]);
    apply_place_self(&mut style, &[]);
    apply_place_content(&mut style, &[]);
    assert_eq!(style, computed(""));
}

#[test]
fn gaps_order_and_flex_factors() {
    table!(|s: &HtmlComputedStyle| (s.flex_container.row_gap, s.flex_container.column_gap);
        "gap: 4px" => (4.0, 4.0),
        "grid-gap: 4px 8px" => (4.0, 8.0),
        "row-gap: 3px" => (3.0, 0.0),
        "grid-row-gap: 3px" => (3.0, 0.0),
        "column-gap: 5px" => (0.0, 5.0),
        "grid-column-gap: 5px" => (0.0, 5.0),
        "row-gap: wide" => (0.0, 0.0),
        "column-gap: wide" => (0.0, 0.0),
        "gap: wide" => (0.0, 0.0),
    );
    table!(|s: &HtmlComputedStyle| (s.flex_item.order, s.grid_item.order);
        "order: -2" => (-2, -2),
        "order: first" => (0, 0),
    );
    // CSS Flexbox: grow and shrink are non-negative numbers; anything else
    // is an invalid declaration and leaves the initial values 0 and 1.
    table!(|s: &HtmlComputedStyle| (s.flex_item.grow, s.flex_item.shrink);
        "flex-grow: 2; flex-shrink: 3" => (2.0, 3.0),
        "flex-grow: none; flex-shrink: none" => (0.0, 1.0),
        "flex: none" => (0.0, 0.0),
        "flex: auto" => (1.0, 1.0),
        "flex: initial" => (0.0, 1.0),
        "flex: 2" => (2.0, 1.0),
        "flex: 2 3 10px" => (2.0, 3.0),
    );
    table!(|s: &HtmlComputedStyle| s.flex_item.basis;
        "flex-basis: auto" => FlexBasis::Auto,
        "flex-basis: content" => FlexBasis::Content,
        "flex-basis: min-content" => FlexBasis::MinContent,
        "flex-basis: 25%" => FlexBasis::Percent(0.25),
        "flex-basis: 40px" => FlexBasis::Points(40.0),
        "flex-basis: wide" => FlexBasis::Auto,
        "flex: none" => FlexBasis::Auto,
        "flex: auto" => FlexBasis::Auto,
        // `flex: <grow>` means `<grow> 1 0%`.
        "flex: 2" => FlexBasis::Percent(0.0),
        "flex: 2 3 10px" => FlexBasis::Points(10.0),
    );
    assert_eq!(
        parse_flex_basis(&[], &computed(""), &test_context()),
        FlexBasis::Auto
    );
}

#[test]
fn grid_placement_and_track_properties() {
    table!(|s: &HtmlComputedStyle| (s.grid_item.column_start, s.grid_item.column_end);
        "grid-column: 2 / 4" => (Some(2), Some(4)),
        "grid-column: 2" => (Some(2), None),
        "grid-column-start: 3; grid-column-end: 5" => (Some(3), Some(5)),
        "grid-column-start: auto" => (None, None),
        // Line zero is invalid.
        "grid-column-start: 0" => (None, None),
    );
    table!(|s: &HtmlComputedStyle| (s.grid_item.row_start, s.grid_item.row_end);
        "grid-row: 1 / 3" => (Some(1), Some(3)),
        "grid-row-start: 2; grid-row-end: 6" => (Some(2), Some(6)),
    );
    table!(|s: &HtmlComputedStyle| (s.grid_item.row_span, s.grid_item.column_span);
        "grid-row-end: span 3" => (3, 1),
        "grid-column: span 2" => (1, 2),
    );
    table!(|s: &HtmlComputedStyle| s.grid_item.area.clone();
        "grid-area: header" => Some("header".to_string()),
        "grid-area: auto" => None,
    );
    table!(|s: &HtmlComputedStyle| {
            let item = &s.grid_item;
            (item.row_start, item.column_start, item.row_end, item.column_end)
        };
        "grid-area: 1 / 2 / 3 / 4" => (Some(1), Some(2), Some(3), Some(4)),
        "grid-area: 1 / 2 / 3 / 4 / 5" => (Some(1), Some(2), Some(3), Some(4)),
    );
    table!(|s: &HtmlComputedStyle| s.grid_container.auto_flow;
        "grid-auto-flow: row" => GridAutoFlow::Row,
        "grid-auto-flow: column" => GridAutoFlow::Column,
        "grid-auto-flow: dense" => GridAutoFlow::RowDense,
        "grid-auto-flow: column dense" => GridAutoFlow::ColumnDense,
    );
    table!(|s: &HtmlComputedStyle| (s.grid_container.auto_rows.clone(), s.grid_container.auto_columns.clone());
        "grid-auto-rows: 0; grid-auto-columns: 2em" => (GridTrack::Points(0.0), GridTrack::Points(28.0)),
        "grid-auto-rows: 1rem; grid-auto-columns: 50%" => (GridTrack::Points(14.0), GridTrack::Percent(0.5)),
        "grid-auto-rows: tall; grid-auto-columns: poem" => (GridTrack::Auto, GridTrack::Auto),
        "grid-auto-rows: stem" => (GridTrack::Auto, GridTrack::Auto),
    );
    let tracks = vec![GridTrack::Points(10.0), GridTrack::Fraction(1.0)];
    // An unparsable track list leaves the initial template in place.
    let grid = computed("").grid_container;
    let initial = (grid.template_rows, grid.template_columns);
    table!(|s: &HtmlComputedStyle| (s.grid_container.template_rows.clone(), s.grid_container.template_columns.clone());
        "grid-template-rows: 10px 1fr; grid-template-columns: 10px 1fr" => (tracks.clone(), tracks.clone()),
        "grid-template: 10px 1fr / 10px 1fr" => (tracks.clone(), tracks.clone()),
        "grid: 10px 1fr / 10px 1fr" => (tracks.clone(), tracks.clone()),
        "grid-template: poem / poem" => initial.clone(),
        "grid-template: 10px" => initial.clone(),
        "grid-template-rows: poem; grid-template-columns: poem" => initial.clone(),
    );
    assert_eq!(
        parse_grid_template_areas(&["'a .'".into(), "none".into()]),
        vec![vec![Some("a".to_string()), None]]
    );
}

#[test]
fn box_metrics_borders_and_insets() {
    table!(|s: &HtmlComputedStyle| (s.min_height, s.max_height);
        "min-height: 10px; max-height: 50%" => (Some(10.0), Some(100.0)),
    );
    table!(|s: &HtmlComputedStyle| s.height;
        "height: 25%" => Some(50.0),
        "height: auto" => None,
    );
    table!(|s: &HtmlComputedStyle| (s.width, s.width_percent, s.width_auto);
        "width: 30px" => (Some(30.0), None, false),
        "width: 30%" => (None, Some(0.3), false),
        "width: auto" => (None, None, true),
    );
    let insets = |s: &HtmlComputedStyle| {
        let i = s.positioned.insets;
        (i.top, i.right, i.bottom, i.left)
    };
    table!(insets;
        "top: 1px; right: 2px; bottom: 3px; left: 4px" => (Some(1.0), Some(2.0), Some(3.0), Some(4.0)),
        "top: auto" => (None, None, None, None),
        "inset: 1px" => (Some(1.0), Some(1.0), Some(1.0), Some(1.0)),
        "inset: 1px 2px" => (Some(1.0), Some(2.0), Some(1.0), Some(2.0)),
        "inset: 1px 2px 3px" => (Some(1.0), Some(2.0), Some(3.0), Some(2.0)),
        "inset: 1px 2px 3px 4px" => (Some(1.0), Some(2.0), Some(3.0), Some(4.0)),
    );
    let mut untouched = computed("");
    apply_inset_shorthand(&mut untouched, &[], &test_context());
    assert_eq!(untouched, computed(""));
    table!(|s: &HtmlComputedStyle| s.positioned.z_index;
        "z-index: 7" => Some(7),
        "z-index: auto" => None,
    );
    table!(|s: &HtmlComputedStyle| (s.table_container.border_spacing_x, s.table_container.border_spacing_y);
        "border-spacing: 2px" => (2.0, 2.0),
        "border-spacing: 2px 4px" => (2.0, 4.0),
    );
    assert_eq!(
        computed("border-spacing: wide").table_container,
        computed("").table_container
    );

    let widths = |s: &HtmlComputedStyle| {
        let w = s.border_width;
        (w.top, w.right, w.bottom, w.left)
    };
    table!(widths;
        "border-top-width: 1px; border-right-width: 2px; border-bottom-width: 3px; border-left-width: 4px" => (1.0, 2.0, 3.0, 4.0),
        "border-width: 1px 2px 3px" => (1.0, 2.0, 3.0, 2.0),
        "border-left: 5px solid red" => (0.0, 0.0, 0.0, 5.0),
        "border-top-width: thick" => (0.0, 0.0, 0.0, 0.0),
        // More than four values make the whole declaration invalid only
        // past the fourth, which the adapter ignores.
        "border-width: wide" => (0.0, 0.0, 0.0, 0.0),
    );
    let red = Some(rgb(255, 0, 0));
    table!(|s: &HtmlComputedStyle| s.border_color;
        "border-top-color: red; border-right-color: red; border-bottom-color: red; border-left-color: red" => [red; 4],
        "border-color: red" => [red; 4],
        "border-color: inherit" => [None; 4],
    );
    table!(|s: &HtmlComputedStyle| s.border_style.clone();
        "border-style: dashed" => ["dashed", "dashed", "dashed", "dashed"].map(String::from),
        "border-top-style: solid; border-right-style: dotted; border-bottom-style: double; border-left-style: hidden"
            => ["solid", "dotted", "double", "hidden"].map(String::from),
        "border-style: wavy; border-top-style: wavy" => ["none", "none", "none", "none"].map(String::from),
        "border-right: thick" => ["none", "none", "none", "none"].map(String::from),
        "border: thick" => ["none", "none", "none", "none"].map(String::from),
    );
    // Declarations of shorthands with no values expand to nothing.
    for property in ["border-width", "margin", "padding"] {
        let declaration = Declaration {
            property: property.into(),
            value: Vec::new(),
            important: false,
        };
        assert!(expand_declaration(&declaration).is_empty());
    }
    table!(|s: &HtmlComputedStyle| s.margin_auto;
        "margin: auto" => [true; 4],
    );
}

#[test]
fn colors_and_font_properties() {
    // CSS Color 4 named colour values.
    for (name, expected) in [
        ("black", (0, 0, 0)),
        ("white", (255, 255, 255)),
        ("red", (255, 0, 0)),
        ("green", (0, 128, 0)),
        ("blue", (0, 0, 255)),
        ("yellow", (255, 255, 0)),
        ("gray", (128, 128, 128)),
        ("GREY", (128, 128, 128)),
        ("silver", (192, 192, 192)),
        ("maroon", (128, 0, 0)),
        ("navy", (0, 0, 128)),
        ("purple", (128, 0, 128)),
        ("teal", (0, 128, 128)),
        ("#1a2", (0x11, 0xaa, 0x22)),
        ("#010203", (1, 2, 3)),
    ] {
        let (r, g, b) = expected;
        assert_eq!(parse_color(&[name.into()]), Some(rgb(r, g, b)), "{name}");
    }
    for bad in ["#12", "#ggg", "#gggggg", "orchidaceous"] {
        assert_eq!(parse_color(&[bad.into()]), None, "{bad}");
    }
    assert_eq!(parse_color(&[]), None);
    assert_eq!(parse_hex_color("123"), None);
    table!(|s: &HtmlComputedStyle| s.color;
        "color: bogus" => rgb(0, 0, 0),
    );
    table!(|s: &HtmlComputedStyle| s.font.family.clone();
        "font-family: 'Fira Code', serif" => "Fira Code",
    );
    table!(|s: &HtmlComputedStyle| s.font.weight;
        "font-weight: bold" => 700,
        "font-weight: 300" => 300,
        "font-weight: heavy" => 400,
    );
    table!(|s: &HtmlComputedStyle| s.font.italic;
        "font-style: italic" => true,
        "font-style: oblique" => true,
    );
    // CSS Inline: a negative line-height is invalid.
    table!(|s: &HtmlComputedStyle| s.font.line_height;
        "line-height: 2" => 2.0,
        "line-height: 0" => 1.4,
        "line-height: normal" => 1.4,
    );
    table!(|s: &HtmlComputedStyle| s.font.size;
        "font-size: 2em" => 28.0,
        "font-size: huge" => 14.0,
        "font-size: var(--missing)" => 14.0,
        "--s: 9px; font-size: var(--s)" => 9.0,
    );
    assert!((computed("font-size: 150%").font.size - 21.0).abs() < 1e-9);
    table!(|s: &HtmlComputedStyle| s.decoration;
        "text-decoration: underline" => Some(TextDecoration::underline()),
        "text-decoration-line: none" => None,
    );
}

/// CSS Variables: an undefined reference without a fallback makes the
/// declaration invalid at computed-value time; with one, the fallback is
/// used; a cycle resolves to nothing.
#[test]
fn custom_property_references_resolve_fall_back_or_invalidate() {
    table!(|s: &HtmlComputedStyle| s.color;
        "color: var(--c, red)" => rgb(255, 0, 0),
        "color: var(--c)" => rgb(0, 0, 0),
        "--a: var(--b); --b: var(--a); color: var(--a)" => rgb(0, 0, 0),
    );
}

#[test]
fn lengths_ratios_and_dimensions_reject_what_is_not_a_length() {
    let px = |value: &str| parse_css_length(&[value.to_string()]);
    assert_eq!(px("0"), Some(0.0));
    assert_eq!(px("3px"), Some(3.0));
    for bad in ["3", "-1px", "infpx", "apx"] {
        assert_eq!(px(bad), None, "{bad}");
    }
    let relative =
        |value: &str| parse_css_length_in_context(&[value.to_string()], 10.0, 16.0, 200.0);
    assert_eq!(relative("2em"), Some(20.0));
    assert_eq!(relative("2rem"), Some(32.0));
    assert_eq!(relative("5%"), Some(10.0));
    for bad in ["-2em", "infem", "4pt", "xpx"] {
        assert_eq!(relative(bad), None, "{bad}");
    }
    for bad in ["-5%", "inf%", "5"] {
        assert_eq!(parse_percentage(&[bad.to_string()]), None, "{bad}");
    }
    let ratio = |value: &str| computed(&format!("aspect-ratio: {value}")).aspect_ratio;
    assert_eq!(ratio("16 / 8"), Some(2.0));
    assert_eq!(ratio("auto 3"), Some(3.0));
    for bad in ["0", "-1", "wide", "1 / wide"] {
        assert_eq!(ratio(bad), None, "{bad}");
    }
    assert_eq!(parse_aspect_ratio(&["1/0".into()]), None);
    assert_eq!(parse_dimension(Some(" 12px ")), Some(12.0));
    for bad in [None, Some("-1"), Some("inf"), Some("wide")] {
        assert_eq!(parse_dimension(bad), None);
    }
    assert_eq!(parse_non_negative_number(&["-1".into()]), None);
    assert_eq!(parse_non_negative_number(&["inf".into()]), None);
    assert_eq!(finite_non_negative(-1.0), 0.0);
    assert_eq!(finite_non_negative(f64::NAN), 0.0);
}

// ---------------------------------------------------------------------
// Visual effects
// ---------------------------------------------------------------------

fn close(actual: Transform2D, expected: Transform2D) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(a, b)| (a - b).abs() < 1e-9)
}

/// CSS Transforms 1 function matrices, `[a b c d e f]`.
#[test]
fn transform_functions_build_their_css_matrices() {
    let matrix = |value: &str| computed(&format!("transform: {value}")).effects.transform;
    for (value, expected) in [
        ("matrix(1, 2, 3, 4, 5, 6)", [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
        ("translate(3px)", [1.0, 0.0, 0.0, 1.0, 3.0, 0.0]),
        ("translate(3px, 4px)", [1.0, 0.0, 0.0, 1.0, 3.0, 4.0]),
        ("translateX(3px)", [1.0, 0.0, 0.0, 1.0, 3.0, 0.0]),
        ("translateY(4px)", [1.0, 0.0, 0.0, 1.0, 0.0, 4.0]),
        ("scale(2)", [2.0, 0.0, 0.0, 2.0, 0.0, 0.0]),
        ("scale(2, 3)", [2.0, 0.0, 0.0, 3.0, 0.0, 0.0]),
        ("scaleX(2)", [2.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        ("scaleY(3)", [1.0, 0.0, 0.0, 3.0, 0.0, 0.0]),
        ("rotate(90deg)", [0.0, 1.0, -1.0, 0.0, 0.0, 0.0]),
        ("rotate(0.25turn)", [0.0, 1.0, -1.0, 0.0, 0.0, 0.0]),
        ("skewX(45deg)", [1.0, 0.0, 1.0, 1.0, 0.0, 0.0]),
        ("skewY(45deg)", [1.0, 1.0, 0.0, 1.0, 0.0, 0.0]),
        ("none", IDENTITY),
    ] {
        assert!(
            close(matrix(value), expected),
            "{value}: {:?}",
            matrix(value)
        );
    }
    // An invalid list is ignored as a whole.
    for value in [
        "wobble(1)",
        "matrix(1, 2)",
        "matrix(a, 0, 0, 1, 0, 0)",
        "spin",
    ] {
        assert_eq!(matrix(value), IDENTITY, "{value}");
    }
    let style = computed("");
    let context = test_context();
    for tokens in [&[][..], &["scale(", "1"][..], &["("][..]] {
        let tokens: Vec<String> = tokens.iter().map(|t| t.to_string()).collect();
        assert_eq!(parse_transform(&tokens, &style, &context), None);
    }
    assert!(close(
        rotation(parse_angle("3.141592653589793rad").unwrap()),
        rotation(180.0)
    ));
    assert_eq!(parse_angle("45"), Some(45.0));
}

/// CSS Transforms: keywords name edges, a lone value leaves the other axis
/// at `center`, and vertical keywords may come first.
#[test]
fn transform_origin_keywords_percentages_and_lengths() {
    let origin = |value: &str| {
        let o = computed(&format!("transform-origin: {value}"))
            .effects
            .transform_origin;
        (o.x, o.y)
    };
    let percent = OriginComponent::percent;
    assert_eq!(origin("left top"), (percent(0.0), percent(0.0)));
    assert_eq!(origin("right bottom"), (percent(1.0), percent(1.0)));
    assert_eq!(origin("top left"), (percent(0.0), percent(0.0)));
    assert_eq!(origin("bottom"), (percent(0.5), percent(1.0)));
    assert_eq!(origin("center"), (percent(0.5), percent(0.5)));
    assert_eq!(
        origin("25% 4px"),
        (percent(0.25), OriginComponent::length(4.0))
    );
    assert_eq!(origin("wide"), (percent(0.5), percent(0.5)));
    assert_eq!(
        parse_transform_origin(&[], &computed(""), &test_context()),
        None
    );
}

#[test]
fn filter_functions_clamp_to_their_css_ranges() {
    let filters = computed(
        "filter: blur(2px) brightness(150%) contrast(2) saturate(50%) \
             hue-rotate(90deg) invert(200%) opacity(0.5) sparkle(1)",
    )
    .effects
    .filters;
    assert_eq!(
        filters,
        vec![
            EffectFilter::Blur { radius: 2.0 },
            EffectFilter::Brightness { amount: 1.5 },
            EffectFilter::Contrast { amount: 2.0 },
            EffectFilter::Saturate { amount: 0.5 },
            EffectFilter::HueRotate { angle: 90.0 },
            EffectFilter::Invert { amount: 1.0 },
            EffectFilter::Opacity { amount: 0.5 },
        ]
    );
    assert!(computed("filter: none").effects.filters.is_empty());
    assert!(computed("filter: blur").effects.filters.is_empty());
    for bad in [
        "blur()",
        "brightness(x)",
        "contrast()",
        "saturate()",
        "hue-rotate()",
        "invert(x%)",
        "opacity()",
        "drop-shadow(red)",
        "drop-shadow(1px)",
    ] {
        let tokens = [bad.to_string()];
        assert!(
            parse_filter_list(&tokens, &computed(""), &test_context()).is_empty(),
            "{bad}"
        );
    }
}

#[test]
fn shadows_blend_modes_opacity_and_isolation() {
    let shadow = |dx, dy, blur, color: Color| EffectFilter::DropShadow {
        dx,
        dy,
        blur,
        color: EffectColor {
            r: color.r,
            g: color.g,
            b: color.b,
            a: color.a,
        },
    };
    let style = computed("box-shadow: inset 1px 2px 3px red, 9px 9px; text-shadow: 4px 5px");
    assert_eq!(
        style.box_shadow,
        Some(shadow(1.0, 2.0, 3.0, rgb(255, 0, 0)))
    );
    // The colour of a shadow defaults to the current colour.
    assert_eq!(style.text_shadow, Some(shadow(4.0, 5.0, 0.0, rgb(0, 0, 0))));
    assert_eq!(effect_style_for_layout(&style, true).filters.len(), 2);
    assert_eq!(effect_style_for_layout(&style, false).filters.len(), 1);
    assert_eq!(computed("box-shadow: none").box_shadow, None);
    table!(|s: &HtmlComputedStyle| s.effects.opacity;
        "opacity: 7" => 1.0,
        "opacity: clear" => 1.0,
    );
    table!(|s: &HtmlComputedStyle| s.effects.isolation;
        "isolation: isolate" => true,
        "isolation: auto" => false,
    );
    use EffectBlendMode as Mode;
    for (name, mode) in [
        ("multiply", Mode::Multiply),
        ("screen", Mode::Screen),
        ("overlay", Mode::Overlay),
        ("darken", Mode::Darken),
        ("lighten", Mode::Lighten),
        ("color-dodge", Mode::ColorDodge),
        ("color-burn", Mode::ColorBurn),
        ("hard-light", Mode::HardLight),
        ("soft-light", Mode::SoftLight),
        ("difference", Mode::Difference),
        ("exclusion", Mode::Exclusion),
        ("hue", Mode::Hue),
        ("saturation", Mode::Saturation),
        ("color", Mode::Color),
        ("luminosity", Mode::Luminosity),
        ("normal", Mode::Normal),
    ] {
        let style = computed(&format!("mix-blend-mode: {name}"));
        assert_eq!(style.effects.blend_mode, mode, "{name}");
    }
}

// ---------------------------------------------------------------------
// Backgrounds (CSS Backgrounds 3, UI51)
// ---------------------------------------------------------------------

fn backgrounds(css: &str) -> BackgroundStyle {
    background_style_for_layout(&computed(css), Edges::default())
}

#[test]
fn background_sources_and_gradient_stops() {
    let layers = backgrounds(
        "background-image: url('a.png'), linear-gradient(red, blue 50%), \
             linear-gradient(90deg, red, bogus), radial-gradient(red, blue), none, poem",
    )
    .layers;
    let sources: Vec<_> = layers.into_iter().map(|layer| layer.source).collect();
    assert_eq!(sources.len(), 4);
    assert_eq!(sources[0], BackgroundSource::Image("a.png".into()));
    match &sources[1] {
        BackgroundSource::LinearGradient {
            angle_degrees,
            stops,
        } => {
            // The default direction is `to bottom`, 180 degrees.
            assert_eq!(*angle_degrees, 180.0);
            assert_eq!(stops.len(), 2);
            assert_eq!(stops[1].offset, Some(0.5));
            assert_eq!(stops[0].offset, None);
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        &sources[2],
        BackgroundSource::LinearGradient { angle_degrees, stops }
            if *angle_degrees == 90.0 && stops.len() == 1
    ));
    assert!(matches!(
        &sources[3],
        BackgroundSource::RadialGradient { stops } if stops.len() == 2
    ));
    assert!(backgrounds("background: none").layers.is_empty());
}

#[test]
fn background_position_size_repeat_and_boxes_cycle_across_layers() {
    let layer = |css: &str| {
        backgrounds(&format!("background-image: url(a.png); {css}"))
            .layers
            .remove(0)
    };
    let p = LengthPercent::percent;
    let l = LengthPercent::length;
    for (value, x, y) in [
        ("left top", p(0.0), p(0.0)),
        ("right bottom", p(1.0), p(1.0)),
        ("center", p(0.5), p(0.5)),
        ("25% 4px", p(0.25), l(4.0)),
        ("2em 0", l(28.0), l(0.0)),
        ("3 bogus", l(3.0), LengthPercent::default()),
    ] {
        let got = layer(&format!("background-position: {value}"));
        assert_eq!((got.position_x, got.position_y), (x, y), "{value}");
    }
    for (value, size) in [
        ("cover", BackgroundSize::Cover),
        ("contain", BackgroundSize::Contain),
        ("auto", BackgroundSize::Auto),
        (
            "10px 50%",
            BackgroundSize::Explicit {
                width: Some(l(10.0)),
                height: Some(p(0.5)),
            },
        ),
        ("auto", BackgroundSize::Auto),
        (
            "auto 5px",
            BackgroundSize::Explicit {
                width: None,
                height: Some(l(5.0)),
            },
        ),
    ] {
        assert_eq!(layer(&format!("background-size: {value}")).size, size);
    }
    use BackgroundRepeat::{NoRepeat, Repeat, Round, Space};
    for (value, x, y) in [
        ("repeat-x", Repeat, NoRepeat),
        ("repeat-y", NoRepeat, Repeat),
        ("no-repeat", NoRepeat, NoRepeat),
        ("space round", Space, Round),
        ("repeat", Repeat, Repeat),
    ] {
        let got = layer(&format!("background-repeat: {value}"));
        assert_eq!((got.repeat_x, got.repeat_y), (x, y), "{value}");
    }
    let got = layer("background-origin: content-box; background-clip: padding-box");
    assert_eq!(got.origin, BackgroundBox::Content);
    assert_eq!(got.clip, BackgroundBox::Padding);
    let got = layer("background-origin: bogus; background-clip: bogus");
    assert_eq!(got.origin, BackgroundBox::Padding);
    assert_eq!(got.clip, BackgroundBox::Border);
    // A list shorter than the layer list repeats.
    let layers = backgrounds(
        "background-image: url(a), url(b), url(c); background-repeat: no-repeat, round",
    )
    .layers;
    assert_eq!(layers[2].repeat_x, NoRepeat);
    // The colour is clipped like the bottom-most layer.
    assert_eq!(
        backgrounds("background-clip: content-box").color_clip,
        BackgroundBox::Content
    );
    let mut style = computed("");
    style
        .background_properties
        .insert("background-clip".into(), Vec::new());
    style
        .background_properties
        .insert("background-repeat".into(), Vec::new());
    style
        .background_properties
        .insert("background-image".into(), vec!["url(a)".into()]);
    let built = background_style_for_layout(&style, Edges::default());
    assert_eq!(built.color_clip, BackgroundBox::Border);
    assert_eq!(built.layers[0].repeat_x, Repeat);
}

/// CSS `border-radius`: one to four values map to the corners as margins
/// do to sides, and `/` separates horizontal from vertical radii.
#[test]
fn corner_radii_expand_like_edge_shorthands() {
    let radii = |value: &str| {
        backgrounds(&format!("border-radius: {value}"))
            .corners
            .map(|c| (c.x.offset, c.y.offset))
    };
    assert_eq!(radii("1px"), [(1.0, 1.0); 4]);
    assert_eq!(radii("1px 2px")[2..], [(1.0, 1.0), (2.0, 2.0)]);
    assert_eq!(radii("1px 2px 3px")[2..], [(3.0, 3.0), (2.0, 2.0)]);
    assert_eq!(
        radii("1px 2px 3px 4px"),
        [(1.0, 1.0), (2.0, 2.0), (3.0, 3.0), (4.0, 4.0)]
    );
    assert_eq!(radii("5px / 2px"), [(5.0, 2.0); 4]);
    assert_eq!(radii("auto"), [(0.0, 0.0); 4]);
}

// ---------------------------------------------------------------------
// Lists, counters and generated content (UI46, CSS Lists 3)
// ---------------------------------------------------------------------

#[test]
fn list_style_and_counter_declarations() {
    table!(|s: &HtmlComputedStyle| s.list_style_position;
        "list-style-position: inside" => MarkerPosition::Inside,
        "list-style-position: outside" => MarkerPosition::Outside,
        "list-style: inside" => MarkerPosition::Inside,
        "list-style: inside; list-style: outside" => MarkerPosition::Outside,
    );
    table!(|s: &HtmlComputedStyle| s.list_style_type;
        "list-style-type: square" => Some(CounterStyle::Square),
        "list-style: circle poem" => Some(CounterStyle::Circle),
    );
    let change = |name: &str, value| CounterChange {
        name: name.into(),
        value,
    };
    table!(|s: &HtmlComputedStyle| s.counter_set.clone();
        "counter-set: a 3 b" => vec![change("a", 3), change("b", 0)],
        "counter-set: none" => Vec::new(),
    );
    table!(|s: &HtmlComputedStyle| s.counter_increment.clone();
        "counter-increment: 4 a" => vec![change("a", 1)],
    );
}

#[test]
fn content_values_parse_strings_and_counter_functions() {
    let parts = |value: &[&str]| {
        let tokens: Vec<String> = value.iter().map(|t| t.to_string()).collect();
        parse_generated_content(&tokens)
    };
    let text = |value: &str| ContentPart::Text(value.into());
    assert_eq!(parts(&["none"]), None);
    assert_eq!(parts(&["normal"]), None);
    assert_eq!(parts(&["\"a\\\"b\""]), Some(vec![text("a\"b")]));
    assert_eq!(parts(&["'x'", ",", "'y"]), Some(vec![text("x"), text("y")]));
    // Unknown identifiers and stray punctuation contribute nothing.
    assert_eq!(parts(&["open-quote", "!", "poem", "(", ")"]), None);
    assert_eq!(
        parts(&["attr (", "TITLE", ")"]),
        Some(vec![ContentPart::Attribute("title".into())])
    );
    assert_eq!(
        parts(&["counter(item, upper-roman)"]),
        Some(vec![ContentPart::Counter {
            name: "item".into(),
            style: CounterStyle::UpperRoman,
        }])
    );
    assert_eq!(
        parts(&["counters(item, \".\")"]),
        Some(vec![ContentPart::Counters {
            name: "item".into(),
            separator: ".".into(),
            style: CounterStyle::Decimal,
        }])
    );
    assert_eq!(
        parts(&["counters(item)", "counter(x, bogus)", "f(a(b))"]),
        Some(vec![
            ContentPart::Counters {
                name: "item".into(),
                separator: String::new(),
                style: CounterStyle::Decimal,
            },
            ContentPart::Counter {
                name: "x".into(),
                style: CounterStyle::Decimal,
            },
        ])
    );
    assert_eq!(split_css_arguments("'a,b', c"), ["'a,b'", "c"]);
}

// ---------------------------------------------------------------------
// Selectors and media queries
// ---------------------------------------------------------------------

/// The id of every element whose text the rule `selector` turns red.
fn selected(html: &str, selector: &str) -> Vec<String> {
    let render = parse_browser_render_tree(html).unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        [format!("{selector} {{ color: red; }}")],
    )
    .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &|_| false);
    fn walk(node: &LayoutNode, out: &mut Vec<String>) {
        if let Some(id) = &node.id {
            if first_text(node).is_some_and(|text| text.color == rgb(255, 0, 0)) {
                out.push(id.clone());
            }
        }
        node.children.iter().for_each(|child| walk(child, out));
    }
    let mut out = Vec::new();
    walk(&layout, &mut out);
    out
}

#[test]
fn selectors_match_as_selectors_level_4_describes() {
    let html = "<div><p id='a' class='x y' lang='en-GB' title='One Two'>a</p>\
                    <section><p id='b'>b</p></section><p id='c'>c</p></div>";
    for (selector, expected) in [
        ("div > p", &["a", "c"][..]),
        ("section > p", &["b"]),
        ("div p", &["a", "b", "c"]),
        ("div section p", &["b"]),
        ("article p", &[]),
        ("article > div > p", &[]),
        ("* > section > p", &["b"]),
        (".x.y", &["a"]),
        (".x.z", &[]),
        ("p#c", &["c"]),
        ("span#c", &[]),
        ("[title]", &["a"]),
        ("[title='One Two']", &["a"]),
        ("[title~='Two']", &["a"]),
        ("[lang|='en']", &["a"]),
        ("[title^='One']", &["a"]),
        ("[title$='Two']", &["a"]),
        ("[title*='e T']", &["a"]),
        ("[title='one two' i]", &["a"]),
        ("[title='one two']", &[]),
        ("p:first-child", &["a", "b"]),
        ("p:last-child", &["b", "c"]),
        ("p:nth-child(3)", &["c"]),
        // Sibling combinators are not supported, so they must not match.
        ("section ~ p", &[]),
        ("section + p", &[]),
    ] {
        assert_eq!(selected(html, selector), expected, "{selector}");
    }
    let body = |selector: &str| {
        let sheet = HtmlAuthorStylesheet::parse(&format!("{selector} {{ color: red; }}"));
        sheet.unwrap().rules[0].selectors[0].matches_virtual_body()
    };
    assert!(body("body"));
    for selector in [
        "p",
        "div body",
        "body#a",
        "body.a",
        "body[a]",
        "body:link",
        "body:first-child",
        "body::after",
    ] {
        assert!(!body(selector), "{selector}");
    }
}

#[test]
fn attribute_selectors_see_boolean_attributes_only_when_set() {
    let html = "<input id='i' disabled required readonly checked>\
                    <select multiple><option selected>o</option></select>\
                    <details open><summary>s</summary></details>";
    let render = parse_browser_render_tree(html).unwrap();
    fn find(nodes: &[BrowserRenderNode], name: &str) -> Option<BrowserRenderNode> {
        nodes.iter().find_map(|node| {
            (node.name.as_deref() == Some(name))
                .then(|| node.clone())
                .or_else(|| find(&node.children, name))
        })
    }
    let input = find(&render.children, "input").unwrap();
    for name in ["disabled", "required", "readonly", "checked", "id"] {
        assert!(node_attribute(&input, name).is_some(), "{name}");
    }
    for name in [
        "selected", "multiple", "hidden", "open", "class", "nonsense",
    ] {
        assert_eq!(node_attribute(&input, name), None, "{name}");
    }
    let select = find(&render.children, "select").unwrap();
    assert!(node_attribute(&select, "multiple").is_some());
    let option = find(&render.children, "option");
    assert!(option.is_none_or(|o| node_attribute(&o, "selected").is_some()));
    let details = find(&render.children, "details").unwrap();
    assert!(node_attribute(&details, "open").is_some());
    for name in ["disabled", "required", "readonly", "checked"] {
        assert_eq!(node_attribute(&details, name), None);
    }
    let mut hidden = details;
    hidden.hidden = true;
    assert!(node_attribute(&hidden, "hidden").is_some());
}

/// Media Queries: a comma is a logical OR; `print` and negated queries do
/// not match this screen profile; every feature of a query must hold.
#[test]
fn media_queries_evaluate_the_screen_profile() {
    let applies = |query: &str| html_media_query_applies(Some(query), 400.0, 200.0);
    assert!(html_media_query_applies(None, 400.0, 200.0));
    assert!(applies("  "));
    for query in [
        "all",
        "screen",
        "print, screen",
        "(min-width: 400px)",
        "(max-width: 400px)",
        "(min-height: 200px)",
        "(max-height: 200px)",
        "screen and (min-width: 0)",
    ] {
        assert!(applies(query), "{query}");
    }
    for query in [
        "print",
        "not screen",
        "speech",
        "(min-width: 401px)",
        "(max-width: 399px)",
        "(min-height: 201px)",
        "(max-height: 199px)",
        "(min-width: )",
    ] {
        assert!(!applies(query), "{query}");
    }
}

/// CSS Cascade: `@import` takes a string or a `url()`, then an optional
/// media list.
#[test]
fn imports_are_recognised_in_every_spelling() {
    let import = |tokens: &[&str]| {
        parse_stylesheet_import(tokens.iter().map(|t| t.to_string()).collect())
            .map(|import| (import.href, import.media))
    };
    let plain = |href: &str| Some((href.to_string(), None));
    assert_eq!(import(&["\"a.css\""]), plain("a.css"));
    assert_eq!(import(&["'a.css'"]), plain("a.css"));
    assert_eq!(import(&["url(a.css)"]), plain("a.css"));
    assert_eq!(import(&["url(", "a.css", ")"]), plain("a.css"));
    assert_eq!(
        import(&["url", "a.css", ")", "screen"]),
        Some(("a.css".into(), Some("screen".into())))
    );
    assert_eq!(import(&["a.css"]), plain("a.css"));
    assert_eq!(import(&[]), None);
    assert_eq!(import(&["url("]), None);
    assert_eq!(import(&["\"\""]), None);
    let sheet = HtmlAuthorStylesheet::parse("@import 'x.css'; @media screen { p { color: red; } }")
        .unwrap();
    assert_eq!(sheet.imports().len(), 1);
}

#[test]
fn stylesheet_errors_and_intrinsics_are_filtered() {
    let error =
        HtmlStyleContext::with_author_stylesheets(mosaic_html_theme(), ["p {"]).unwrap_err();
    assert_eq!(error.to_string(), error.message);
    let context = test_context().with_image_intrinsics(
        [
            ("ok", 1.0, 1.0),
            ("nan", f64::NAN, 1.0),
            ("zero", 0.0, 1.0),
            ("inf", 1.0, f64::INFINITY),
            ("flat", 1.0, 0.0),
        ]
        .map(|(url, w, h)| (url.to_string(), w, h)),
    );
    assert_eq!(context.image_intrinsics.len(), 1);
    // An unparsable `style` attribute is ignored, not fatal.
    let render = parse_browser_render_tree("<p style='{{{'>text</p>").unwrap();
    let layout = html_render_tree_to_layout(&render, &mosaic_html_theme());
    assert_eq!(all_text(&layout), ["text"]);
}

// ---------------------------------------------------------------------
// Whole documents
// ---------------------------------------------------------------------

fn render_with(html: &str, css: &str) -> LayoutNode {
    let render = parse_browser_render_tree(html).unwrap();
    let context = HtmlStyleContext::with_author_stylesheets(mosaic_html_theme(), [css]).unwrap();
    html_render_tree_to_layout_with_style_context(&render, &context, &never_visited)
}

#[test]
fn body_rules_reach_the_document_root() {
    let root = render_with(
        "<p>x</p>",
        "@media print { body { padding: 1px; } } \
             body { opacity: 0.5; border: 2px solid red; border-radius: 3px; }",
    );
    assert!(root.ext.contains_key("effects"));
    assert!(root.ext.contains_key("backgrounds"));
    assert_eq!(root.padding, Some(edges_all(16.0)));
    for css in [
        "body { border-radius: 3px; }",
        "body { background: url(a); }",
    ] {
        assert!(render_with("<p>x</p>", css).ext.contains_key("backgrounds"));
    }
}

/// HTML list numbering: `start`, `value` and `reversed`; CSS `::marker`,
/// `::before` and `::after` generate boxes unless they are `display: none`
/// or have empty content.
#[test]
fn markers_and_pseudo_elements_generate_boxes_only_with_content() {
    let text = |html: &str, css: &str| all_text(&render_with(html, css)).join("|");
    let list = "<ol reversed><li>a</li><!--c--><li value='7'>b</li><li>c</li></ol>";
    assert_eq!(text(list, ""), "3.|a|7.|b|6.|c");
    assert_eq!(
        text("<ul><li>a</li></ul>", "li::marker { display: none; }"),
        "a"
    );
    assert_eq!(
        text("<ul><li>a</li></ul>", "li::marker { content: ''; }"),
        "a"
    );
    assert_eq!(
        text("<ul><li>a</li></ul>", "li::marker { content: '>'; }"),
        ">|a"
    );
    assert_eq!(
        text("<ol><li>a</li></ol>", "ol { list-style-position: inside; }"),
        "1. |a"
    );
    assert_eq!(text("<p>a</p>", "p::before { content: ''; }"), "a");
    assert_eq!(
        text("<p>a</p>", "p::before { content: 'b'; display: none; }"),
        "a"
    );
    assert_eq!(text("<p>a</p>", "p::after { content: '!'; }"), "a|!");
    // A list item outside any list is number one.
    assert_eq!(text("<li>a</li>", "").matches('a').count(), 1);
    let decorated = render_with(
        "<p>a</p>",
        "p::before { content: 'b'; opacity: 0.5; border: 1px solid; }",
    );
    fn generated(node: &LayoutNode) -> Option<&LayoutNode> {
        if node.ext.contains_key("generated") {
            return Some(node);
        }
        node.children.iter().find_map(generated)
    }
    let before = generated(&decorated).unwrap();
    assert!(before.ext.contains_key("effects"));
    assert!(before.ext.contains_key("backgrounds"));
    for css in [
        "p::before { content: 'b'; border-radius: 2px; }",
        "p::before { content: 'b'; background: url(a); }",
    ] {
        let layout = render_with("<p>a</p>", css);
        assert!(generated(&layout).unwrap().ext.contains_key("backgrounds"));
    }
    // An element that has its own content is wrapped to hold the boxes.
    assert_eq!(
        text(
            "<img alt='i' src='i.gif'><p>t</p>",
            "img::after { content: 'z'; }"
        ),
        "t"
    );
}

/// HTML rendering: a `popover` or `dialog` that is not open is not
/// rendered; authored insets replace the default top-layer placement, and
/// only a modal dialog gets a backdrop.
#[test]
fn top_layer_boxes_respect_authored_insets_and_modality() {
    let root = render_with(
        "<dialog open aria-modal='true' style='bottom:1px;right:2px'><p>m</p></dialog>\
             <dialog open><p>n</p></dialog>\
             <div hidden><dialog open>x</dialog><details>y</details></div>",
        "",
    );
    let positioned: Vec<_> = root
        .children
        .iter()
        .map(PositionedStyle::from_layout)
        .filter(|style| style.position == Position::Fixed)
        .collect();
    // Backdrop, modal dialog, plain dialog.
    assert_eq!(positioned.len(), 3);
    assert_eq!(positioned[1].insets.top, None);
    assert_eq!(positioned[1].insets.left, None);
    assert_eq!(positioned[1].insets.bottom, Some(1.0));
    assert_eq!(positioned[2].insets.top, Some(36.0));
}

#[test]
fn replaced_controls_and_fallbacks_survive_conversion() {
    let root = render_with(
        "<input type='hidden' value='secret'><br><input id='f' placeholder='p'>\
             <input id='d' disabled><input id='e'>\
             <p id='empty'></p>",
        "",
    );
    assert!(!all_text(&root).contains(&"secret"));
    assert!(all_text(&root).contains(&"\n"));
    let color = |id| first_text(find_by_id(&root, id).unwrap()).unwrap().color;
    assert_eq!(color("f"), rgb(112, 112, 112));
    assert_eq!(color("d"), rgb(112, 112, 112));
    assert_eq!(
        first_text(find_by_id(&root, "e").unwrap()).unwrap().value,
        "\u{200b}"
    );
}

/// Invalid values are ignored declaration by declaration (CSS Syntax).
#[test]
fn invalid_values_leave_the_earlier_computed_value_alone() {
    // These bypass the per-side expansion, as an unexpanded winner would.
    let context = test_context();
    for (property, value) in [
        ("border-width", "wide"),
        ("border-color", "shiny"),
        ("border-style", "wavy"),
        ("font-family", ""),
        ("font-style", "upright"),
    ] {
        let mut style = computed("");
        let value: Vec<String> = value.split_whitespace().map(String::from).collect();
        let priority = CascadePriority {
            important: false,
            specificity: Specificity {
                types: 1,
                ..Specificity::default()
            },
            order: 0,
        };
        let winners = HashMap::from([(property.to_string(), (priority, value))]);
        apply_declaration_winners(&mut style, winners, &context);
        assert_eq!(style, computed(""), "{property}");
    }
    // A winner already recorded is kept against a weaker later one.
    let mut winners = HashMap::new();
    let mut order = 0;
    let red = parse_inline_declarations("color: red").unwrap();
    let blue = parse_inline_declarations("color: blue").unwrap();
    record_declarations(
        &mut winners,
        &red,
        Specificity {
            ids: 1,
            ..Specificity::default()
        },
        &mut order,
    );
    record_declarations(
        &mut winners,
        &blue,
        Specificity {
            types: 1,
            ..Specificity::default()
        },
        &mut order,
    );
    assert_eq!(winners["color"].1, ["red"]);
}

#[test]
fn tokenized_values_are_tolerated_at_their_edges() {
    let parts = |value: &str| parse_generated_content(&[value.to_string()]);
    // Trailing space, an unterminated string, a trailing backslash and a
    // function name with nothing after it: none may read past the end.
    assert_eq!(parts("'a' "), Some(vec![ContentPart::Text("a".into())]));
    assert_eq!(parts("'a\\"), Some(vec![ContentPart::Text("a\\".into())]));
    assert_eq!(parts("attr "), None);
    assert_eq!(parts("attr x"), None);
    assert_eq!(
        parts("attr(a\\'b)"),
        Some(vec![ContentPart::Attribute("a\\'b".into())])
    );
    let flex = |value: &[&str]| {
        let tokens: Vec<String> = value.iter().map(|t| t.to_string()).collect();
        let mut style = computed("");
        apply_flex_shorthand(&mut style, &tokens, &test_context());
        style.flex_item
    };
    assert_eq!(flex(&["inf"]), FlexItemStyle::default());
    assert_eq!(flex(&["-1"]), FlexItemStyle::default());
    assert_eq!(css_component_text(&["a ".into(), "(".into()]), "a(");
    let source =
        |token: &str| normalized_grid_track_source(&[token.into()], &computed(""), &test_context());
    assert_eq!(source("xem"), "xem");
    assert_eq!(source("2rem"), "28px");
}

/// Selector forms at the edges of the model, through the public conversion:
/// `|=` matches a whole value or a hyphenated prefix of it, an operator CSS
/// does not have drops the rule, and `:visited` follows the caller's history.
#[test]
fn selector_edge_cases_match_only_what_they_name() {
    let red = |html: &str, css: &str| {
        let render = parse_browser_render_tree(html).unwrap();
        let context =
            HtmlStyleContext::with_author_stylesheets(mosaic_html_theme(), [css]).unwrap();
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
        first_text(&layout).unwrap().color == rgb(255, 0, 0)
    };
    for (title, expected) in [("en", true), ("en-US", true), ("english", false)] {
        let html = format!("<p title='{title}'>x</p>");
        assert_eq!(
            red(&html, "[title|=en] { color: red }"),
            expected,
            "{title}"
        );
        assert!(red(&html, "* { color: red }"), "{title}");
    }
    assert!(!red("<a href='u'>x</a>", "a:visited { color: red }"));
    assert!(!red("<p>x</p>", "p:visited { color: red }"));
}

fn html_map(node: &LayoutNode) -> &HashMap<String, ExtValue> {
    match node.ext.get("html") {
        Some(ExtValue::Map(values)) => values,
        other => panic!("{other:?}"),
    }
}

/// HTML image maps and UI80: the map is found by name through `usemap`,
/// only areas with a URL are links, and disabled state does not arise for
/// them, so access keys and tab order follow the area's own attributes.
#[test]
fn image_maps_skip_unreachable_maps_and_areas() {
    let image_map = |html: &str| {
        let layout = render_with(html, "");
        fn find(node: &LayoutNode) -> Option<ExtValue> {
            node.ext
                .get("imageMap")
                .cloned()
                .or_else(|| node.children.iter().find_map(find))
        }
        find(&layout)
    };
    for html in [
        "<img src=a usemap='zones'><map name=zones><area href=x></map>",
        "<img src=a usemap='#'><map name=''><area href=x></map>",
        "<img src=a usemap='#other'><map name=zones></map><map></map>",
    ] {
        assert_eq!(image_map(html), None, "{html}");
    }
    let map = image_map(
        "<img id='' src=a usemap='#z' width=0 height=bad><map name=z>\
             <area><area href=''><area id='' href=b accesskey=k tabindex=-1></map>",
    )
    .unwrap();
    let ExtValue::Map(map) = map else {
        panic!("map")
    };
    assert!(!map.contains_key("coordinateWidth"));
    assert!(!map.contains_key("coordinateHeight"));
    let ExtValue::List(areas) = &map["areas"] else {
        panic!("areas")
    };
    assert_eq!(areas.len(), 1);
    let ExtValue::Map(area) = &areas[0] else {
        panic!("area")
    };
    assert_eq!(
        area["key"],
        ExtValue::Str("image-map:index:0:map:z:area:2".into())
    );
    assert_eq!(area["accessOrder"], ExtValue::Int(0));
    assert!(!area.contains_key("focusOrder"));
}

/// HTML focus: disabled, hidden and inert elements are neither in the tab
/// order nor reachable by access key.
#[test]
fn inert_and_disabled_elements_get_no_focus_or_access_order() {
    let layout = render_with(
        "<input id=a disabled accesskey=a><div inert><a id=b href=x>x</a></div>\
             <a id=c href=y accesskey=c>y</a>\
             <button id=d popovertarget=pop popovertargetaction=show>s</button>\
             <button id=e popovertarget=pop>t</button>",
        "",
    );
    let html = |id| html_map(find_by_id(&layout, id).unwrap());
    for key in ["focusOrder", "accessOrder"] {
        assert!(!html("a").contains_key(key), "{key}");
    }
    assert_eq!(html("c")["accessOrder"], ExtValue::Int(0));
    assert_eq!(
        html("d")["activationCommand"],
        ExtValue::Str("popover-show".into())
    );
    assert_eq!(
        html("e")["activationCommand"],
        ExtValue::Str("popover-toggle".into())
    );
    let render = parse_browser_render_tree("<a href=x accesskey=k>x</a>").unwrap();
    let link = &render.children[0];
    for set in [
        (|n: &mut BrowserRenderNode| n.disabled = true) as fn(&mut BrowserRenderNode),
        |n| n.hidden = true,
        |n| n.inert = true,
    ] {
        let mut node = link.clone();
        set(&mut node);
        assert_eq!(sequential_focus_order(&node), None);
        assert!(!access_key_eligible(&node));
    }
}

#[test]
fn controls_and_boxes_take_their_state_styling() {
    let render = parse_browser_render_tree("<input value=v>").unwrap();
    fn control(nodes: &[BrowserRenderNode]) -> Option<BrowserRenderNode> {
        nodes.iter().find_map(|node| {
            (node.role == "control")
                .then(|| node.clone())
                .or_else(|| control(&node.children))
        })
    }
    let mut node = control(&render.children).unwrap();
    node.control_focused = true;
    let mut style = computed("");
    apply_control_ua_defaults(&mut style, &node);
    assert_eq!(style.border_width, edges_all(2.0));
    node.role = "paragraph".into();
    let mut untouched = computed("");
    apply_control_ua_defaults(&mut untouched, &node);
    assert_eq!(untouched, computed(""));
    // Fallback text for an element with no rendered children.
    let layout = render_with(
        "<div id=f style='display:flex'></div><div id=g style='display:grid'></div>\
             <div id=h style='width:10px;box-sizing:border-box;padding:2px'></div>",
        "",
    );
    assert_eq!(
        find_by_id(&layout, "f").unwrap().width,
        Some(SizeValue::Fill)
    );
    assert_eq!(
        find_by_id(&layout, "g").unwrap().width,
        Some(SizeValue::Fill)
    );
    assert_eq!(
        find_by_id(&layout, "h").unwrap().width,
        Some(SizeValue::Fixed(10.0))
    );
}

/// A `style` attribute usually ends with a semicolon; the declarations
/// must apply all the same.
#[test]
fn a_style_attribute_may_end_with_semicolons() {
    for style in ["color: red", "color: red;", "color: red; ;\n"] {
        let layout = render_with(&format!("<p style='{style}'>t</p>"), "");
        assert_eq!(
            first_text(&layout).unwrap().color,
            rgb(255, 0, 0),
            "{style:?}"
        );
    }
}

/// CSS Cascade: a shorthand and a longhand compete by importance,
/// specificity and order, whatever their names.
#[test]
fn shorthands_and_longhands_apply_in_cascade_order() {
    table!(|s: &HtmlComputedStyle| s.flex_item.grow;
        "flex-grow: 4; flex: initial" => 0.0,
        "flex: initial; flex-grow: 4" => 4.0,
        "flex-grow: 4 !important; flex: initial" => 4.0,
    );
    table!(|s: &HtmlComputedStyle| s.positioned.overflow_x;
        "overflow-x: scroll; overflow: hidden" => Overflow::Hidden,
    );
    table!(|s: &HtmlComputedStyle| s.flex_container.row_gap;
        "row-gap: 9px; gap: 1px" => 1.0,
    );
}

/// CSS Lists `counters()`: the separator string is used verbatim, so a
/// closing parenthesis in it survives.
#[test]
fn a_counters_separator_keeps_its_parenthesis() {
    let value = ["counters(item, \".)\")".to_string()];
    assert_eq!(
        parse_generated_content(&value),
        Some(vec![ContentPart::Counters {
            name: "item".into(),
            separator: ".)".into(),
            style: CounterStyle::Decimal,
        }])
    );
}

/// CSS Backgrounds 3 `background-position`: a lone vertical keyword leaves
/// the horizontal position centred, and keyword pairs may be reversed.
#[test]
fn background_position_keywords_name_their_own_axis() {
    for (value, x, y) in [
        ("top", 0.5, 0.0),
        ("bottom", 0.5, 1.0),
        ("top right", 1.0, 0.0),
        ("center left", 0.0, 0.5),
        ("left", 0.0, 0.5),
    ] {
        let layer = backgrounds(&format!(
            "background-image: url(a); background-position: {value}"
        ))
        .layers
        .remove(0);
        assert_eq!(
            (layer.position_x, layer.position_y),
            (LengthPercent::percent(x), LengthPercent::percent(y)),
            "{value}"
        );
    }
}

/// CSS Fonts: `normal` is weight 400 and the upright style, and undoes the
/// bold or italic an element inherited or got from the UA sheet.
#[test]
fn normal_resets_weight_and_style() {
    let layout = render_with(
        "<h1 style='font-weight: normal'>h</h1><em style='font-style: normal'>e</em>",
        "",
    );
    let fonts: Vec<_> = {
        fn walk(node: &LayoutNode, out: &mut Vec<(u16, bool)>) {
            if let Some(Content::Text(text)) = &node.content {
                out.push((text.font.weight, text.font.italic));
            }
            node.children.iter().for_each(|child| walk(child, out));
        }
        let mut out = Vec::new();
        walk(&layout, &mut out);
        out
    };
    assert_eq!(fonts, [(400, false), (400, false)]);
}

#[test]
fn a_lone_flex_basis_grows_and_shrinks() {
    table!(|s: &HtmlComputedStyle| {
            let item = &s.flex_item;
            (item.grow, item.shrink, item.basis)
        };
        "flex: 30px" => (1.0, 1.0, FlexBasis::Points(30.0)),
        "flex: 25%" => (1.0, 1.0, FlexBasis::Percent(0.25)),
        "flex: content" => (1.0, 1.0, FlexBasis::Content),
        "flex: wide" => (0.0, 1.0, FlexBasis::Auto),
    );
}

/// HTML `inert`: nothing in the subtree can be focused or reached by access
/// key, image-map areas included; a modal dialog inside it can.
#[test]
fn an_inert_subtree_is_out_of_the_focus_order() {
    let layout = render_with(
        "<div inert><a id=a href=x accesskey=a>x</a>\
             <img src=i usemap='#m'><map name=m><area href=y accesskey=m></map>\
             <dialog open aria-modal='true'><a id=d href=z>z</a></dialog></div>\
             <a id=b href=w accesskey=b>w</a>",
        "",
    );
    let html = |id| html_map(find_by_id(&layout, id).unwrap());
    assert!(!html("a").contains_key("focusOrder"));
    assert!(!html("a").contains_key("accessOrder"));
    assert_eq!(html("d")["focusOrder"], ExtValue::Int(0));
    assert_eq!(html("b")["focusOrder"], ExtValue::Int(1));
    assert_eq!(html("b")["accessOrder"], ExtValue::Int(0));
    fn areas(node: &LayoutNode) -> Option<String> {
        node.ext
            .get("imageMap")
            .map(|map| format!("{map:?}"))
            .or_else(|| node.children.iter().find_map(areas))
    }
    let areas = areas(&layout).unwrap();
    assert!(!areas.contains("focusOrder") && !areas.contains("accessOrder"));
}

/// A shadow with no colour is `currentColor`: the element's own computed
/// `color`, whether `color` is declared before the shadow or after it.
#[test]
fn a_colourless_shadow_takes_the_computed_color_in_either_order() {
    fn colors(style: &HtmlComputedStyle) -> Vec<(u8, u8, u8)> {
        style
            .text_shadow
            .iter()
            .chain(&style.box_shadow)
            .chain(&style.effects.filters)
            .map(|effect| match effect {
                EffectFilter::DropShadow { color, .. } => (color.r, color.g, color.b),
                other => panic!("{other:?}"),
            })
            .collect()
    }
    let red = vec![(255, 0, 0)];
    for shadow in [
        "text-shadow: 1px 1px",
        "box-shadow: 1px 1px",
        "filter: drop-shadow(1px 1px)",
    ] {
        for css in [
            format!("{shadow}; color: red"),
            format!("color: red; {shadow}"),
            format!("--c: red; {shadow}; color: var(--c)"),
        ] {
            assert_eq!(colors(&computed(&css)), red, "{css}");
        }
        // A `color` that cannot be read leaves the inherited one.
        for css in [
            format!("{shadow}; color: nonsense"),
            format!("{shadow}; color: var(--missing)"),
        ] {
            assert_eq!(colors(&computed(&css)), [(0, 0, 0)], "{css}");
        }
    }
}

/// `inert` still covers a subtree where no box of its own is kept: past
/// [`MAX_TREE_DEPTH`], and on the summary made up for a `<details>` without one.
#[test]
fn inert_reaches_flattened_subtrees_and_the_made_up_summary() {
    let focus_orders = |html: String| {
        let render = parse_browser_render_tree(&html).unwrap();
        let layout = html_render_tree_to_layout(&render, &mosaic_html_theme());
        let mut pending = vec![&layout];
        let mut orders = 0;
        while let Some(node) = pending.pop() {
            if let Some(ExtValue::Map(values)) = node.ext.get("html") {
                orders += usize::from(values.contains_key("focusOrder"));
            }
            pending.extend(&node.children);
        }
        orders
    };
    assert_eq!(focus_orders("<details><p>x</p></details>".into()), 1);
    assert_eq!(focus_orders("<details inert><p>x</p></details>".into()), 0);

    let deep = |attribute: &str| {
        let wraps = MAX_TREE_DEPTH + 4;
        format!(
            "{}<div {attribute}><p><a href='u'>x</a></p></div>{}<a href='v'>y</a>",
            "<div>".repeat(wraps),
            "</div>".repeat(wraps),
        )
    };
    assert_eq!(focus_orders(deep("")), 2);
    // The link after the subtree is reachable again.
    assert_eq!(focus_orders(deep("inert")), 1);
}
