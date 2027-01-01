use super::*;
use coding_adventures_html_parser::parse_browser_render_tree;
use html_to_layout::mosaic_html_theme;
use layout_ir::{Color, FontSpec, MeasureResult};
use paint_instructions::PixelContainer;
use text_interfaces::{
    Direction, FontQuery, FontResolutionError, Glyph, ShapeOptions, ShapedRun, ShapedText,
    ShapingError,
};

struct PendingImageResolver;

impl HtmlImageResolver for PendingImageResolver {
    fn resolve(&self, _uri: &str) -> HtmlImageResource {
        HtmlImageResource::Pending
    }
}

struct MonoMeasurer;

impl TextMeasurer for MonoMeasurer {
    fn measure(&self, text: &str, font: &FontSpec, max_width: Option<f64>) -> MeasureResult {
        let char_width = font.size * 0.5;
        let full_width = text.chars().count() as f64 * char_width;
        let width_limit = max_width.unwrap_or(full_width).max(char_width);
        let line_count = (full_width / width_limit).ceil().max(1.0);
        MeasureResult {
            width: full_width.min(width_limit),
            height: line_count * font.size * font.line_height,
            baseline: font.size * 0.8,
            line_count: line_count as u32,
        }
    }
}

#[derive(Clone)]
struct FakeHandle;

struct FakeResolver;

impl FontResolver for FakeResolver {
    type Handle = FakeHandle;

    fn resolve(&self, query: &FontQuery) -> Result<Self::Handle, FontResolutionError> {
        if query.family_names.is_empty() {
            Err(FontResolutionError::EmptyQuery)
        } else {
            Ok(FakeHandle)
        }
    }
}

struct FakeMetrics;

impl FontMetrics for FakeMetrics {
    type Handle = FakeHandle;

    fn units_per_em(&self, _: &Self::Handle) -> u32 {
        1000
    }

    fn ascent(&self, _: &Self::Handle) -> i32 {
        800
    }

    fn descent(&self, _: &Self::Handle) -> i32 {
        200
    }

    fn line_gap(&self, _: &Self::Handle) -> i32 {
        0
    }

    fn x_height(&self, _: &Self::Handle) -> Option<i32> {
        Some(500)
    }

    fn cap_height(&self, _: &Self::Handle) -> Option<i32> {
        Some(700)
    }

    fn family_name(&self, _: &Self::Handle) -> String {
        "Fake".into()
    }
}

struct FakeShaper;

impl TextShaper for FakeShaper {
    type Handle = FakeHandle;

    fn shape(
        &self,
        text: &str,
        _: &Self::Handle,
        size: f32,
        options: &ShapeOptions,
    ) -> Result<ShapedText, ShapingError> {
        if options.direction != Direction::Ltr {
            return Err(ShapingError::UnsupportedDirection(options.direction));
        }
        let advance = size / 2.0;
        let glyphs: Vec<_> = text
            .char_indices()
            .map(|(cluster, character)| Glyph {
                glyph_id: character as u32,
                cluster: cluster as u32,
                x_advance: advance,
                y_advance: 0.0,
                x_offset: 0.0,
                y_offset: 0.0,
            })
            .collect();
        Ok(ShapedText::single(ShapedRun {
            x_advance_total: glyphs.len() as f32 * advance,
            glyphs,
            font_ref: "fake:mosaic".into(),
        }))
    }

    fn font_ref(&self, _: &Self::Handle) -> String {
        "fake:mosaic".into()
    }
}

#[test]
fn normalizes_invalid_viewport_dimensions() {
    let render = parse_browser_render_tree("<p>Hello</p>").unwrap();
    let output = html_render_tree_to_paint(
        &render,
        &mosaic_html_theme(),
        HtmlPaintViewport::new(f64::NAN, f64::NEG_INFINITY, 1.0),
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );

    assert_eq!(output.scene.width, 0.0);
    assert!(output.scene.height >= 0.0);
}

#[test]
fn extracts_visible_details_summary_regions() {
    let render = parse_browser_render_tree(
        "<details id='shipping'><summary>Shipping</summary><p>Hidden</p></details>\
             <details open><summary>Billing</summary><p>Shown</p></details>",
    )
    .unwrap();
    let output = html_render_tree_to_paint(
        &render,
        &mosaic_html_theme(),
        HtmlPaintViewport::new(320.0, 200.0, 1.0),
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );

    assert_eq!(output.disclosures.len(), 2);
    assert_eq!(output.disclosures[0].key, "disclosure:id:shipping");
    assert!(!output.disclosures[0].open);
    assert!(output.disclosures[1].open);
    assert!(hit_test_disclosure(
        &output.disclosures,
        output.disclosures[0].x + 1.0,
        output.disclosures[0].y + 1.0,
        0.0,
    )
    .is_some());
}

#[test]
fn canned_html_reaches_a_drawable_paint_scene() {
    let render = parse_browser_render_tree(
            "<base href='https://example.test/assets/' target='reports'><h1>Mosaic lives</h1>\
             <p>The browser pipeline is <a href='../status' rel='noopener' download='status.html'>connected</a>.</p>\
             <img src='logo.gif' width='32' height='24'>",
        )
        .unwrap();
    let theme = mosaic_html_theme();
    let output = html_render_tree_to_paint(
        &render,
        &theme,
        HtmlPaintViewport::new(240.0, 40.0, 1.0),
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );

    assert_eq!(output.scene.width, 240.0);
    assert!(output.scene.height >= output.positioned.height);
    assert!(output.scene.height > 40.0);
    assert_eq!(output.scene.background, "rgb(192, 192, 192)");

    let glyph_runs: Vec<_> = output
        .scene
        .instructions
        .iter()
        .filter_map(|instruction| match instruction {
            PaintInstruction::GlyphRun(run) => Some(run),
            _ => None,
        })
        .collect();
    assert!(!glyph_runs.is_empty());
    assert!(glyph_runs
        .iter()
        .any(|run| run.fill == Some(color_css(theme.link_color))));
    assert!(output.scene.instructions.iter().any(|instruction| matches!(
        instruction,
        PaintInstruction::Image(image)
            if image.src == ImageSrc::Uri("https://example.test/assets/logo.gif".into())
                && image.width == 32.0
                && image.height == 24.0
    )));
    let link = find_positioned_by_html_role(&output.positioned, "link").unwrap();
    assert_eq!(
        positioned_html_string(link, "href"),
        Some("https://example.test/status")
    );
    assert_eq!(output.links.len(), 1);
    assert_eq!(output.links[0].url, "https://example.test/status");
    assert_eq!(output.links[0].effective_target.as_deref(), Some("reports"));
    assert_eq!(output.links[0].download.as_deref(), Some("status.html"));
    assert!(output.links[0].rel_noopener);
    assert_eq!(
        hit_test_link(
            &output.links,
            output.links[0].x + output.links[0].width / 2.0,
            output.links[0].y + output.links[0].height / 2.0,
            0.0,
        ),
        Some(&output.links[0])
    );
    assert!(positioned_texts(&output.positioned).contains(&"connected"));
}

#[test]
fn visited_link_state_reaches_glyphs_and_underlines() {
    let render = parse_browser_render_tree(
        "<base href='https://example.test/'><p>\
             <a href='seen'>seen link</a> <a href='new'>new link</a></p>",
    )
    .unwrap();
    let theme = mosaic_html_theme();
    let output = html_render_tree_to_paint_with_link_state(
        &render,
        &theme,
        &|url| url == "https://example.test/seen",
        HtmlPaintViewport::new(240.0, 40.0, 1.0),
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );
    let visited = color_css(theme.visited_link_color);
    let unvisited = color_css(theme.link_color);

    assert!(output.scene.instructions.iter().any(|instruction| matches!(
        instruction,
        PaintInstruction::GlyphRun(run) if run.fill.as_deref() == Some(visited.as_str())
    )));
    assert!(output.scene.instructions.iter().any(|instruction| matches!(
        instruction,
        PaintInstruction::GlyphRun(run) if run.fill.as_deref() == Some(unvisited.as_str())
    )));
    assert!(output.scene.instructions.iter().any(|instruction| matches!(
        instruction,
        PaintInstruction::Rect(rect)
            if rect.fill.as_deref() == Some(visited.as_str()) && rect.height > 0.0
    )));
    assert!(output.scene.instructions.iter().any(|instruction| matches!(
        instruction,
        PaintInstruction::Rect(rect)
            if rect.fill.as_deref() == Some(unvisited.as_str()) && rect.height > 0.0
    )));
}

