//! Cost that grows with the page, measured in counted steps rather than time.

use super::super::*;
use coding_adventures_html_parser::parse_browser_render_tree;

fn convert(html: &str, css: &str, budget: u64) -> (LayoutNode, ConversionStats) {
    let context = HtmlStyleContext::with_author_stylesheets(mosaic_html_theme(), [css]).unwrap();
    let tree = parse_browser_render_tree(html).unwrap();
    convert_tree(&tree, &context, &never_visited, budget)
}

fn texts(node: &LayoutNode, into: &mut Vec<String>) {
    if let Some(Content::Text(text)) = &node.content {
        into.push(text.value.clone());
    }
    for child in &node.children {
        texts(child, into);
    }
}

#[test]
fn list_numbering_is_linear_in_the_number_of_items() {
    let items = 500;
    let html = format!("<ol>{}</ol>", "<li>x".repeat(items));
    let (layout, stats) = convert(&html, "", limits::MAX_MATCH_WORK);
    let mut seen = Vec::new();
    texts(&layout, &mut seen);
    assert!(seen.contains(&"500.".to_string()));
    assert_eq!(stats.ordinal_steps, items as u64);
}

#[test]
fn image_maps_cost_areas_plus_images_when_no_area_is_usable() {
    let (areas, images) = (300, 300);
    let html = format!(
        "<map name=m>{}</map>{}",
        "<area>".repeat(areas),
        "<img usemap=#m src=a>".repeat(images)
    );
    let (_, stats) = convert(&html, "", limits::MAX_MATCH_WORK);
    assert_eq!(stats.area_steps, 0);
}

/// Below the depth limit the elements are listed flat, and what CSS hides
/// must stay hidden there too.
#[test]
fn hidden_elements_stay_hidden_beyond_the_depth_limit() {
    let mut node = parse_browser_render_tree(
        "<section><div class=gone><p>no</p></div><details><summary>s</summary><p>closed</p></details><p>yes</p></section>",
    )
    .unwrap()
    .children
    .remove(0);
    let wrapper = {
        let mut wrapper = node.clone();
        wrapper.children.clear();
        wrapper
    };
    for _ in 0..limits::MAX_TREE_DEPTH {
        let mut outer = wrapper.clone();
        outer.children = vec![node];
        node = outer;
    }
    let context =
        HtmlStyleContext::with_author_stylesheets(mosaic_html_theme(), [".gone{display:none;}"])
            .unwrap();
    let layout = html_render_tree_to_layout_with_style_context(
        &BrowserRenderTree {
            children: vec![node],
            diagnostics: Vec::new(),
        },
        &context,
        &never_visited,
    );
    let mut seen = Vec::new();
    texts(&layout, &mut seen);
    // The summary is a list item, so it has a marker.
    assert_eq!(seen, ["•", "s", "yes"]);
}

fn exhausted(layout: &LayoutNode) -> bool {
    match layout.ext.get("html") {
        Some(ExtValue::Map(root)) => root.contains_key("styleBudgetExhausted"),
        other => panic!("no root metadata: {other:?}"),
    }
}

/// The budget is exactly spendable: one unit fewer than a document needs cuts
/// it short, and says so.
#[test]
fn the_match_budget_at_one_below_at_and_above_the_need() {
    let html = "<p class=a>one</p><p class=a title=t>two</p>";
    let css = "p::before{content:\"\";} .a{color:red;} [title] {color:lime;} div p{color:blue;}";
    let (complete, stats) = convert(html, css, limits::MAX_MATCH_WORK);
    let need = stats.match_work;
    assert!(need > 0 && !exhausted(&complete));
    for (budget, short) in [(need - 1, true), (need, false), (need + 1, false)] {
        let (layout, stats) = convert(html, css, budget);
        assert_eq!(exhausted(&layout), short, "{budget}");
        assert!(stats.match_work <= budget);
        assert_eq!(layout == complete, !short, "{budget}");
    }
}