#[test]
fn wrapped_link_exposes_one_tight_hit_region_per_line() {
    let render = parse_browser_render_tree(
        "<p><a href='https://example.test/long'>one two three four five six</a></p>",
    )
    .unwrap();
    let output = html_render_tree_to_paint(
        &render,
        &mosaic_html_theme(),
        HtmlPaintViewport::new(90.0, 40.0, 1.0),
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );

    assert!(output.links.len() >= 3, "regions: {:?}", output.links);
    assert!(output.links.windows(2).all(|pair| pair[0].y < pair[1].y));
    assert!(output
        .links
        .iter()
        .all(|region| region.width > 0.0 && region.width < 90.0));
    for region in &output.links {
        assert_eq!(region.url, "https://example.test/long");
        assert_eq!(
            hit_test_link(
                &output.links,
                region.x + region.width / 2.0,
                region.y + region.height / 2.0,
                0.0,
            ),
            Some(region)
        );
    }
}

#[test]
fn preformatted_text_preserves_spaces_and_hard_line_geometry() {
    let render = parse_browser_render_tree("<pre>one  two\n\nthree</pre>").unwrap();
    let output = html_render_tree_to_paint(
        &render,
        &mosaic_html_theme(),
        HtmlPaintViewport::new(200.0, 40.0, 1.0),
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );

    let first = find_positioned_text(&output.positioned, "one  two").unwrap();
    let second = find_positioned_text(&output.positioned, "three").unwrap();
    assert_eq!(first.x, second.x);
    assert!(second.y >= first.y + first.height * 2.0);
    assert!(positioned_texts(&output.positioned).contains(&"one  two"));
}

#[test]
fn extraction_accumulates_parent_coordinates_and_skips_empty_boxes() {
    let visible = positioned_link(5.0, 7.0, 20.0, 10.0, "https://example.test/visible");
    let empty = positioned_link(30.0, 7.0, 0.0, 10.0, "https://example.test/empty");
    let root = PositionedNode {
        x: 10.0,
        y: 20.0,
        width: 100.0,
        height: 100.0,
        id: None,
        content: None,
        children: vec![visible, empty],
        ext: Default::default(),
    };

    assert_eq!(
        extract_link_regions(&root),
        vec![LinkRegion {
            x: 15.0,
            y: 27.0,
            width: 20.0,
            height: 10.0,
            key: None,
            accessible_name: None,
            access_keys: Vec::new(),
            access_order: None,
            focus_order: None,
            tab_index: 0,
            top_layer_index: None,
            image_map_order: None,
            url: "https://example.test/visible".into(),
            target: None,
            effective_target: None,
            download: None,
            rel_opener: false,
            rel_noopener: false,
            rel_noreferrer: false,
            shape: None,
            fixed: false,
            clips: Vec::new(),
        }]
    );
}

#[test]
fn extraction_transforms_link_regions_with_their_visual_boxes() {
    let mut link = positioned_link(5.0, 7.0, 20.0, 10.0, "https://example.test/moved");
    let effects = layout_effects::EffectStyle {
        transform: layout_effects::translation(12.0, 4.0),
        transform_origin: layout_effects::TransformOrigin {
            x: layout_effects::OriginComponent::percent(0.0),
            y: layout_effects::OriginComponent::percent(0.0),
        },
        ..layout_effects::EffectStyle::default()
    };
    link.ext.insert("effects".into(), effects.to_ext());

    assert_eq!(
        extract_link_regions(&link),
        vec![LinkRegion {
            x: 17.0,
            y: 11.0,
            width: 20.0,
            height: 10.0,
            key: None,
            accessible_name: None,
            access_keys: Vec::new(),
            access_order: None,
            focus_order: None,
            tab_index: 0,
            top_layer_index: None,
            image_map_order: None,
            url: "https://example.test/moved".into(),
            target: None,
            effective_target: None,
            download: None,
            rel_opener: false,
            rel_noopener: false,
            rel_noreferrer: false,
            shape: None,
            fixed: false,
            clips: Vec::new(),
        }]
    );
}

#[test]
fn hit_testing_applies_scroll_and_uses_half_open_edges() {
    let region = LinkRegion {
        x: 10.0,
        y: 80.0,
        width: 30.0,
        height: 12.0,
        key: None,
        accessible_name: None,
        access_keys: Vec::new(),
        access_order: None,
        focus_order: None,
        tab_index: 0,
        top_layer_index: None,
        image_map_order: None,
        url: "https://example.test/next".into(),
        target: None,
        effective_target: None,
        download: None,
        rel_opener: false,
        rel_noopener: false,
        rel_noreferrer: false,
        shape: None,
        fixed: false,
        clips: Vec::new(),
    };

    assert_eq!(
        hit_test_link(std::slice::from_ref(&region), 10.0, 20.0, 60.0),
        Some(&region)
    );
    assert_eq!(
        hit_test_link(std::slice::from_ref(&region), 40.0, 20.0, 60.0),
        None
    );
    assert_eq!(
        hit_test_link(std::slice::from_ref(&region), 10.0, 32.0, 60.0),
        None
    );
    assert_eq!(
        hit_test_link(std::slice::from_ref(&region), f64::NAN, 20.0, 60.0),
        None
    );
}

#[test]
fn rounded_overflow_clip_excludes_link_corner_hits() {
    let link = positioned_link(0.0, 0.0, 100.0, 80.0, "https://example.test/rounded");
    let mut root = PositionedNode {
        x: 10.0,
        y: 20.0,
        width: 100.0,
        height: 80.0,
        id: None,
        content: None,
        children: vec![link],
        ext: Default::default(),
    };
    root.ext.insert(
        "positioned".into(),
        layout_positioned::PositionedStyle {
            overflow_x: layout_positioned::Overflow::Hidden,
            overflow_y: layout_positioned::Overflow::Hidden,
            ..Default::default()
        }
        .to_ext(),
    );
    let backgrounds = layout_backgrounds::BackgroundStyle {
        corners: [layout_backgrounds::CornerRadius {
            x: layout_backgrounds::LengthPercent::length(20.0),
            y: layout_backgrounds::LengthPercent::length(20.0),
        }; 4],
        ..Default::default()
    };
    root.ext.insert("backgrounds".into(), backgrounds.to_ext());

    let regions = extract_link_regions(&root);
    assert_eq!(regions.len(), 1);
    assert!(!regions[0].contains(10.0, 20.0));
    assert!(regions[0].contains(30.0, 40.0));
}

fn paint_cairo_fixture(render: &BrowserRenderTree, viewport: HtmlPaintViewport) -> HtmlPaintOutput {
    // Keep the fixture's deterministic layout while giving Linux Cairo
    // glyph IDs from the same font recipe its renderer will bind.
    #[cfg(target_os = "linux")]
    let (shaper, metrics, resolver) = (
        text_native_cairo::CairoTextShaper,
        text_native_cairo::CairoFontMetrics,
        text_native_cairo::CairoFontResolver,
    );
    #[cfg(not(target_os = "linux"))]
    let (shaper, metrics, resolver) = (FakeShaper, FakeMetrics, FakeResolver);
    html_render_tree_to_paint(
        render,
        &mosaic_html_theme(),
        viewport,
        &MonoMeasurer,
        &shaper,
        &metrics,
        &resolver,
    )
}

#[test]
fn canned_html_rasterizes_to_rgba_pixels_with_cairo() {
    let render = parse_browser_render_tree(
        "<h1>Mosaic</h1><p>Hello <a href='https://example.test/'>world</a>.</p>",
    )
    .unwrap();
    let output = paint_cairo_fixture(&render, HtmlPaintViewport::new(200.0, 96.0, 1.0));

    let pixels =
        paint_vm_cairo::render(&output.scene).expect("canned HTML paint scene should rasterize");
    assert_eq!(pixels.width, 200);
    assert_eq!(pixels.height, output.scene.height.ceil() as u32);
    assert_eq!(
        pixels.data.len(),
        pixels.width as usize * pixels.height as usize * 4
    );
    assert!(pixels
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel != &[192, 192, 192, 255]));
}

#[test]
fn canned_html_image_fetches_decodes_and_rasterizes_with_cairo() {
    let render = parse_browser_render_tree(
        "<base href='https://example.test/assets/'><p>Inline image:</p>\
             <img src='logo.gif' width='32' height='24'>",
    )
    .unwrap();
    let output = paint_cairo_fixture(&render, HtmlPaintViewport::new(160.0, 96.0, 1.0));

    let mut source = PixelContainer::new(2, 2);
    source.fill(255, 0, 255, 255);
    let gif = image_codec_gif::encode_gif(&source);
    let resolved = resolve_scene_image_resources(&output.scene, &|uri: &str| {
        assert_eq!(uri, "https://example.test/assets/logo.gif");
        Ok(FetchedImage::new(gif.clone(), Some("image/gif".into())))
    })
    .expect("canned image should resolve");

    let image = first_image(&resolved.instructions).expect("resolved image instruction");
    assert!(matches!(
        &image.src,
        ImageSrc::Pixels(pixels)
            if pixels.width == 2
                && pixels.height == 2
                && pixels.pixel_at(0, 0) == (255, 0, 255, 255)
    ));

    let pixels =
        paint_vm_cairo::render(&resolved).expect("resolved canned HTML image should rasterize");
    let sample_x = (image.x + image.width / 2.0).floor() as u32;
    let sample_y = (image.y + image.height / 2.0).floor() as u32;
    let (red, green, blue, alpha) = pixels.pixel_at(sample_x, sample_y);
    assert!(red > 200 && green < 50 && blue > 200 && alpha == 255);
}

#[test]
fn jpeg_resources_are_detected_from_bytes_and_decoded() {
    let mut source = PixelContainer::new(2, 2);
    source.fill(20, 100, 180, 255);
    let jpeg = image_codec_jpeg::encode_jpeg(&source);
    let scene = scene_with_uri_image("https://example.test/photo.bin");

    let resolved = resolve_scene_image_resources(&scene, &|_: &str| {
        Ok(FetchedImage::new(
            jpeg.clone(),
            Some("application/octet-stream".into()),
        ))
    })
    .expect("JPEG signature should select the JPEG decoder");

    let image = first_image(&resolved.instructions).unwrap();
    assert!(matches!(
        &image.src,
        ImageSrc::Pixels(pixels) if pixels.width == 2 && pixels.height == 2
    ));
}

#[test]
fn image_resolution_failure_leaves_the_input_scene_unchanged() {
    let scene = scene_with_uri_image("https://example.test/missing.gif");
    let original = scene.clone();

    let error =
        resolve_scene_image_resources(&scene, &|_: &str| Err("offline".to_string())).unwrap_err();

    assert_eq!(
        error,
        HtmlImageResourceError::Fetch {
            uri: "https://example.test/missing.gif".into(),
            message: "offline".into(),
        }
    );
    assert_eq!(scene, original);
}

#[test]
fn incremental_resolution_deduplicates_pending_urls_without_failures() {
    let render = parse_browser_render_tree(
        "<base href='https://example.test/assets/'>\
             <img src='logo.gif' alt='first' width='20' height='10'>\
             <img src='other.gif' alt='second' width='20' height='10'>\
             <img src='logo.gif' alt='third' width='20' height='10'>",
    )
    .unwrap();
    let output = html_render_tree_to_paint(
        &render,
        &mosaic_html_theme(),
        HtmlPaintViewport::new(100.0, 40.0, 1.0),
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );

    assert_eq!(
        scene_image_resource_uris(&output.scene),
        vec![
            "https://example.test/assets/logo.gif",
            "https://example.test/assets/other.gif"
        ]
    );
    let resolution =
        resolve_scene_image_resources_incrementally(&output.scene, &PendingImageResolver);
    assert_eq!(
        resolution.pending,
        vec![
            "https://example.test/assets/logo.gif",
            "https://example.test/assets/other.gif"
        ]
    );
    assert!(resolution.failures.is_empty());
    assert!(first_image(&resolution.scene.instructions).is_none());
}

#[test]
fn failed_html_image_rasterizes_mosaic_alt_text_fallback() {
    let render = parse_browser_render_tree(
        "<base href='https://example.test/assets/'>\
             <p>Image follows:</p><img src='missing.gif' alt='Mosaic logo' width='80' height='24'>",
    )
    .unwrap();
    let output = paint_cairo_fixture(&render, HtmlPaintViewport::new(180.0, 96.0, 1.0));

    let image = first_image(&output.scene.instructions).expect("HTML image instruction");
    assert_eq!(
        image
            .base
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.get(HTML_IMAGE_ALT_METADATA))
            .map(String::as_str),
        Some("Mosaic logo")
    );
    let fallback_x = image.x.floor() as u32;
    let fallback_y = image.y.floor() as u32;
    let fallback_width = image.width.ceil().max(1.0) as u32;
    let fallback_height = image.height.ceil().max(1.0) as u32;

    let resolution =
        resolve_scene_image_resources_with_mosaic_fallback(&output.scene, &|_: &str| {
            Err("offline".into())
        });
    assert_eq!(
        resolution.failures,
        vec![HtmlImageResourceError::Fetch {
            uri: "https://example.test/assets/missing.gif".into(),
            message: "offline".into(),
        }]
    );
    assert!(!contains_uri_image(&resolution.scene.instructions));
    assert!(contains_text(&resolution.scene.instructions, "Mosaic logo"));

    let pixels =
        paint_vm_cairo::render(&resolution.scene).expect("broken-image fallback should rasterize");
    let contains_dark_fallback_pixel = (fallback_y
        ..fallback_y
            .saturating_add(fallback_height)
            .min(pixels.height))
        .any(|y| {
            (fallback_x..fallback_x.saturating_add(fallback_width).min(pixels.width)).any(|x| {
                let (red, green, blue, alpha) = pixels.pixel_at(x, y);
                red < 192 && green < 192 && blue < 192 && alpha == 255
            })
        });
    assert!(contains_dark_fallback_pixel);
}

fn color_css(color: Color) -> String {
    format!("rgb({}, {}, {})", color.r, color.g, color.b)
}

fn positioned_texts(node: &PositionedNode) -> Vec<&str> {
    let mut texts = Vec::new();
    if let Some(Content::Text(text)) = &node.content {
        texts.push(text.value.as_str());
    }
    for child in &node.children {
        texts.extend(positioned_texts(child));
    }
    texts
}

fn find_positioned_text<'a>(node: &'a PositionedNode, value: &str) -> Option<&'a PositionedNode> {
    if matches!(&node.content, Some(Content::Text(text)) if text.value == value) {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_positioned_text(child, value))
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
    super::positioned_html_string(node, key)
}

#[test]
fn form_controls_emit_clipped_hit_regions_and_ignore_disabled_activation() {
    let render = parse_browser_render_tree(
        "<div style='overflow:hidden;width:260px'>\
             <input id='query' value='hello'><button disabled>Save</button></div>",
    )
    .unwrap();
    let output = html_render_tree_to_paint(
        &render,
        &mosaic_html_theme(),
        HtmlPaintViewport::new(300.0, 120.0, 1.0),
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );

    assert_eq!(output.controls.len(), 2);
    assert_eq!(output.controls[0].key, "control:0:id:query");
    assert!(!output.controls[0].disabled);
    assert!(output.controls[1].disabled);
    let first = &output.controls[0];
    assert_eq!(
        hit_test_control(&output.controls, first.x + 1.0, first.y + 1.0, 0.0)
            .map(|region| region.key.as_str()),
        Some("control:0:id:query")
    );
}

#[test]
fn top_layer_surfaces_emit_transformed_hit_regions() {
    let render = parse_browser_render_tree(
            "<dialog id='confirm' open aria-modal='true' style='transform:translate(8px, 6px)'>Confirm</dialog>\
             <div id='menu' popover='manual'>Menu</div>",
        )
        .unwrap();
    let output = html_render_tree_to_paint(
        &render,
        &mosaic_html_theme(),
        HtmlPaintViewport::new(320.0, 180.0, 1.0),
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );

    assert_eq!(output.top_layers.len(), 1);
    let dialog = &output.top_layers[0];
    assert_eq!(dialog.key, "top-layer:id:confirm");
    assert_eq!(dialog.kind, "dialog");
    assert!(dialog.modal && dialog.fixed);
    assert_eq!(
        hit_test_top_layer(&output.top_layers, dialog.x + 1.0, dialog.y + 1.0, 0.0)
            .map(|region| region.key.as_str()),
        Some("top-layer:id:confirm")
    );
}