/// Once the budget is gone no later rule is applied anywhere, even one that
/// would have been cheap enough, and the result is the same every time.
#[test]
fn exhaustion_is_final_and_deterministic() {
    let html = "<p>one</p><p>two</p><p style='color:blue'>three</p>";
    let css = "p{color:red;}";
    let (_, stats) = convert(html, css, limits::MAX_MATCH_WORK);
    for budget in 0..stats.match_work {
        let (layout, _) = convert(html, css, budget);
        assert!(exhausted(&layout), "{budget}");
        assert_eq!(layout, convert(html, css, budget).0);
        let mut reds = Vec::new();
        colors(&layout, &mut reds);
        // Red text is always a prefix of the document; inline styles remain.
        assert!(!reds.windows(2).any(|pair| !pair[0] && pair[1]), "{reds:?}");
    }
}

fn colors(node: &LayoutNode, into: &mut Vec<bool>) {
    if let Some(Content::Text(text)) = &node.content {
        into.push(text.color == rgb(255, 0, 0));
    }
    for child in &node.children {
        colors(child, into);
    }
}

/// Long values and long class lists cost more than short ones.
#[test]
fn expensive_tests_and_declarations_cost_more() {
    let work = |html: &str, css: &str| convert(html, css, limits::MAX_MATCH_WORK).1.match_work;
    let short = work("<p>x</p>", "p{a:b;}");
    let long = "v".repeat(6400);
    assert_eq!(
        work("<p>x</p>", &format!("p{{a:\"{long}\";}}")),
        short + 100
    );
    let attribute = "[title*=q]{a:b;}";
    let small = work("<p title=v>x</p>", attribute);
    assert_eq!(
        work(&format!("<p title={long}>x</p>"), attribute),
        small + 100
    );
    let classes = "c ".repeat(640);
    assert!(
        work(&format!("<p class='{classes}'>x</p>"), ".q{a:b;}")
            >= work("<p class=c>x</p>", ".q{a:b;}") + 10
    );
    // A budget too small for the attribute value stops before reading it.
    let html = format!("<p title={long}>x</p>");
    assert!(exhausted(&convert(&html, attribute, 2).0));
}

#[test]
fn a_large_ordinary_page_is_far_inside_the_budget() {
    let html = "<div class=c1><p class=c2>t</p></div>".repeat(5_000);
    let css = (0..1_000)
        .map(|n| format!(".c{n}{{color:red;}} div .x{n}{{margin:1px;}}"))
        .collect::<String>();
    let (layout, stats) = convert(&html, &css, limits::MAX_MATCH_WORK);
    assert!(!exhausted(&layout));
    // 10,000 elements and 2,000 rules.
    assert!(stats.match_work >= 20_000_000);
    assert!(stats.match_work < limits::MAX_MATCH_WORK / 4);
}

fn map_records(layout: &LayoutNode, records: &mut usize, omitted: &mut usize) {
    if let Some(ExtValue::Map(map)) = layout.ext.get("imageMap") {
        let Some(ExtValue::List(areas)) = map.get("areas") else {
            panic!("no areas");
        };
        *records += areas.len();
        *omitted += usize::from(map.contains_key("areasOmitted"));
    }
    for child in &layout.children {
        map_records(child, records, omitted);
    }
}

#[test]
fn image_map_area_records_at_one_below_at_and_above_the_limit() {
    let limit = limits::MAX_IMAGE_MAP_AREAS;
    for total in [limit - 1, limit, limit + 1] {
        // Two images: the first takes all but one record.
        let html = format!(
            "<map name=a>{}</map><map name=b><area href=y></map><img usemap=#a src=i><img usemap=#b src=i><img usemap=#b src=i>",
            "<area href=x>".repeat(total - 2),
        );
        let (layout, stats) = convert(&html, "", limits::MAX_MATCH_WORK);
        let (mut records, mut omitted) = (0, 0);
        map_records(&layout, &mut records, &mut omitted);
        assert_eq!(records, total.min(limit), "{total}");
        assert_eq!(omitted, usize::from(total > limit), "{total}");
        assert_eq!(stats.area_steps, records as u64);
    }
}