#[test]
fn explicit_and_implicit_labels_share_control_hit_regions() {
    let render = parse_browser_render_tree(
        "<label for='query'>Search</label><input id='query' value='hello'>\
             <label>Accept<input id='accept' type='checkbox'></label>\
             <label for='missing'>Missing</label>",
    )
    .unwrap();
    let output = html_render_tree_to_paint(
        &render,
        &mosaic_html_theme(),
        HtmlPaintViewport::new(420.0, 160.0, 1.0),
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );

    let labels = output
        .controls
        .iter()
        .filter(|region| region.label_activation)
        .collect::<Vec<_>>();
    assert_eq!(labels.len(), 2);
    assert_eq!(labels[0].key, "control:0:id:query");
    assert_eq!(labels[1].key, "control:1:id:accept");
    for label in labels {
        assert!(label.width > 0.0 && label.height > 0.0);
        assert_eq!(
            hit_test_control(&output.controls, label.x + 1.0, label.y + 1.0, 0.0,)
                .map(|region| (region.key.as_str(), region.label_activation)),
            Some((label.key.as_str(), true))
        );
    }
    let direct_checkbox = output
        .controls
        .iter()
        .find(|region| region.key == "control:1:id:accept" && !region.label_activation)
        .unwrap();
    assert_eq!(
        hit_test_control(
            &output.controls,
            direct_checkbox.x + direct_checkbox.width / 2.0,
            direct_checkbox.y + direct_checkbox.height / 2.0,
            0.0,
        )
        .map(|region| region.label_activation),
        Some(false),
        "a nested control remains topmost inside its wrapping label"
    );
}

fn positioned_link(x: f64, y: f64, width: f64, height: f64, url: &str) -> PositionedNode {
    PositionedNode {
        x,
        y,
        width,
        height,
        id: None,
        content: None,
        children: Vec::new(),
        ext: std::collections::HashMap::from([(
            "html".into(),
            ExtValue::Map(std::collections::HashMap::from([
                ("role".into(), ExtValue::Str("link".into())),
                ("href".into(), ExtValue::Str(url.into())),
            ])),
        )]),
    }
}

fn scene_with_uri_image(uri: &str) -> PaintScene {
    let mut scene = PaintScene::new(8.0, 8.0);
    scene.instructions.push(PaintInstruction::Image(PaintImage {
        base: PaintBase::default(),
        x: 0.0,
        y: 0.0,
        width: 8.0,
        height: 8.0,
        src: ImageSrc::Uri(uri.into()),
        opacity: None,
    }));
    scene
}

fn first_image(instructions: &[PaintInstruction]) -> Option<&PaintImage> {
    for instruction in instructions {
        match instruction {
            PaintInstruction::Image(image) => return Some(image),
            PaintInstruction::Group(group) => {
                if let Some(image) = first_image(&group.children) {
                    return Some(image);
                }
            }
            PaintInstruction::Layer(layer) => {
                if let Some(image) = first_image(&layer.children) {
                    return Some(image);
                }
            }
            PaintInstruction::Clip(clip) => {
                if let Some(image) = first_image(&clip.children) {
                    return Some(image);
                }
            }
            _ => {}
        }
    }
    None
}

fn contains_uri_image(instructions: &[PaintInstruction]) -> bool {
    instructions.iter().any(|instruction| match instruction {
        PaintInstruction::Image(image) => matches!(image.src, ImageSrc::Uri(_)),
        PaintInstruction::Group(group) => contains_uri_image(&group.children),
        PaintInstruction::Layer(layer) => contains_uri_image(&layer.children),
        PaintInstruction::Clip(clip) => contains_uri_image(&clip.children),
        _ => false,
    })
}

fn contains_text(instructions: &[PaintInstruction], expected: &str) -> bool {
    instructions.iter().any(|instruction| match instruction {
        PaintInstruction::Text(text) => text.text == expected,
        PaintInstruction::Group(group) => contains_text(&group.children, expected),
        PaintInstruction::Layer(layer) => contains_text(&layer.children, expected),
        PaintInstruction::Clip(clip) => contains_text(&clip.children, expected),
        _ => false,
    })
}

#[test]
fn image_map_shapes_scale_transform_and_keep_first_match_precedence() {
    let render = parse_browser_render_tree(
            "<img src='plan.gif' width='200' height='100' usemap='#zones' \
             style='width:400px;height:200px;transform:translate(10px, 5px)'>\
             <map name='zones'>\
               <area id='circle' shape='circle' coords='50,50,25' href='circle.html' alt='Circle'>\
               <area id='overlap' shape='rect' coords='0,0,100,100' href='rect.html' alt='Rectangle'>\
               <area id='triangle' shape='poly' coords='120,10,190,50,120,90' href='poly.html' alt='Triangle'>\
               <area id='fallback' shape='default' href='fallback.html' alt='Fallback'>\
             </map>",
        )
        .unwrap();
    let output = html_render_tree_to_paint(
        &render,
        &mosaic_html_theme(),
        HtmlPaintViewport::new(500.0, 260.0, 1.0),
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );
    let circle = output
        .links
        .iter()
        .find(|link| link.key.as_deref() == Some("image-map:index:0:map:zones:id:circle"))
        .unwrap();
    assert_eq!(circle.focus_order, Some(0));
    assert_eq!(circle.tab_index, 0);
    assert_eq!(circle.accessible_name.as_deref(), Some("Circle"));
    assert!(circle.contains(
        circle.x + circle.width / 2.0,
        circle.y + circle.height / 2.0
    ));
    assert!(!circle.contains(circle.x, circle.y));

    let hit = hit_test_link(
        &output.links,
        circle.x + circle.width / 2.0,
        circle.y + circle.height / 2.0,
        0.0,
    )
    .unwrap();
    assert_eq!(hit.url, "circle.html", "the first overlapping area wins");
    let triangle = output
        .links
        .iter()
        .find(|link| link.key.as_deref() == Some("image-map:index:0:map:zones:id:triangle"))
        .unwrap();
    assert!(triangle.contains(
        triangle.x + triangle.width / 2.0,
        triangle.y + triangle.height / 2.0
    ));
    assert!(!triangle.contains(triangle.x, triangle.y));
    let fallback = output
        .links
        .iter()
        .find(|link| link.key.as_deref() == Some("image-map:index:0:map:zones:id:fallback"))
        .unwrap();
    let fallback_hit = hit_test_link(
        &output.links,
        fallback.x + fallback.width * 0.55,
        fallback.y + fallback.height * 0.5,
        0.0,
    )
    .unwrap();
    assert_eq!(fallback_hit.url, "fallback.html");
}

#[test]
fn generic_focus_regions_keep_authored_semantics_and_transformed_geometry() {
    let render = parse_browser_render_tree(
        "<div id='action' role='button' tabindex='2' aria-label='Run report' \
             style='width:80px;height:30px;transform:translate(12px, 7px)'>Run</div>\
             <section id='editor' contenteditable aria-label='Notes'>Draft</section>\
             <a id='anchor' tabindex='0'>Anchor target</a>\
             <div id='skipped' tabindex='-1'>Skip</div>",
    )
    .unwrap();
    let output = html_render_tree_to_paint(
        &render,
        &mosaic_html_theme(),
        HtmlPaintViewport::new(300.0, 180.0, 1.0),
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );
    assert_eq!(output.focus_regions.len(), 3);
    let action = output
        .focus_regions
        .iter()
        .find(|region| region.key == "focus:id:action")
        .unwrap();
    assert_eq!(action.role, "button");
    assert_eq!(action.accessible_name.as_deref(), Some("Run report"));
    assert_eq!(action.tab_index, 2);
    assert!(action.x >= 12.0);
    let editor = output
        .focus_regions
        .iter()
        .find(|region| region.key == "focus:id:editor")
        .unwrap();
    assert_eq!(editor.role, "textbox");
    assert_eq!(editor.accessible_name.as_deref(), Some("Notes"));
    assert!(output
        .focus_regions
        .iter()
        .any(|region| region.key == "focus:id:anchor"));
    assert!(!output
        .focus_regions
        .iter()
        .any(|region| region.key == "focus:id:skipped"));
}

// ---------------------------------------------------------------------
// Hit geometry
//
// A CSS border box is half open: the left and top edges belong to it, the
// right and bottom edges belong to whatever is next to it. Every region
// type follows the same rule, so one table of probes serves all five.
//
//        x=10          x=30
//   y=20  +-------------+      (10, 20) inside
//         |             |      (30, 20) outside: right edge
//   y=40  +-------------+      (10, 40) outside: bottom edge
// ---------------------------------------------------------------------

const PROBES: &[(f64, f64, bool)] = &[
    (10.0, 20.0, true),
    (29.9, 39.9, true),
    (9.9, 25.0, false),
    (30.0, 25.0, false),
    (15.0, 19.9, false),
    (15.0, 40.0, false),
    (f64::NAN, 25.0, false),
    (15.0, f64::INFINITY, false),
];