#[test]
fn image_map_bytes_at_one_below_at_and_above_the_limit() {
    // Each record copies the href plus the image key and map name.
    let overhead = "index:0".len() + "m".len();
    for bytes in [
        limits::MAX_IMAGE_MAP_BYTES - 1,
        limits::MAX_IMAGE_MAP_BYTES,
        limits::MAX_IMAGE_MAP_BYTES + 1,
    ] {
        let mut tree = parse_browser_render_tree(
            "<map name=m><area href=x><area href=y></map><img usemap=#m src=i>",
        )
        .unwrap();
        let first = bytes / 2;
        set_hrefs(
            &mut tree.children,
            &mut [bytes - first - overhead, first - overhead],
        );
        let layout = html_render_tree_to_layout(&tree, &mosaic_html_theme());
        let (mut records, mut omitted) = (0, 0);
        map_records(&layout, &mut records, &mut omitted);
        let fits = bytes <= limits::MAX_IMAGE_MAP_BYTES;
        assert_eq!(records, if fits { 2 } else { 1 }, "{bytes}");
        assert_eq!(omitted, usize::from(!fits), "{bytes}");
    }
}

/// Give each area, last first, an `href` of the next length.
fn set_hrefs(nodes: &mut [BrowserRenderNode], lengths: &mut [usize]) {
    let mut remaining = lengths.iter();
    let mut stack = nodes.iter_mut().collect::<Vec<_>>();
    while let Some(node) = stack.pop() {
        if node.role == "image_map_area" {
            node.href = Some("h".repeat(*remaining.next().unwrap()));
            node.resolved_href = None;
            node.alt = None;
            node.target = None;
            node.effective_target = None;
            node.image_map_shape = None;
            node.image_map_coords = None;
        }
        stack.extend(node.children.iter_mut());
    }
}

#[test]
fn custom_property_bytes_at_one_below_at_and_above_the_limit() {
    let limit = limits::MAX_CUSTOM_PROPERTY_BYTES;
    for bytes in [limit - 1, limit, limit + 1] {
        // A property costs its name, and each token's length plus one.
        let value = "v".repeat(bytes - "--a".len() - 3);
        let mut properties = HashMap::new();
        set_custom_properties(&mut properties, vec![("--a".into(), vec![value])]);
        // `value` is one token of `bytes - 6`, so the total is `bytes - 2`.
        let mut padded = properties.clone();
        set_custom_properties(&mut padded, vec![("--".into(), Vec::new())]);
        assert_eq!(padded.contains_key("--"), bytes - 2 + 2 <= limit, "{bytes}");
    }
    // Replacing a property frees its old size, and one that does not fit is
    // unset.
    let big = vec!["v".repeat(limit - 10)];
    let mut properties = HashMap::new();
    set_custom_properties(&mut properties, vec![("--a".into(), big.clone())]);
    set_custom_properties(&mut properties, vec![("--a".into(), big)]);
    assert_eq!(properties.len(), 1);
    set_custom_properties(
        &mut properties,
        vec![("--a".into(), vec!["v".repeat(limit)])],
    );
    assert!(properties.is_empty());
}

#[test]
fn var_expansion_bytes_at_one_below_at_and_above_the_limit() {
    let limit = limits::MAX_VAR_EXPANSION_BYTES;
    for bytes in [limit - 1, limit, limit + 1] {
        let properties = HashMap::from([("--a".to_string(), vec!["v".repeat(bytes)])]);
        let value = ["var(", "--a", ")"].map(String::from);
        let resolved = values::resolve_css_value(&value, &properties);
        assert_eq!(resolved.is_some(), bytes <= limit, "{bytes}");
        // Text written directly is bounded by the stylesheet instead.
        assert!(values::resolve_css_value(&["v".repeat(bytes)], &properties).is_some());
    }
}

/// The control for the budget attack: the same input completes when the
/// budget is raised, so the stop is the budget's doing.
#[test]
fn cwe_407_control_a_larger_budget_completes_the_same_input() {
    let css = format!("{}p{{color:red;}}", "i{b:c;}".repeat(2_000));
    let html = "<p>x</p>".repeat(1_000);
    let (_, stats) = convert(&html, &css, 1 << 40);
    let need = stats.match_work;
    assert!(exhausted(&convert(&html, &css, need / 2).0));
    assert!(!exhausted(&convert(&html, &css, need).0));
}