/// A clip that keeps only the left half of the probe box.
fn left_half_clip() -> LinkClip {
    LinkClip {
        x: 10.0,
        y: 20.0,
        width: 10.0,
        height: 20.0,
        corners: [(0.0, 0.0); 4],
        inverse_transform: IDENTITY,
    }
}

fn link_at(fixed: bool, clips: Vec<LinkClip>) -> LinkRegion {
    let mut region = extract_link_regions(&positioned_link(
        10.0,
        20.0,
        20.0,
        20.0,
        "https://example.test/",
    ))
    .remove(0);
    region.fixed = fixed;
    region.clips = clips;
    region
}

fn control_at(fixed: bool, clips: Vec<LinkClip>) -> ControlRegion {
    ControlRegion {
        x: 10.0,
        y: 20.0,
        width: 20.0,
        height: 20.0,
        key: "c".into(),
        accessible_name: None,
        access_keys: Vec::new(),
        access_order: None,
        focus_order: None,
        tab_index: 0,
        top_layer_index: None,
        kind: ControlKind::Checkbox,
        disabled: false,
        label_activation: false,
        fixed,
        clips,
    }
}

fn disclosure_at(fixed: bool, clips: Vec<LinkClip>) -> DisclosureRegion {
    DisclosureRegion {
        x: 10.0,
        y: 20.0,
        width: 20.0,
        height: 20.0,
        key: "d".into(),
        access_keys: Vec::new(),
        access_order: None,
        focus_order: None,
        tab_index: 0,
        top_layer_index: None,
        disclosure_index: 0,
        open: false,
        fixed,
        clips,
    }
}

fn top_layer_at(fixed: bool, clips: Vec<LinkClip>) -> TopLayerRegion {
    TopLayerRegion {
        x: 10.0,
        y: 20.0,
        width: 20.0,
        height: 20.0,
        key: "t".into(),
        top_layer_index: 0,
        kind: "dialog".into(),
        modal: true,
        fixed,
        clips,
    }
}

fn focus_at(clips: Vec<LinkClip>) -> FocusRegion {
    FocusRegion {
        x: 10.0,
        y: 20.0,
        width: 20.0,
        height: 20.0,
        key: "f".into(),
        role: "button".into(),
        accessible_name: None,
        access_keys: Vec::new(),
        access_order: None,
        activation_target: None,
        activation_command: None,
        editing_mode: None,
        editing_host: false,
        focus_order: None,
        tab_index: 0,
        top_layer_index: None,
        fixed: false,
        clips,
    }
}

#[test]
fn every_region_type_is_half_open_and_honours_its_ancestor_clips() {
    for &(x, y, inside) in PROBES {
        assert_eq!(link_at(false, vec![]).contains(x, y), inside, "{x},{y}");
        assert_eq!(control_at(false, vec![]).contains(x, y), inside, "{x},{y}");
        assert_eq!(disclosure_at(false, vec![]).contains(x, y), inside);
        assert_eq!(top_layer_at(false, vec![]).contains(x, y), inside);
        assert_eq!(focus_at(vec![]).contains(x, y), inside, "{x},{y}");
    }
    // Inside the box but outside the clipping ancestor: not hit-testable,
    // because overflow clipping removes it from hit testing as well.
    let clips = || vec![left_half_clip()];
    for (x, inside) in [(15.0, true), (25.0, false)] {
        assert_eq!(link_at(false, clips()).contains(x, 25.0), inside);
        assert_eq!(control_at(false, clips()).contains(x, 25.0), inside);
        assert_eq!(disclosure_at(false, clips()).contains(x, 25.0), inside);
        assert_eq!(top_layer_at(false, clips()).contains(x, 25.0), inside);
        assert_eq!(focus_at(clips()).contains(x, 25.0), inside);
    }
}

/// `position: fixed` boxes are placed against the viewport, so document
/// scroll must not move their hit area; everything else scrolls.
#[test]
fn hit_testing_scrolls_document_boxes_and_pins_fixed_ones() {
    for fixed in [false, true] {
        // With 100px of scroll, a viewport point at y=25 is document y=125.
        let found = |viewport_y: f64| {
            [
                hit_test_link(&[link_at(fixed, vec![])], 15.0, viewport_y, 100.0).is_some(),
                hit_test_control(&[control_at(fixed, vec![])], 15.0, viewport_y, 100.0).is_some(),
                hit_test_disclosure(&[disclosure_at(fixed, vec![])], 15.0, viewport_y, 100.0)
                    .is_some(),
                hit_test_top_layer(&[top_layer_at(fixed, vec![])], 15.0, viewport_y, 100.0)
                    .is_some(),
            ]
        };
        assert_eq!(found(25.0), [fixed; 4]);
        assert_eq!(found(-75.0), [!fixed; 4]);
    }
    // A nonsensical scroll offset counts as no scroll at all.
    assert!(hit_test_link(&[link_at(false, vec![])], 15.0, 25.0, f64::NAN).is_some());
}

/// The point-in-shape tests behind HTML's circle and polygon areas,
/// including the inputs that describe no area at all.
#[test]
fn empty_shapes_and_empty_radii_contain_nothing() {
    let line = LinkRegionShape::Polygon {
        points: vec![(0.0, 0.0), (10.0, 10.0)],
        inverse_transform: IDENTITY,
    };
    assert!(!line.contains(5.0, 5.0));
    for (radius_x, radius_y) in [(0.0, 4.0), (4.0, 0.0)] {
        let flat = LinkRegionShape::Ellipse {
            center_x: 0.0,
            center_y: 0.0,
            radius_x,
            radius_y,
            inverse_transform: IDENTITY,
        };
        assert!(!flat.contains(0.0, 0.0));
    }
    assert_eq!(point_bounds(&[]), None);
}

/// CSS Backgrounds 3 section 5.3: content is clipped to the curved inner
/// border, so a corner with both radii positive cuts its tip off, while a
/// corner with either radius zero is square.
#[test]
fn rounded_clips_cut_only_corners_with_two_positive_radii() {
    let tips = [(0.5, 0.5), (99.5, 0.5), (99.5, 99.5), (0.5, 99.5)];
    let hit = |corner: usize, radii: (f64, f64), tip: (f64, f64)| {
        let mut corners = [(0.0, 0.0); 4];
        corners[corner] = radii;
        rounded_rect_contains(tip.0, tip.1, 0.0, 0.0, 100.0, 100.0, corners)
    };
    for (corner, tip) in tips.into_iter().enumerate() {
        assert!(!hit(corner, (20.0, 20.0), tip), "corner {corner}");
        assert!(hit(corner, (0.0, 0.0), tip));
    }
    // A zero radius on one axis leaves the corner square. The test point
    // must lie inside the corner's test quadrant, which needs a radius on
    // the other axis only, so these probe the guard on each axis.
    assert!(hit(0, (20.0, 0.0), (0.5, 0.5)));
    assert!(hit(0, (0.0, 20.0), (0.5, 0.5)));
    for outside in [(-1.0, 5.0), (100.0, 5.0), (5.0, -1.0), (5.0, 100.0)] {
        assert!(!hit(0, (0.0, 0.0), outside));
    }
}

/// A singular or non-finite matrix flattens the box, so there is no inverse
/// with which to map a pointer back into it.
#[test]
fn a_matrix_that_cannot_be_undone_has_no_inverse() {
    assert_eq!(invert_transform([0.0; 6]), None);
    assert_eq!(invert_transform([f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]), None);
    assert_eq!(
        invert_transform(IDENTITY),
        Some([1.0, -0.0, -0.0, 1.0, 0.0, 0.0])
    );
}

// ---------------------------------------------------------------------
// Region extraction from hand-built geometry
//
// `extract_interactive_regions` reads only positioned boxes and their
// `html` extension, so small trees can isolate each rule.
// ---------------------------------------------------------------------

fn text(value: &str) -> ExtValue {
    ExtValue::Str(value.into())
}

fn boxed(
    (x, y, width, height): (f64, f64, f64, f64),
    html: &[(&str, ExtValue)],
    children: Vec<PositionedNode>,
) -> PositionedNode {
    let mut ext = layout_ir::Ext::new();
    ext.insert(
        "html".into(),
        ExtValue::Map(
            html.iter()
                .map(|(key, value)| (key.to_string(), value.clone()))
                .collect(),
        ),
    );
    PositionedNode {
        x,
        y,
        width,
        height,
        id: None,
        content: None,
        children,
        ext,
    }
}

fn checkbox(key: &str, mut node: PositionedNode) -> PositionedNode {
    node.ext.insert(
        "control".into(),
        ExtValue::Map(
            [("key", key), ("kind", "checkbox")]
                .into_iter()
                .map(|(name, value)| (name.to_string(), text(value)))
                .collect(),
        ),
    );
    node
}

fn clipping(mut node: PositionedNode) -> PositionedNode {
    node.ext.insert(
        "positioned".into(),
        PositionedStyle {
            overflow_x: layout_positioned::Overflow::Hidden,
            overflow_y: layout_positioned::Overflow::Hidden,
            ..PositionedStyle::default()
        }
        .to_ext(),
    );
    node
}

/// Something scrolled or positioned wholly outside an `overflow: hidden`
/// ancestor is not painted, so no kind of region may remain for it. A box
/// with no area is likewise not a target.
#[test]
fn clipped_away_and_empty_boxes_yield_no_region_of_any_kind() {
    let everything = |rect: (f64, f64, f64, f64)| {
        boxed(
            (0.0, 0.0, 50.0, 50.0),
            &[("disclosureKind", text("details"))],
            vec![
                boxed(
                    rect,
                    &[
                        ("disclosureKind", text("summary")),
                        ("topLayerKind", text("dialog")),
                        ("topLayerIndex", ExtValue::Int(0)),
                    ],
                    vec![],
                ),
                boxed(rect, &[("focusOrder", ExtValue::Int(0))], vec![]),
                boxed(
                    rect,
                    &[("role", text("link")), ("href", text("a.html"))],
                    vec![],
                ),
                checkbox("c", boxed(rect, &[], vec![])),
                boxed(
                    rect,
                    &[("role", text("label")), ("labelFor", text("nowhere"))],
                    vec![],
                ),
            ],
        )
    };
    // Outside the clip on each axis, and zero-sized without any clip.
    for tree in [
        clipping(everything((60.0, 0.0, 10.0, 10.0))),
        clipping(everything((0.0, 60.0, 10.0, 10.0))),
        everything((0.0, 0.0, 0.0, 10.0)),
        everything((0.0, 0.0, 10.0, 0.0)),
        everything((f64::NAN, 0.0, 10.0, 10.0)),
        everything((0.0, f64::NAN, 10.0, 10.0)),
        everything((0.0, 0.0, f64::INFINITY, 10.0)),
        everything((0.0, 0.0, 10.0, f64::INFINITY)),
    ] {
        let regions = extract_interactive_regions(&tree);
        assert!(regions.links.is_empty());
        assert!(regions.controls.is_empty());
        assert!(regions.disclosures.is_empty());
        assert!(regions.focus_regions.is_empty());
        assert!(regions.top_layers.is_empty());
    }
}

/// Keys must be stable across repaints: the authored id when there is one,
/// otherwise a document-order index from the adapter.
#[test]
fn region_keys_fall_back_from_id_to_document_order() {
    let square = (0.0, 0.0, 10.0, 10.0);
    let link = |extra: &[(&str, ExtValue)]| {
        let mut html = vec![("role", text("link")), ("href", text("a.html"))];
        html.extend_from_slice(extra);
        boxed(square, &html, vec![])
    };
    let tree = boxed(
        square,
        &[("disclosureKind", text("details"))],
        vec![
            boxed(square, &[("disclosureKind", text("summary"))], vec![]),
            boxed(
                square,
                &[
                    ("topLayerKind", text("popover")),
                    ("topLayerIndex", ExtValue::Int(3)),
                    ("id", text("")),
                ],
                vec![],
            ),
            boxed(square, &[("accessOrder", ExtValue::Int(7))], vec![]),
            link(&[("focusOrder", ExtValue::Int(2))]),
            link(&[("accessOrder", ExtValue::Int(5)), ("id", text(""))]),
            link(&[]),
            // HTML: `href=""` is a link to the current document, but the
            // adapter always resolves it, so an empty URL means no target.
            boxed(
                square,
                &[("role", text("link")), ("href", text(""))],
                vec![],
            ),
            // A control with no key cannot be addressed by the host.
            checkbox("", boxed(square, &[], vec![])),
        ],
    );
    let regions = extract_interactive_regions(&tree);
    assert_eq!(extract_disclosure_regions(&tree)[0].key, "disclosure:0");
    assert!(!regions.disclosures[0].open);
    assert_eq!(extract_top_layer_regions(&tree)[0].key, "top-layer:3");
    assert!(!regions.top_layers[0].modal);
    assert_eq!(extract_focus_regions(&tree)[0].key, "focus:7");
    let keys: Vec<_> = regions.links.iter().map(|link| link.key.clone()).collect();
    assert_eq!(
        keys,
        [Some("link:2".into()), Some("link:access:5".into()), None]
    );
    assert!(extract_control_regions(&tree).is_empty());
}

/// HTML's `contenteditable=false` ends the editable subtree, so a
/// descendant that turns editing back on is a new editing host, while one
/// nested directly in an editable ancestor is not.
#[test]
fn contenteditable_false_starts_a_new_editing_host_below_it() {
    let square = (0.0, 0.0, 10.0, 10.0);
    let editable = |id: &str, mode: &str, order: i64, children| {
        boxed(
            square,
            &[
                ("id", text(id)),
                ("editingMode", text(mode)),
                ("focusOrder", ExtValue::Int(order)),
            ],
            children,
        )
    };
    let tree = editable(
        "outer",
        "richtext",
        0,
        vec![
            editable("nested", "plaintext", 1, vec![]),
            editable(
                "off",
                "false",
                2,
                vec![editable("again", "plaintext", 3, vec![])],
            ),
        ],
    );
    let hosts: Vec<_> = extract_focus_regions(&tree)
        .into_iter()
        .map(|region| (region.key, region.editing_host))
        .collect();
    assert_eq!(
        hosts,
        [
            ("focus:id:outer".to_string(), true),
            ("focus:id:nested".to_string(), false),
            ("focus:id:off".to_string(), false),
            ("focus:id:again".to_string(), true),
        ]
    );
}

/// An ancestor collapsed by `scale(0)` still has a bounding box for its
/// children to be clipped against, but cannot contribute a pointer clip.
#[test]
fn a_singular_clipping_ancestor_adds_no_pointer_clip() {
    let mut root = clipping(boxed(
        (0.0, 0.0, 20.0, 20.0),
        &[],
        vec![checkbox("c", boxed((0.0, 0.0, 10.0, 10.0), &[], vec![]))],
    ));
    root.ext.insert(
        "effects".into(),
        EffectStyle {
            transform: layout_effects::scale(0.0, 0.0),
            ..EffectStyle::default()
        }
        .to_ext(),
    );
    assert!(extract_control_regions(&root).is_empty());
}

/// HTML labelled control: without `for`, it is the first labelable
/// descendant in tree order, however deeply wrapped.
#[test]
fn a_wrapping_label_finds_its_control_through_intermediate_boxes() {
    let square = (0.0, 0.0, 10.0, 10.0);
    let label = boxed(
        square,
        &[("role", text("label"))],
        vec![
            boxed(square, &[], vec![]),
            boxed(
                square,
                &[],
                vec![checkbox("deep", boxed(square, &[], vec![]))],
            ),
        ],
    );
    let regions = extract_control_regions(&label);
    assert_eq!(regions.len(), 2);
    assert!(regions[0].label_activation);
    assert_eq!(regions[0].key, "deep");
}

// ---------------------------------------------------------------------
// Client-side image maps (UI80 and HTML "image maps")
// ---------------------------------------------------------------------

fn area(pairs: &[(&str, ExtValue)]) -> ExtValue {
    ExtValue::Map(
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect(),
    )
}

fn shaped(shape: &str, coords: &str) -> ExtValue {
    area(&[
        ("key", text(shape)),
        ("shape", text(shape)),
        ("coords", text(coords)),
        ("href", text("a.html")),
        ("areaIndex", ExtValue::Int(0)),
    ])
}

fn mapped_image(size: (f64, f64), map: &[(&str, ExtValue)]) -> PositionedNode {
    let mut node = boxed(
        (0.0, 0.0, size.0, size.1),
        &[("role", text("image"))],
        vec![],
    );
    node.ext.insert("imageMap".into(), area(map));
    node
}

fn map_links(areas: Vec<ExtValue>) -> Vec<LinkRegion> {
    extract_link_regions(&mapped_image(
        (100.0, 100.0),
        &[
            ("imageIndex", ExtValue::Int(0)),
            ("areas", ExtValue::List(areas)),
        ],
    ))
}

/// HTML: too few coordinates, a non-positive radius, or a zero-area
/// rectangle all give an empty shape, and a rectangle's corners may be
/// given in either order.
#[test]
fn degenerate_areas_are_inert_and_reversed_rectangles_are_not() {
    for (shape, coords) in [
        ("circle", "5,5"),
        ("circle", "5,5,0"),
        ("circ", "5,5,-1"),
        ("poly", "0,0,10,0"),
        ("rect", "0,0,10"),
        ("rect", "5,0,5,10"),
        ("rect", "0,5,10,5"),
        // Entirely beyond the image, so clipped away by it.
        ("rect", "200,200,300,300"),
    ] {
        assert!(
            map_links(vec![shaped(shape, coords)]).is_empty(),
            "{shape} {coords}"
        );
    }
    for shape in ["rect", "rectangle", ""] {
        let links = map_links(vec![shaped(shape, "30 40 10 20")]);
        assert_eq!(
            (links[0].x, links[0].y, links[0].width, links[0].height),
            (10.0, 20.0, 20.0, 20.0)
        );
    }
    assert_eq!(map_links(vec![shaped("polygon", "0,0,10,0,0,10")]).len(), 1);
    // No `coords` attribute at all.
    let bare = area(&[
        ("key", text("k")),
        ("shape", text("rect")),
        ("href", text("a.html")),
        ("areaIndex", ExtValue::Int(0)),
    ]);
    assert!(map_links(vec![bare]).is_empty());
}

/// The map metadata crosses a crate boundary as dynamic values. Anything
/// of the wrong type is ignored rather than guessed at.
#[test]
fn malformed_image_map_metadata_is_inert() {
    let good = || ("areas", ExtValue::List(vec![shaped("default", "")]));
    let index = || ("imageIndex", ExtValue::Int(0));
    for map in [
        vec![good()],
        vec![("imageIndex", ExtValue::Int(-1)), good()],
        vec![("imageIndex", text("0")), good()],
        vec![index()],
        vec![index(), ("areas", text("none"))],
    ] {
        assert!(extract_link_regions(&mapped_image((10.0, 10.0), &map)).is_empty());
    }
    let mut not_a_map = mapped_image((10.0, 10.0), &[]);
    not_a_map.ext.insert("imageMap".into(), text("no"));
    assert!(extract_link_regions(&not_a_map).is_empty());

    // An area that is not a map, or lacks a required member, is skipped
    // without discarding its siblings.
    let missing = |name: &str| {
        let ExtValue::Map(mut values) = shaped("default", "") else {
            unreachable!()
        };
        values.remove(name);
        ExtValue::Map(values)
    };
    let links = map_links(vec![
        text("junk"),
        missing("key"),
        missing("shape"),
        missing("href"),
        missing("areaIndex"),
        shaped("default", ""),
    ]);
    assert_eq!(links.len(), 1);

    // An image with no extent, or one flattened by a transform, has no
    // clickable surface.
    for size in [(0.0, 10.0), (10.0, 0.0)] {
        assert!(extract_link_regions(&mapped_image(size, &[index(), good()])).is_empty());
    }
    let mut flat = mapped_image((10.0, 10.0), &[index(), good()]);
    flat.ext.insert(
        "effects".into(),
        EffectStyle {
            transform: layout_effects::scale(0.0, 0.0),
            ..EffectStyle::default()
        }
        .to_ext(),
    );
    assert!(extract_link_regions(&flat).is_empty());
}

/// UI80: the source coordinate space is the authored width and height when
/// present, else the laid-out size. Optional area members keep their
/// types: integers may arrive for the dimensions, and ill-typed values
/// fall back to "absent".
#[test]
fn image_map_coordinate_space_and_optional_members_are_typed() {
    let ExtValue::Map(mut values) = shaped("rect", "0,0,10,10") else {
        unreachable!()
    };
    values.insert("name".into(), ExtValue::Int(1));
    values.insert(
        "accessKeys".into(),
        ExtValue::List(vec![text("a"), ExtValue::Int(1)]),
    );
    values.insert("relOpener".into(), text("true"));
    values.insert("relNoopener".into(), ExtValue::Bool(true));
    values.insert("tabIndex".into(), text("1"));
    values.insert("focusOrder".into(), text("1"));
    let node = |width: ExtValue, height: ExtValue| {
        mapped_image(
            (100.0, 100.0),
            &[
                ("imageIndex", ExtValue::Int(0)),
                ("coordinateWidth", width),
                ("coordinateHeight", height),
                ("areas", ExtValue::List(vec![ExtValue::Map(values.clone())])),
            ],
        )
    };
    // A 20 by 50 coordinate space stretched to 100 by 100.
    let link = &extract_link_regions(&node(ExtValue::Int(20), ExtValue::Float(50.0)))[0];
    assert_eq!((link.width, link.height), (50.0, 20.0));
    assert_eq!(link.accessible_name, None);
    assert_eq!(link.access_keys, ["a"]);
    assert!(!link.rel_opener && link.rel_noopener);
    assert_eq!((link.tab_index, link.focus_order), (0, None));
    // Unusable dimensions leave the laid-out size as the space.
    let link = &extract_link_regions(&node(text("20"), ExtValue::Float(f64::NAN)))[0];
    assert_eq!((link.width, link.height), (10.0, 10.0));
}

#[test]
fn ill_typed_html_metadata_reads_as_absent() {
    let node = boxed(
        (0.0, 0.0, 1.0, 1.0),
        &[("n", ExtValue::Int(1)), ("s", text("x"))],
        vec![],
    );
    assert_eq!(positioned_html_string(&node, "n"), None);
    assert_eq!(positioned_html_bool(&node, "n"), None);
    assert_eq!(positioned_html_int(&node, "s"), None);
    assert!(positioned_html_strings(&node, "s").is_empty());
    for ext in [None, Some(text("not a map"))] {
        let mut node = node.clone();
        node.ext.clear();
        if let Some(value) = ext {
            node.ext.insert("html".into(), value);
        }
        assert_eq!(positioned_html_string(&node, "s"), None);
        assert_eq!(positioned_html_bool(&node, "s"), None);
        assert_eq!(positioned_html_int(&node, "n"), None);
        assert!(positioned_html_strings(&node, "s").is_empty());
    }
}

/// Accessible name computation collapses whitespace and skips parts that
/// are empty once collapsed.
#[test]
fn accessible_names_ignore_blank_labels_and_blank_text() {
    let square = (0.0, 0.0, 1.0, 1.0);
    let mut words = boxed(square, &[], vec![]);
    words.content = Some(Content::Text(layout_ir::TextContent {
        value: "  two \n words ".into(),
        font: layout_ir::font_spec("serif", 12.0),
        color: Color {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
        max_lines: None,
        decoration: None,
        wrap: true,
        text_align: layout_ir::TextAlign::Start,
    }));
    let mut blank = words.clone();
    if let Some(Content::Text(content)) = &mut blank.content {
        content.value = " \n ".into();
    }
    let tree = boxed(
        square,
        &[("accessibleName", text("  "))],
        vec![blank, words],
    );
    assert_eq!(
        positioned_accessible_name(&tree).as_deref(),
        Some("two words")
    );
    assert_eq!(
        positioned_accessible_name(&boxed(square, &[], vec![])),
        None
    );
}

// ---------------------------------------------------------------------
// Image resources
// ---------------------------------------------------------------------

fn pixel() -> PixelContainer {
    PixelContainer::from_data(1, 1, vec![0, 0, 0, 255])
}

/// A URI image buried in each of the three container instructions, next to
/// an already decoded one and a non-image, which must pass through.
fn nested_scene() -> PaintScene {
    let image = scene_with_uri_image("a.gif").instructions.remove(0);
    let mut decoded = image.clone();
    if let PaintInstruction::Image(image) = &mut decoded {
        image.src = ImageSrc::Pixels(pixel());
    }
    let rect = mosaic_broken_image_fallback(first_image(std::slice::from_ref(&image)).unwrap());
    let mut scene = PaintScene::new(8.0, 8.0);
    scene.instructions = vec![
        PaintInstruction::Group(paint_instructions::PaintGroup {
            base: PaintBase::default(),
            children: vec![image.clone(), decoded.clone()],
            transform: None,
            opacity: None,
        }),
        PaintInstruction::Layer(paint_instructions::PaintLayer {
            base: PaintBase::default(),
            children: vec![image.clone()],
            filters: None,
            blend_mode: None,
            opacity: None,
            transform: None,
        }),
        PaintInstruction::Clip(PaintClip {
            base: PaintBase::default(),
            x: 0.0,
            y: 0.0,
            width: 8.0,
            height: 8.0,
            path: None,
            children: vec![image, decoded, rect],
        }),
    ];
    scene
}

#[test]
fn every_resolution_path_reaches_images_inside_containers() {
    let scene = nested_scene();
    assert_eq!(scene_image_resource_uris(&scene), ["a.gif"]);

    let gif = |_: &str| -> Result<FetchedImage, String> {
        Ok(FetchedImage::new(
            image_codec_gif::encode_gif(&pixel()),
            None,
        ))
    };
    let strict = resolve_scene_image_resources(&scene, &gif).unwrap();
    assert!(!contains_uri_image(&strict.instructions));
    let tolerant = resolve_scene_image_resources_with_mosaic_fallback(&scene, &gif);
    assert!(tolerant.failures.is_empty());
    assert!(!contains_uri_image(&tolerant.scene.instructions));

    let offline = |_: &str| -> Result<FetchedImage, String> { Err("offline".into()) };
    let failed = resolve_scene_image_resources_with_mosaic_fallback(&scene, &offline);
    assert_eq!(failed.failures.len(), 3);
    assert!(!contains_uri_image(&failed.scene.instructions));

    let ready = |_: &str| HtmlImageResource::Ready(pixel());
    let done = resolve_scene_image_resources_incrementally(&scene, &ready);
    assert!(!contains_uri_image(&done.scene.instructions));
    assert!(done.pending.is_empty());

    let broken = |uri: &str| {
        HtmlImageResource::Failed(HtmlImageResourceError::Fetch {
            uri: uri.into(),
            message: "gone".into(),
        })
    };
    let failed = resolve_scene_image_resources_incrementally(&scene, &broken);
    assert_eq!(failed.failures.len(), 3);
    assert!(!contains_uri_image(&failed.scene.instructions));
}

/// The bytes are authoritative; the declared media type (parameters and
/// case ignored, per MIME Sniffing) and then the path extension are only
/// consulted when the signature says nothing.
#[test]
fn image_formats_are_detected_by_signature_then_type_then_extension() {
    use SupportedImageFormat::{Gif, Jpeg};
    let detect = |uri: &str, bytes: &[u8], media_type: Option<&str>| {
        detect_image_format(
            uri,
            &FetchedImage::new(bytes.to_vec(), media_type.map(str::to_string)),
        )
    };
    assert_eq!(detect("x.jpg", b"GIF87a", Some("image/jpeg")), Some(Gif));
    assert_eq!(detect("x", b"GIF89a", None), Some(Gif));
    assert_eq!(detect("x.gif", &[0xff, 0xd8, 0xff], None), Some(Jpeg));
    assert_eq!(detect("x", b"", Some(" IMAGE/GIF ; q=1")), Some(Gif));
    for media_type in ["image/jpeg", "image/jpg", "image/pjpeg"] {
        assert_eq!(detect("x", b"", Some(media_type)), Some(Jpeg));
    }
    assert_eq!(detect("a.GIF?v=1", b"", Some("text/plain")), Some(Gif));
    assert_eq!(detect("a.jpg#top", b"", None), Some(Jpeg));
    assert_eq!(detect("a.jpeg", b"", None), Some(Jpeg));
    assert_eq!(detect("a.png", b"", None), None);
}

#[test]
fn resource_errors_say_which_image_failed_and_why() {
    let decode = |uri: &str| {
        decode_image_resource(uri, FetchedImage::new(Vec::new(), None))
            .unwrap_err()
            .to_string()
    };
    assert!(decode("a.gif").starts_with("failed to decode GIF image a.gif: "));
    assert!(decode("a.jpg").starts_with("failed to decode JPEG image a.jpg: "));
    assert_eq!(decode("a.png"), "unsupported image format for a.png");
    assert_eq!(
        decode_image_resource("a", FetchedImage::new(Vec::new(), Some("image/png".into())))
            .unwrap_err()
            .to_string(),
        "unsupported image format for a (image/png)"
    );
    let fetch = HtmlImageResourceError::Fetch {
        uri: "a".into(),
        message: "offline".into(),
    };
    assert_eq!(fetch.to_string(), "failed to fetch image a: offline");
}

/// HTML rendering: a broken image shows its alternative text; an empty
/// `alt` marks the image as decorative, so nothing is written.
#[test]
fn broken_image_fallback_writes_only_non_empty_alt_text() {
    for (alt, texts) in [(None, 0), (Some(""), 0), (Some("Map"), 1)] {
        let mut scene = scene_with_uri_image("a.gif");
        if let (PaintInstruction::Image(image), Some(alt)) = (&mut scene.instructions[0], alt) {
            image.base.metadata = Some(
                [(HTML_IMAGE_ALT_METADATA.to_string(), alt.to_string())]
                    .into_iter()
                    .collect(),
            );
        }
        let PaintInstruction::Image(image) = &scene.instructions[0] else {
            unreachable!()
        };
        let PaintInstruction::Clip(clip) = mosaic_broken_image_fallback(image) else {
            panic!("the fallback is clipped to the image box");
        };
        assert_eq!(clip.children.len(), 1 + texts);
    }
}

// ---------------------------------------------------------------------
// Composition entry points
// ---------------------------------------------------------------------

/// A pre-parsed style context must compose exactly as the theme it holds.
#[test]
fn a_style_context_composes_like_its_theme() {
    let render = parse_browser_render_tree(
        "<p><a href='a.html'>go</a></p><img src='x.gif'><img src='y.gif' alt='Y'>",
    )
    .unwrap();
    let theme = mosaic_html_theme();
    let viewport = HtmlPaintViewport::new(200.0, 100.0, 1.0);
    let by_theme = html_render_tree_to_paint(
        &render,
        &theme,
        viewport,
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );
    let context = HtmlStyleContext::new(theme.clone());
    let by_context = html_render_tree_to_paint_with_style_context(
        &render,
        &context,
        &never_visited,
        viewport,
        &MonoMeasurer,
        &FakeShaper,
        &FakeMetrics,
        &FakeResolver,
    );
    assert_eq!(by_context.links, by_theme.links);
    assert_eq!(by_context.scene.background, by_theme.scene.background);
    assert_eq!(by_context.scene.height, by_theme.scene.height);
}

/// HTML `shape`: "rectangle" is the invalid value default, so a misspelled
/// keyword still makes a rectangle from the first four coordinates.
#[test]
fn an_unknown_shape_keyword_is_a_rectangle() {
    let links = map_links(vec![shaped("square", "10,20,30,40")]);
    assert_eq!(links.len(), 1);
    assert_eq!(
        (links[0].x, links[0].y, links[0].width, links[0].height),
        (10.0, 20.0, 20.0, 20.0)
    );
    // A circle that is degenerate stays a circle: no rectangle fallback.
    assert!(map_links(vec![shaped("circle", "10,20,0,40")]).is_empty());
}

/// HTML list-of-floating-point-numbers parsing treats `;` as a separator,
/// exactly like a comma.
#[test]
fn semicolons_separate_image_map_coordinates() {
    let links = map_links(vec![shaped("rect", "10;20; 30;40")]);
    assert_eq!(links.len(), 1);
    assert_eq!((links[0].width, links[0].height), (20.0, 20.0));
}

/// A label stands for its labeled control however the two are associated,
/// so a wrapping label inside a modal dialog carries the control's name and
/// focus position and lives in the same top layer.
#[test]
fn a_wrapping_label_takes_its_semantics_from_the_control() {
    let square = (0.0, 0.0, 10.0, 10.0);
    let control = checkbox(
        "agree",
        boxed(
            square,
            &[
                ("accessibleName", text("I agree")),
                ("focusOrder", ExtValue::Int(4)),
                ("tabIndex", ExtValue::Int(2)),
            ],
            vec![],
        ),
    );
    let dialog = boxed(
        square,
        &[
            ("topLayerKind", text("dialog")),
            ("topLayerIndex", ExtValue::Int(1)),
        ],
        vec![boxed(
            square,
            &[("role", text("label")), ("accessibleName", text("wrapper"))],
            vec![control],
        )],
    );
    let regions = extract_control_regions(&dialog);
    let label = regions
        .iter()
        .find(|region| region.label_activation)
        .unwrap();
    assert_eq!(label.accessible_name.as_deref(), Some("I agree"));
    assert_eq!(
        (label.focus_order, label.tab_index, label.top_layer_index),
        (Some(4), 2, Some(1))
    );
}
