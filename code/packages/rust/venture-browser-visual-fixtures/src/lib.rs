//! Reusable visual fixtures for Venture's browser pipeline and host shells.

use html_to_layout::mosaic_html_theme;
use html_to_paint::{HtmlPaintViewport, LinkRegion};
use image_codec_gif::encode_gif;
use layout_ir::{FontSpec, MeasureResult, PositionedNode, TextMeasurer};
use paint_codec_png::encode_png;
use paint_instructions::{
    BlendMode, FilterEffect, PaintBase, PaintInstruction, PaintLayer, PaintRect, PaintScene,
    PixelContainer,
};
use std::path::Path;
use text_interfaces::{
    Direction, FontMetrics, FontQuery, FontResolutionError, FontResolver, Glyph, ShapeOptions,
    ShapedRun, ShapedText, ShapingError, TextShaper,
};
use venture_browser_core::{
    BrowserFetchResponse, BrowserNavigation, BrowserNavigationUpdate, BrowserPage,
    BrowserPagePipeline, BrowserScrollCommand, BrowserSession, BrowserSubresourceUpdate,
    BrowserViewport,
};

pub const VERSION: &str = "0.4.0";
pub const FIXTURE_PATH: &str = "/visual.html";
pub const IMAGE_PATH: &str = "/checker.gif";
pub const MISSING_IMAGE_PATH: &str = "/missing.gif";
pub const STYLESHEET_PATH: &str = "/fixture.css";
pub const IMPORTED_STYLESHEET_PATH: &str = "/fixture-base.css";
pub const INTERNATIONAL_FIXTURE_PATH: &str = "/international.html";
pub const FLEX_FIXTURE_PATH: &str = "/flex.html";
pub const GRID_FIXTURE_PATH: &str = "/grid.html";
pub const POSITIONED_FIXTURE_PATH: &str = "/positioned.html";
pub const TABLE_FIXTURE_PATH: &str = "/table.html";
pub const FLOAT_FIXTURE_PATH: &str = "/float.html";
pub const INLINE_BOX_FIXTURE_PATH: &str = "/inline-box.html";
pub const REPLACED_FIXTURE_PATH: &str = "/replaced.html";
pub const GENERATED_FIXTURE_PATH: &str = "/generated.html";
pub const EFFECTS_FIXTURE_PATH: &str = "/effects.html";
pub const BACKGROUNDS_FIXTURE_PATH: &str = "/backgrounds.html";
pub const FORM_CONTROLS_FIXTURE_PATH: &str = "/form-controls.html";
pub const FORM_GROUPS_FIXTURE_PATH: &str = "/form-groups.html";
pub const FORM_SUBMISSION_FIXTURE_PATH: &str = "/form-submission.html";
pub const FORM_SUBMISSION_RESULT_PATH: &str = "/form-result.html";
pub const DISCLOSURE_FIXTURE_PATH: &str = "/disclosures.html";
pub const TOP_LAYER_FIXTURE_PATH: &str = "/top-layer.html";
pub const BROWSING_CONTEXT_FIXTURE_PATH: &str = "/browsing-context.html";
pub const IMAGE_MAP_FIXTURE_PATH: &str = "/image-map.html";
pub const VIEWPORT_WIDTH: f64 = 240.0;
pub const VIEWPORT_HEIGHT: f64 = 120.0;
pub const GPU_LAYER_FIXTURE_WIDTH: u32 = 16;
pub const GPU_LAYER_FIXTURE_HEIGHT: u32 = 8;

pub const FIXTURE_HTML: &str = r#"<!doctype html>
<html>
<head><title>Venture visual fixture</title><link rel="stylesheet" href="fixture.css"></head>
<body style="--tail-tone: green">
  <h1 id="masthead" title="venture visual atlas">Venture Visual Atlas</h1>
  <p id="mixed-inline">A compact page with <b>bold type</b>, <i>italic type</i>, and a <a href="next.html">long wrapped link that crosses more than one visual line</a>.</p>
  <p id="image-row">Decoded image <img id="decoded-image" src="checker.gif" alt="checker" width="32" height="24"> and fallback <img id="fallback-image" src="missing.gif" alt="missing fixture" width="54" height="24"> stay inline.</p>
  <pre id="preformatted">GET /visual.html HTTP/1.0
Host: venture.test

preformatted columns stay aligned</pre>
  <p id="scroll-anchor"><a href="chapter.html">A wrapped chapter link remains hittable after scrolling through the viewport</a>.</p>
  <p>Venture composes parsing, layout, paint, images, and native presentation from reusable components.</p>
  <p id="tail" style="color: var(--tail-tone)">End of the deterministic visual fixture.</p>
</body>
</html>"#;

pub const FIXTURE_CSS: &str = r#"@import "fixture-base.css" screen and (min-width: 200px);
#masthead[title~="visual"]:first-child { color: var(--masthead-tone); margin: 0 0 8px; }
@media screen and (max-width: 300px) { #tail { margin-left: 3px; } }
#tail { width: 75%; min-width: 120px; max-width: 180px; margin: 1em auto;
  padding: .5em 1rem; border: 2px solid navy; box-sizing: border-box;
  text-align: center; white-space: normal; }
a:link { text-decoration: underline; }"#;

pub const IMPORTED_FIXTURE_CSS: &str = r#"body {
  --masthead-tone: maroon;
  --tail-tone: green;
}"#;

pub const INTERNATIONAL_FIXTURE_HTML: &str = r#"<!doctype html>
<html lang="en">
<head><title>Venture international text fixture</title></head>
<body>
  <h1 id="international-title">International Inline Atlas</h1>
  <p id="rtl-run" dir="rtl">שלום Venture مرحبا</p>
  <p id="bidi-controls">Build &#x2067;גרסה 12&#x2069; from &#x202B;مرحبا&#x202C; safely.</p>
  <p id="cjk-wrap" lang="ja">日本語の文章は空白がなくても共有行分割規則で複数行に折り返されます。</p>
  <p id="thai-wrap" lang="th">ทุกสองสัปดาห์ภาษาไทยภาษาไทยภาษาไทยภาษาไทย</p>
  <p id="lao-wrap" lang="lo">ພາສາລາວພາສາລາວພາສາລາວພາສາລາວພາສາລາວ</p>
  <p id="khmer-wrap" lang="km">ភាសាខ្មែរភាសាខ្មែរភាសាខ្មែរភាសាខ្មែរភាសាខ្មែរ</p>
  <p id="cluster-run">Café 👩‍💻 🇺🇳 uses whole grapheme geometry and fallback → glyphs.</p>
</body>
</html>"#;

/// Compact flex geometry shared by every Venture host through the normal
/// HTML-to-layout-to-paint pipeline.
pub const FLEX_FIXTURE_HTML: &str = r#"<!doctype html><html><body><div id="flex-deck" style="display:flex;width:240px;height:100px;flex-flow:row wrap;gap:10px;align-content:space-between"><div id="flex-a" style="flex:0 0 100px;height:20px;order:2;background:red">A</div><div id="flex-b" style="flex:0 0 100px;height:20px;order:0;background:green">B</div><div id="flex-c" style="flex:0 0 100px;height:20px;order:1;background:blue">C</div></div></body></html>"#;

/// Compact named-track grid geometry shared by every Venture host.
pub const GRID_FIXTURE_HTML: &str = r#"<!doctype html><html><body><div id="grid-deck" style="display:grid;width:240px;height:100px;grid-template-columns:60px 1fr 1fr;grid-template-rows:30px 1fr;grid-template-areas:'head head side' 'main main side';gap:10px"><div id="grid-head" style="grid-area:head;background:red">H</div><div id="grid-main" style="grid-area:main;background:green">M</div><div id="grid-side" style="grid-area:side;order:-1;background:blue">S</div></div></body></html>"#;

/// Compact positioning, stacking, clipping, and viewport-scroll fixture.
pub const POSITIONED_FIXTURE_HTML: &str = r#"<!doctype html><html><body><div style="height:0"><a id="fixed-link" href="fixed.html" style="position:fixed;top:4px;right:8px;width:64px;height:18px;z-index:9;background:red">Fixed</a></div><div id="clip-stage" style="position:relative;width:120px;height:42px;overflow:hidden;background:green"><a id="clipped-link" href="clip.html" style="position:absolute;left:96px;top:8px;width:60px;height:18px;background:blue">Clip</a></div><div style="height:60px">Spacer</div><a id="sticky-link" href="sticky.html" style="position:sticky;top:5px;height:18px;background:blue">Sticky</a><div style="height:220px">Scrollable tail</div></body></html>"#;

/// Compact table normalization, sizing, span, caption, and paint fixture.
pub const TABLE_FIXTURE_HTML: &str = r#"<!doctype html><html><body><table id="table-deck" style="width:224px;table-layout:fixed;border-spacing:4px 6px;caption-side:bottom"><tfoot><tr id="table-foot"><td colspan="2" style="background:blue">Total</td></tr></tfoot><tbody><tr id="table-body-a"><td id="table-span" rowspan="2" style="background:green">Tea</td><td>$4</td></tr><tr id="table-body-b"><td>$5</td></tr></tbody><thead><tr id="table-head"><th style="width:70px;background:red">Item</th><th>Price</th></tr></thead><caption id="table-caption">Menu</caption></table></body></html>"#;

/// Compact float, exclusion, shrink-to-fit, and clearance fixture.
pub const FLOAT_FIXTURE_HTML: &str = r#"<!doctype html><html><body><div id="float-stage" style="width:224px"><div id="float-left" style="float:left;width:72px;height:48px;background:red">Left</div><div id="float-right" style="float:right;width:52px;height:36px;background:blue">Right</div><p id="float-flow" style="margin:0;background:green">Text wraps inside the shared exclusion band.</p><div id="float-clear" style="clear:both;height:18px;background:red">Clear</div><div id="float-auto" style="float:right;background:blue">shrink</div></div></body></html>"#;

/// Wrapped semantic inline boxes exercising slice and clone edge continuation.
pub const INLINE_BOX_FIXTURE_HTML: &str = r#"<!doctype html><html><body><p style="width:130px;margin:0"><a id="slice-link" href="slice.html" style="margin:0 2px;padding:2px 4px;border:1px solid red;background:green">sliced inline edges cross several lines</a></p><p style="width:130px;margin:8px 0 0"><a id="clone-link" href="clone.html" style="margin:0 2px;padding:2px 4px;border:1px solid blue;background:red;box-decoration-break:clone">cloned inline edges repeat on every line</a></p></body></html>"#;

/// Decoded intrinsic dimensions and cover-fit geometry shared by every host.
pub const REPLACED_FIXTURE_HTML: &str = r#"<!doctype html><html><body><img id="intrinsic-image" src="checker.gif" alt="intrinsic"><img id="cover-image" src="checker.gif" alt="cover" style="width:80px;height:40px;object-fit:cover"></body></html>"#;

/// Scoped counters, pseudo content, and inside/outside list-marker geometry.
pub const GENERATED_FIXTURE_HTML: &str = r#"<!doctype html><html><head><style>
body { counter-reset: chapter 0; }
h2 { counter-increment: chapter; margin: 0; }
h2::before { content: 'Chapter ' counter(chapter, upper-roman) ': ' attr(title) ' - '; color: blue; }
h2::after { content: ' /'; color: red; }
ol { list-style: upper-alpha outside; margin: 0; }
li::marker { color: green; }
#inside { list-style-position: inside; }
#generated-link::before { content: 'Open '; }
</style></head><body><h2 id="generated-heading" title="Atlas">Layout</h2><ol start="3" reversed><li id="outside">Outside marker</li><li id="inside" value="7">Inside marker</li></ol><a id="generated-link" href="generated-next.html">page</a></body></html>"#;

/// Affine paint, isolated compositing, rounded decoration, and transformed hit testing.
pub const EFFECTS_FIXTURE_HTML: &str = r#"<!doctype html><html><body><div id="effect-card" style="width:100px;height:40px;background:red;border-radius:7px;opacity:0.7;transform:translate(18px, 6px) rotate(4deg);transform-origin:left top;filter:brightness(110%);box-shadow:3px 4px 2px #000;mix-blend-mode:multiply;isolation:isolate"><a id="effect-link" href="effect-next.html" style="text-shadow:1px 1px 1px #000">Effect link</a></div></body></html>"#;

/// Multiple gradients, rounded clips, and independently styled border sides.
pub const BACKGROUNDS_FIXTURE_HTML: &str = r#"<!doctype html><html><body><div id="background-card" style="width:120px;height:60px;padding:8px;border-top:3px solid black;border-right:3px dashed red;border-bottom:3px dotted blue;border-left:3px double green;overflow:hidden;background-color:white;background-image:linear-gradient(90deg,red 0%,blue 100%),radial-gradient(white 0%,green 100%),url('http://venture.test/checker.gif');background-position:center,10px 20%,right bottom;background-size:cover,40px 30px,12px 12px;background-repeat:no-repeat,repeat-x,no-repeat;background-origin:padding-box,content-box,content-box;background-clip:border-box,padding-box,content-box;border-radius:18px 10px 6px 2px / 10px 8px 4px 2px"><span style="position:relative;left:-16px">Layered background</span></div></body></html>"#;

/// Form controls crossing every shared formatting context and interaction state.
pub const FORM_CONTROLS_FIXTURE_HTML: &str = r##"<!doctype html><html><body>
<input id="normal-control" name="query" size="10" value="normal">
<div style="display:flex"><input id="flex-control" size="10" placeholder="flex"></div>
<div style="display:grid"><input id="grid-control" size="10" value="grid"></div>
<table><tr><td><input id="table-control" size="10" value="table"></td></tr></table>
<input id="float-control" size="10" value="float" style="float:left">
<textarea id="notes-control" rows="3" cols="18">notes</textarea>
<select id="select-control"><option>One</option><option selected>Two</option></select>
<input id="check-control" type="checkbox" checked>
<button id="disabled-control" disabled>Disabled</button>
<input id="custom-control" value="custom" style="appearance:none;width:92px;min-width:80px;max-width:100px">
<input id="date-control" type="date" value="2024-02-29">
<input id="month-control" type="month" value="2024-07">
<input id="week-control" type="week" value="2020-W53">
<input id="time-control" type="time" value="09:30:05.120" step="0.01">
<input id="datetime-control" type="datetime-local" value="2024-02-29T09:30">
<input id="color-control" type="color" value="#A0b1C2">
<input id="file-control" type="file" accept="image/*,.txt" multiple>
</body></html>"##;

/// Explicit/implicit labels and disabled-fieldset inheritance with the legend exception.
pub const FORM_GROUPS_FIXTURE_HTML: &str = r#"<!doctype html><html><body>
<form id="preferences" action="/form-result.html">
<label for="query-control">Query</label><input id="query-control" name="query" value="venture">
<label><input id="check-control" name="enabled" type="checkbox" value="yes"> Enabled</label>
<fieldset disabled><legend><label><input id="legend-control" name="legend" value="allowed"> Legend control</label></legend>
<label for="blocked-control">Blocked</label><input id="blocked-control" name="blocked" required>
</fieldset><button id="submit-control" type="submit">Submit</button>
</form>
</body></html>"#;

/// Deterministic validation, successful-control, reset, and POST fixture.
pub const FORM_SUBMISSION_FIXTURE_HTML: &str = r#"<!doctype html><html><head><title>Venture form fixture</title></head><body>
<form id="search" action="/form-result.html" method="post">
<input id="query-control" name="q" required value="venture">
<input id="radio-a" type="radio" name="scope" value="docs">
<input id="radio-b" type="radio" name="scope" value="web" checked>
<select id="kind-control" name="kind"><option value="guide">Guide</option><option value="spec" selected>Spec</option></select>
<button id="reset-control" type="reset">Reset</button>
<button id="submit-control" type="submit" name="intent" value="search">Search</button>
</form>
</body></html>"#;

pub const FORM_SUBMISSION_RESULT_HTML: &str = r#"<!doctype html><html><head><title>Venture form result</title></head><body><p id="form-result">Form accepted</p></body></html>"#;

pub const BROWSING_CONTEXT_FIXTURE_HTML: &str = r#"<!doctype html><html><head>
<title>Venture browsing-context fixture</title><base target="reports">
</head><body>
<a id="inherited-target" href="/report">Inherited target</a>
<a id="blank-target" href="/preview" target="_blank" rel="noreferrer">Blank target</a>
<a id="download-target" href="/archive" download="report.html">Download report</a>
<form id="export" action="/export" method="post" target="results" rel="noreferrer">
<button id="export-control" name="mode" value="full" type="submit">Export</button>
</form>
</body></html>"#;

/// Client-side image-map shapes, overlap order, targets, and accessible names.
pub const IMAGE_MAP_FIXTURE_HTML: &str = r##"<!doctype html><html><body>
<img id="campus-plan" src="checker.gif" width="200" height="100" usemap="#campus" style="width:200px;height:100px;transform:translate(8px, 4px)" alt="Campus plan">
<map name="campus">
<area id="library" shape="circle" coords="45,50,30" href="/library" alt="Library">
<area id="courtyard" shape="rect" coords="0,0,100,100" href="/courtyard" alt="Courtyard">
<area id="studio" shape="poly" coords="120,10,190,50,120,90" href="/studio" alt="Studio" target="_blank">
<area id="elsewhere" shape="default" href="/elsewhere" alt="Elsewhere">
</map>
</body></html>"##;

/// Closed, open, grouped, nested-interactive, and generated-summary details.
pub const DISCLOSURE_FIXTURE_HTML: &str = r#"<!doctype html><html><body>
<details id="shipping" name="checkout"><summary>Shipping <a href="/help.html">help</a></summary><p>Shipping address</p></details>
<details id="billing" name="checkout" open><summary>Billing</summary><p>Billing address</p></details>
<details id="generated"><p>Generated summary body</p></details>
</body></html>"#;

/// Open-dialog geometry plus an initially closed popover interaction target.
pub const TOP_LAYER_FIXTURE_HTML: &str = r#"<!doctype html><html><body>
<button id="dialog-invoker" commandfor="confirm" command="show-modal">Open dialog</button>
<button id="popover-invoker" popovertarget="actions">Open actions</button>
<div id="actions" popover="auto" open aria-label="Actions" style="transform:translate(12px, 8px)">Popover actions</div>
<dialog id="confirm" open aria-modal="true" closedby="any" aria-label="Confirm choice"><input id="dialog-input" value="ready"><button commandfor="confirm" command="close">Close</button></dialog>
</body></html>"#;

/// A compact backend-neutral oracle for isolated GPU composition.
///
/// The first layer contains overlapping children under one opacity and
/// multiply blend. The second layer's ordered filters intentionally produce a
/// different result if their order is reversed.
pub fn isolated_gpu_layer_scene() -> PaintScene {
    let mut scene = PaintScene::new(
        GPU_LAYER_FIXTURE_WIDTH as f64,
        GPU_LAYER_FIXTURE_HEIGHT as f64,
    );
    scene
        .instructions
        .push(PaintInstruction::Rect(PaintRect::filled(
            0.0,
            0.0,
            GPU_LAYER_FIXTURE_WIDTH as f64,
            GPU_LAYER_FIXTURE_HEIGHT as f64,
            "#808080",
        )));
    scene.instructions.push(PaintInstruction::Layer(PaintLayer {
        base: PaintBase::default(),
        children: vec![
            PaintInstruction::Rect(PaintRect::filled(1.0, 1.0, 7.0, 6.0, "#ff0000")),
            PaintInstruction::Rect(PaintRect::filled(4.0, 1.0, 7.0, 6.0, "#ff0000")),
        ],
        filters: None,
        blend_mode: Some(BlendMode::Multiply),
        opacity: Some(0.5),
        transform: None,
    }));
    scene.instructions.push(PaintInstruction::Layer(PaintLayer {
        base: PaintBase::default(),
        children: vec![PaintInstruction::Rect(PaintRect::filled(
            12.0, 1.0, 3.0, 6.0, "#404040",
        ))],
        filters: Some(vec![
            FilterEffect::Brightness { amount: 2.0 },
            FilterEffect::Invert { amount: 1.0 },
        ]),
        blend_mode: Some(BlendMode::Normal),
        opacity: None,
        transform: None,
    }));
    scene
}

/// Validate stable sample points from [`isolated_gpu_layer_scene`].
pub fn assert_isolated_gpu_layer_pixels(pixels: &PixelContainer) -> Result<(), String> {
    if (pixels.width, pixels.height) != (GPU_LAYER_FIXTURE_WIDTH, GPU_LAYER_FIXTURE_HEIGHT) {
        return Err(format!(
            "layer fixture dimensions: expected {}x{}, got {}x{}",
            GPU_LAYER_FIXTURE_WIDTH, GPU_LAYER_FIXTURE_HEIGHT, pixels.width, pixels.height
        ));
    }
    let single = pixels.pixel_at(2, 4);
    let overlap = pixels.pixel_at(6, 4);
    if single != overlap {
        return Err(format!(
            "isolated opacity compounded across child overlap: {single:?} != {overlap:?}"
        ));
    }
    assert_pixel_near(single, (128, 64, 64, 255), 2, "multiply/opacity sample")?;
    assert_pixel_near(
        pixels.pixel_at(13, 4),
        (127, 127, 127, 255),
        2,
        "ordered filter sample",
    )
}

fn assert_pixel_near(
    actual: (u8, u8, u8, u8),
    expected: (u8, u8, u8, u8),
    tolerance: u8,
    label: &str,
) -> Result<(), String> {
    let actual_channels = [actual.0, actual.1, actual.2, actual.3];
    let expected_channels = [expected.0, expected.1, expected.2, expected.3];
    if actual_channels
        .iter()
        .zip(expected_channels)
        .all(|(actual, expected)| actual.abs_diff(expected) <= tolerance)
    {
        Ok(())
    } else {
        Err(format!(
            "{label}: expected {expected:?} +/- {tolerance}, got {actual:?}"
        ))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RectFixture {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl RectFixture {
    fn from_node(node: &PositionedNode, x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            width: node.width,
            height: node.height,
        }
    }

    fn concise(&self) -> String {
        format!(
            "({:.2}, {:.2}) {:.2}x{:.2}",
            self.x, self.y, self.width, self.height
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NamedGeometry {
    pub id: &'static str,
    pub rect: RectFixture,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeometrySnapshot {
    pub viewport_width: f64,
    pub viewport_height: f64,
    pub content_height: f64,
    pub max_scroll_y: f64,
    pub elements: Vec<NamedGeometry>,
    pub links: Vec<LinkRegion>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaProbe {
    pub width: u32,
    pub height: u32,
    pub hash: u64,
    pub background_pixels: usize,
    pub ink_pixels: usize,
    pub blue_pixels: usize,
    pub magenta_pixels: usize,
    pub cyan_pixels: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScreenshotSnapshot {
    pub full: PixelContainer,
    pub full_probe: RgbaProbe,
    pub structural: PixelContainer,
    pub structural_probe: RgbaProbe,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VisualFixtureCapture {
    pub geometry: GeometrySnapshot,
    pub initial: ScreenshotSnapshot,
    pub image: ScreenshotSnapshot,
    pub scrolled: ScreenshotSnapshot,
    pub image_scroll_offset_y: f64,
    pub scroll_offset_y: f64,
}

/// Deterministic evidence for document-first loading and incremental images.
#[derive(Clone, Debug, PartialEq)]
pub struct SubresourceLifecycleCapture {
    pub navigation: BrowserNavigationUpdate,
    pub pending: ScreenshotSnapshot,
    pub completions: Vec<BrowserSubresourceUpdate>,
    pub completed: VisualFixtureCapture,
}

impl VisualFixtureCapture {
    pub fn diagnostics(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if !approximately(self.geometry.viewport_width, VIEWPORT_WIDTH) {
            problems.push(format!(
                "viewport width: expected {VIEWPORT_WIDTH}, got {:.2}",
                self.geometry.viewport_width
            ));
        }
        if !approximately(self.geometry.viewport_height, VIEWPORT_HEIGHT) {
            problems.push(format!(
                "viewport height: expected {VIEWPORT_HEIGHT}, got {:.2}",
                self.geometry.viewport_height
            ));
        }
        if self.geometry.content_height <= VIEWPORT_HEIGHT * 2.0 {
            problems.push(format!(
                "content height did not exercise scrolling: {:.2}",
                self.geometry.content_height
            ));
        }
        if !approximately(self.geometry.content_height, BASELINE_CONTENT_HEIGHT) {
            problems.push(format!(
                "content height: expected {BASELINE_CONTENT_HEIGHT:.2}, got {:.2}",
                self.geometry.content_height
            ));
        }
        let expected_image_scroll = self
            .element("image-row")
            .map(|element| (element.rect.y - 16.0).clamp(0.0, self.geometry.max_scroll_y));
        if expected_image_scroll
            .is_some_and(|expected| !approximately(self.image_scroll_offset_y, expected))
        {
            problems.push(format!(
                "image offset: expected {:.2}, got {:.2}",
                expected_image_scroll.unwrap_or_default(),
                self.image_scroll_offset_y
            ));
        }
        let expected_scroll = self
            .element("scroll-anchor")
            .map(|element| (element.rect.y - 16.0).clamp(0.0, self.geometry.max_scroll_y));
        if expected_scroll.is_some_and(|expected| !approximately(self.scroll_offset_y, expected)) {
            problems.push(format!(
                "scrolled offset: expected {:.2}, got {:.2}",
                expected_scroll.unwrap_or_default(),
                self.scroll_offset_y
            ));
        }
        for id in REQUIRED_ELEMENT_IDS {
            if !self.elements().any(|element| element.id == id) {
                problems.push(format!("missing positioned fixture element #{id}"));
            }
        }
        for (id, expected) in BASELINE_ELEMENTS {
            match self.element(id) {
                Some(element) if !same_rect(&element.rect, &expected) => problems.push(format!(
                    "#{id} geometry: expected {}, got {}",
                    expected.concise(),
                    element.rect.concise()
                )),
                None => {}
                Some(_) => {}
            }
        }
        if self.geometry.links.len() != BASELINE_LINKS.len() {
            problems.push(format!(
                "link-region count: expected {}, got {}",
                BASELINE_LINKS.len(),
                self.geometry.links.len()
            ));
        }
        for (index, (suffix, expected)) in BASELINE_LINKS.iter().enumerate() {
            let Some(link) = self.geometry.links.get(index) else {
                break;
            };
            let actual = RectFixture {
                x: link.x,
                y: link.y,
                width: link.width,
                height: link.height,
            };
            if !link.url.ends_with(suffix) || !same_rect(&actual, expected) {
                problems.push(format!(
                    "link region {index}: expected *{suffix} at {}, got {} at {}",
                    expected.concise(),
                    link.url,
                    actual.concise()
                ));
            }
        }
        let wrapped_links = self
            .geometry
            .links
            .iter()
            .filter(|link| link.url.ends_with("/next.html"))
            .count();
        if wrapped_links < 2 {
            problems.push(format!(
                "wrapped link should expose at least two tight regions, got {wrapped_links}"
            ));
        }
        for (name, screenshot) in [("initial", &self.initial), ("scrolled", &self.scrolled)] {
            if (screenshot.full_probe.width, screenshot.full_probe.height) != (240, 120) {
                problems.push(format!(
                    "{name} full screenshot dimensions were {}x{}",
                    screenshot.full_probe.width, screenshot.full_probe.height
                ));
            }
            if screenshot.full_probe.ink_pixels == 0 || screenshot.full_probe.blue_pixels == 0 {
                problems.push(format!(
                    "{name} screenshot lost text/link paint: {:?}",
                    screenshot.full_probe
                ));
            }
        }
        if self.image.full_probe.magenta_pixels == 0 || self.image.full_probe.cyan_pixels == 0 {
            problems.push(format!(
                "image screenshot lost decoded image colors: {:?}",
                self.image.full_probe
            ));
        }
        if self.image.structural_probe.magenta_pixels == 0
            || self.image.structural_probe.cyan_pixels == 0
        {
            problems.push(format!(
                "structural image screenshot lost decoded image colors: {:?}",
                self.image.structural_probe
            ));
        }
        if self.initial.structural_probe.blue_pixels == 0
            || self.scrolled.structural_probe.blue_pixels == 0
        {
            problems.push(
                "structural screenshots lost wrapped-link decoration in a viewport state".into(),
            );
        }
        if self.initial.structural_probe.hash == self.scrolled.structural_probe.hash {
            problems.push("initial and scrolled structural screenshots are identical".into());
        }
        problems
    }

    pub fn assert_valid(&self) {
        let problems = self.diagnostics();
        assert!(
            problems.is_empty(),
            "Venture visual fixture mismatch:\n- {}\n\n{}",
            problems.join("\n- "),
            self.describe()
        );
    }

    pub fn describe(&self) -> String {
        let elements = self
            .elements()
            .map(|element| format!("#{}={}", element.id, element.rect.concise()))
            .collect::<Vec<_>>()
            .join(", ");
        let links = self
            .geometry
            .links
            .iter()
            .map(|link| {
                format!(
                    "{}=({:.2}, {:.2}) {:.2}x{:.2}",
                    link.url, link.x, link.y, link.width, link.height
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "viewport={:.0}x{:.0}, content_height={:.2}, max_scroll={:.2}, links=[{}], elements=[{}], initial={:?}, image={:?}, scrolled={:?}",
            self.geometry.viewport_width,
            self.geometry.viewport_height,
            self.geometry.content_height,
            self.geometry.max_scroll_y,
            links,
            elements,
            self.initial.structural_probe,
            self.image.structural_probe,
            self.scrolled.structural_probe,
        )
    }

    pub fn write_pngs(&self, output: impl AsRef<Path>) -> Result<(), String> {
        let output = output.as_ref();
        std::fs::create_dir_all(output).map_err(|error| error.to_string())?;
        for (name, pixels) in [
            ("initial-full.png", &self.initial.full),
            ("initial-structural.png", &self.initial.structural),
            ("image-full.png", &self.image.full),
            ("image-structural.png", &self.image.structural),
            ("scrolled-full.png", &self.scrolled.full),
            ("scrolled-structural.png", &self.scrolled.structural),
        ] {
            std::fs::write(output.join(name), encode_png(pixels))
                .map_err(|error| format!("write {name}: {error}"))?;
        }
        Ok(())
    }

    fn elements(&self) -> impl Iterator<Item = &NamedGeometry> {
        self.geometry.elements.iter()
    }

    fn element(&self, id: &str) -> Option<&NamedGeometry> {
        self.elements().find(|element| element.id == id)
    }
}

pub fn fixture_response(origin: &str, requested_url: &str) -> Result<BrowserFetchResponse, String> {
    let origin = origin.trim_end_matches('/');
    let page_url = format!("{origin}{FIXTURE_PATH}");
    let image_url = format!("{origin}{IMAGE_PATH}");
    let stylesheet_url = format!("{origin}{STYLESHEET_PATH}");
    let imported_stylesheet_url = format!("{origin}{IMPORTED_STYLESHEET_PATH}");
    let international_url = format!("{origin}{INTERNATIONAL_FIXTURE_PATH}");
    let flex_url = format!("{origin}{FLEX_FIXTURE_PATH}");
    let grid_url = format!("{origin}{GRID_FIXTURE_PATH}");
    let positioned_url = format!("{origin}{POSITIONED_FIXTURE_PATH}");
    let table_url = format!("{origin}{TABLE_FIXTURE_PATH}");
    let float_url = format!("{origin}{FLOAT_FIXTURE_PATH}");
    let inline_box_url = format!("{origin}{INLINE_BOX_FIXTURE_PATH}");
    let replaced_url = format!("{origin}{REPLACED_FIXTURE_PATH}");
    let generated_url = format!("{origin}{GENERATED_FIXTURE_PATH}");
    let effects_url = format!("{origin}{EFFECTS_FIXTURE_PATH}");
    let backgrounds_url = format!("{origin}{BACKGROUNDS_FIXTURE_PATH}");
    let form_controls_url = format!("{origin}{FORM_CONTROLS_FIXTURE_PATH}");
    let form_groups_url = format!("{origin}{FORM_GROUPS_FIXTURE_PATH}");
    let form_submission_url = format!("{origin}{FORM_SUBMISSION_FIXTURE_PATH}");
    let form_result_url = format!("{origin}{FORM_SUBMISSION_RESULT_PATH}");
    let disclosure_url = format!("{origin}{DISCLOSURE_FIXTURE_PATH}");
    let top_layer_url = format!("{origin}{TOP_LAYER_FIXTURE_PATH}");
    let browsing_context_url = format!("{origin}{BROWSING_CONTEXT_FIXTURE_PATH}");
    let image_map_url = format!("{origin}{IMAGE_MAP_FIXTURE_PATH}");
    match requested_url {
        url if url == page_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == image_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("image/gif".into()),
            checker_gif(),
        )),
        url if url == stylesheet_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/css; charset=utf-8".into()),
            FIXTURE_CSS.as_bytes().to_vec(),
        )),
        url if url == imported_stylesheet_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/css; charset=utf-8".into()),
            IMPORTED_FIXTURE_CSS.as_bytes().to_vec(),
        )),
        url if url == international_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            INTERNATIONAL_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == flex_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            FLEX_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == grid_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            GRID_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == positioned_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            POSITIONED_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == table_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            TABLE_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == float_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            FLOAT_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == inline_box_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            INLINE_BOX_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == replaced_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            REPLACED_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == generated_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            GENERATED_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == effects_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            EFFECTS_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == backgrounds_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            BACKGROUNDS_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == form_controls_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            FORM_CONTROLS_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == form_groups_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            FORM_GROUPS_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == form_submission_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            FORM_SUBMISSION_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == form_result_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            FORM_SUBMISSION_RESULT_HTML.as_bytes().to_vec(),
        )),
        url if url == disclosure_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            DISCLOSURE_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == top_layer_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            TOP_LAYER_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == browsing_context_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            BROWSING_CONTEXT_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == image_map_url => Ok(BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".into()),
            IMAGE_MAP_FIXTURE_HTML.as_bytes().to_vec(),
        )),
        url if url == format!("{origin}{MISSING_IMAGE_PATH}") => {
            Err("intentional visual fixture image failure".into())
        }
        _ => Err(format!(
            "unknown Venture visual fixture URL {requested_url}"
        )),
    }
}

pub fn load_international_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!(
        "{}{INTERNATIONAL_FIXTURE_PATH}",
        origin.trim_end_matches('/')
    );
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_flex_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{FLEX_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_grid_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{GRID_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_positioned_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{POSITIONED_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_table_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{TABLE_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_float_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{FLOAT_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_inline_box_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{INLINE_BOX_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_replaced_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{REPLACED_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_generated_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{GENERATED_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_effects_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{EFFECTS_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_backgrounds_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{BACKGROUNDS_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_form_controls_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, 480.0, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!(
        "{}{FORM_CONTROLS_FIXTURE_PATH}",
        origin.trim_end_matches('/')
    );
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_form_groups_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, 300.0, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{FORM_GROUPS_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_disclosure_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, 240.0, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{DISCLOSURE_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_top_layer_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, 240.0, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{TOP_LAYER_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_browsing_context_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!(
        "{}{BROWSING_CONTEXT_FIXTURE_PATH}",
        origin.trim_end_matches('/')
    );
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_image_map_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let url = format!("{}{IMAGE_MAP_FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&url, &|requested: &str| fixture_response(origin, requested))
        .map_err(|error| error.to_string())
}

pub fn load_fixture_page(origin: &str) -> Result<BrowserPage, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let page_url = format!("{}{FIXTURE_PATH}", origin.trim_end_matches('/'));
    pipeline
        .load(&page_url, &|url: &str| fixture_response(origin, url))
        .map_err(|error| error.to_string())
}

pub fn capture(origin: &str) -> Result<VisualFixtureCapture, String> {
    capture_page_with(load_fixture_page(origin)?, render_fixture_scene)
}

pub fn capture_subresource_lifecycle(origin: &str) -> Result<SubresourceLifecycleCapture, String> {
    let theme = mosaic_html_theme();
    let text = DeterministicText;
    let pipeline = BrowserPagePipeline::new(
        &theme,
        HtmlPaintViewport::new(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, 1.0),
        &text,
        &text,
        &text,
        &text,
    );
    let page_url = format!("{}{FIXTURE_PATH}", origin.trim_end_matches('/'));
    let mut session = BrowserSession::new(&page_url, VIEWPORT_HEIGHT);
    let navigation = session
        .begin_execute(BrowserNavigation::Home, &pipeline, &|url: &str| {
            fixture_response(origin, url)
        })
        .map_err(|error| error.to_string())?;
    let pending = screenshot(
        &session
            .viewport()
            .ok_or_else(|| "fixture navigation did not retain a viewport".to_string())?
            .viewport_scene(),
        render_fixture_scene,
    )?;
    let mut completions = Vec::new();
    let mut requests = navigation.requests.clone();
    while let Some(request) = requests.pop() {
        let completion = request.resolve(&|url: &str| fixture_response(origin, url));
        let update = session.complete_subresource(completion, &pipeline);
        requests.extend(update.requests.iter().rev().cloned());
        completions.push(update);
    }
    let page = session
        .viewport()
        .ok_or_else(|| "fixture completion lost its viewport".to_string())?
        .page()
        .clone();
    Ok(SubresourceLifecycleCapture {
        navigation,
        pending,
        completions,
        completed: capture_page_with(page, render_fixture_scene)?,
    })
}

pub fn capture_page(page: BrowserPage) -> Result<VisualFixtureCapture, String> {
    capture_page_with(page, render_cairo_scene)
}

fn capture_page_with(
    page: BrowserPage,
    render: fn(&PaintScene) -> Result<PixelContainer, String>,
) -> Result<VisualFixtureCapture, String> {
    let geometry = geometry_snapshot(&page);
    let mut viewport = BrowserViewport::new(page, VIEWPORT_HEIGHT);
    let initial = screenshot(&viewport.viewport_scene(), render)?;
    let image_scroll_offset_y = geometry
        .elements
        .iter()
        .find(|element| element.id == "image-row")
        .map(|element| viewport.set_scroll_offset_y(element.rect.y - 16.0))
        .unwrap_or_default();
    let image = screenshot(&viewport.viewport_scene(), render)?;
    let scroll_offset_y = geometry
        .elements
        .iter()
        .find(|element| element.id == "scroll-anchor")
        .map(|element| viewport.set_scroll_offset_y(element.rect.y - 16.0))
        .unwrap_or_else(|| viewport.scroll_command(BrowserScrollCommand::DocumentEnd));
    let scrolled = screenshot(&viewport.viewport_scene(), render)?;
    Ok(VisualFixtureCapture {
        geometry,
        initial,
        image,
        scrolled,
        image_scroll_offset_y,
        scroll_offset_y,
    })
}

fn geometry_snapshot(page: &BrowserPage) -> GeometrySnapshot {
    let mut elements = Vec::new();
    collect_named_geometry(&page.paint.positioned, 0.0, 0.0, &mut elements);
    let content_height = page.paint.scene.height;
    GeometrySnapshot {
        viewport_width: VIEWPORT_WIDTH,
        viewport_height: VIEWPORT_HEIGHT,
        content_height,
        max_scroll_y: (content_height - VIEWPORT_HEIGHT).max(0.0),
        elements,
        links: page.paint.links.clone(),
    }
}

fn collect_named_geometry(
    node: &PositionedNode,
    parent_x: f64,
    parent_y: f64,
    output: &mut Vec<NamedGeometry>,
) {
    let x = parent_x + node.x;
    let y = parent_y + node.y;
    if let Some(id) = node.id.as_deref().and_then(required_id) {
        output.push(NamedGeometry {
            id,
            rect: RectFixture::from_node(node, x, y),
        });
    }
    for child in &node.children {
        collect_named_geometry(child, x, y, output);
    }
}

fn required_id(id: &str) -> Option<&'static str> {
    REQUIRED_ELEMENT_IDS
        .iter()
        .copied()
        .find(|required| *required == id)
}

fn screenshot(
    scene: &PaintScene,
    render: fn(&PaintScene) -> Result<PixelContainer, String>,
) -> Result<ScreenshotSnapshot, String> {
    let full = render(scene)?;
    let mut structural_scene = scene.clone();
    mask_platform_text(&mut structural_scene.instructions);
    let structural = render_cairo_scene(&structural_scene)?;
    Ok(ScreenshotSnapshot {
        full_probe: probe(&full),
        structural_probe: probe(&structural),
        full,
        structural,
    })
}

// Fixture text uses scalar values as glyph IDs to make layout independent
// of host fonts. Only the Linux screenshot adapter lowers those named fixture
// runs to Cairo text at their existing positions. Production glyph runs still
// go through Cairo's strict font-binding check.
fn render_fixture_scene(scene: &PaintScene) -> Result<PixelContainer, String> {
    #[cfg(target_os = "linux")]
    let projected = {
        let mut projected = scene.clone();
        projected.instructions =
            project_fixture_glyphs(std::mem::take(&mut projected.instructions))?;
        projected
    };
    #[cfg(target_os = "linux")]
    let scene = &projected;

    render_cairo_scene(scene)
}

fn render_cairo_scene(scene: &PaintScene) -> Result<PixelContainer, String> {
    paint_vm_cairo::render(scene).map_err(|error| format!("{error:?}"))
}

#[cfg(target_os = "linux")]
fn project_fixture_glyphs(
    instructions: Vec<PaintInstruction>,
) -> Result<Vec<PaintInstruction>, String> {
    use paint_instructions::PaintText;

    let mut projected = Vec::with_capacity(instructions.len());
    for instruction in instructions {
        match instruction {
            PaintInstruction::GlyphRun(run)
                if matches!(
                    run.font_ref.as_str(),
                    "sans" | "sans-rtl" | "sans-cjk" | "sans-symbol"
                ) =>
            {
                for glyph in run.glyphs {
                    let character = char::from_u32(glyph.glyph_id)
                        .filter(|character| *character != '\0')
                        .ok_or_else(|| {
                            format!("invalid scalar in fixture glyph: {}", glyph.glyph_id)
                        })?;
                    projected.push(PaintInstruction::Text(PaintText {
                        base: run.base.clone(),
                        x: glyph.x,
                        y: glyph.y,
                        text: character.to_string(),
                        font_ref: Some("sans".into()),
                        font_size: run.font_size,
                        fill: run.fill.clone(),
                        text_align: None,
                    }));
                }
            }
            PaintInstruction::Group(mut group) => {
                group.children = project_fixture_glyphs(group.children)?;
                projected.push(PaintInstruction::Group(group));
            }
            PaintInstruction::Layer(mut layer) => {
                layer.children = project_fixture_glyphs(layer.children)?;
                projected.push(PaintInstruction::Layer(layer));
            }
            PaintInstruction::Clip(mut clip) => {
                clip.children = project_fixture_glyphs(clip.children)?;
                projected.push(PaintInstruction::Clip(clip));
            }
            other => projected.push(other),
        }
    }
    Ok(projected)
}

fn mask_platform_text(instructions: &mut Vec<PaintInstruction>) {
    instructions.retain_mut(|instruction| match instruction {
        PaintInstruction::Text(_) | PaintInstruction::GlyphRun(_) => false,
        PaintInstruction::Group(group) => {
            mask_platform_text(&mut group.children);
            true
        }
        PaintInstruction::Layer(layer) => {
            mask_platform_text(&mut layer.children);
            true
        }
        PaintInstruction::Clip(clip) => {
            mask_platform_text(&mut clip.children);
            true
        }
        _ => true,
    });
}

fn probe(pixels: &PixelContainer) -> RgbaProbe {
    probe_rgba(pixels.width, pixels.height, &pixels.data)
        .expect("PixelContainer dimensions must match its RGBA storage")
}

/// Summarize a host-rendered RGBA frame with portable visual evidence.
///
/// Native hosts intentionally use their platform text rasterizers, so their
/// acceptance tests compare dimensions and representative color populations
/// instead of carrying backend-specific golden files.
pub fn probe_rgba(width: u32, height: u32, data: &[u8]) -> Result<RgbaProbe, String> {
    let expected_len = width as usize * height as usize * 4;
    if data.len() != expected_len {
        return Err(format!(
            "RGBA frame is {} bytes; expected {expected_len} for {width}x{height}",
            data.len()
        ));
    }
    let mut background_pixels = 0;
    let mut ink_pixels = 0;
    let mut blue_pixels = 0;
    let mut magenta_pixels = 0;
    let mut cyan_pixels = 0;
    for pixel in data.as_chunks::<4>().0 {
        let [r, g, b, a] = [pixel[0], pixel[1], pixel[2], pixel[3]];
        background_pixels += usize::from(a == 255 && r == 192 && g == 192 && b == 192);
        ink_pixels += usize::from(a > 0 && r < 96 && g < 96 && b < 96);
        blue_pixels += usize::from(a > 0 && b > 120 && b > r.saturating_add(40));
        magenta_pixels += usize::from(a == 255 && r > 220 && g < 40 && b > 220);
        cyan_pixels += usize::from(a == 255 && r < 40 && g > 220 && b > 220);
    }
    Ok(RgbaProbe {
        width,
        height,
        hash: fnv1a64(data),
        background_pixels,
        ink_pixels,
        blue_pixels,
        magenta_pixels,
        cyan_pixels,
    })
}

fn checker_gif() -> Vec<u8> {
    let mut pixels = PixelContainer::new(4, 4);
    for y in 0..4 {
        for x in 0..4 {
            let offset = ((y * 4 + x) * 4) as usize;
            let magenta = (x + y) % 2 == 0;
            pixels.data[offset..offset + 4].copy_from_slice(if magenta {
                &[255, 0, 255, 255]
            } else {
                &[0, 255, 255, 255]
            });
        }
    }
    encode_gif(&pixels).expect("fixture dimensions fit GIF")
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    })
}

fn approximately(left: f64, right: f64) -> bool {
    (left - right).abs() <= 0.01
}

fn same_rect(left: &RectFixture, right: &RectFixture) -> bool {
    approximately(left.x, right.x)
        && approximately(left.y, right.y)
        && approximately(left.width, right.width)
        && approximately(left.height, right.height)
}

const BASELINE_CONTENT_HEIGHT: f64 = 620.8;
const BASELINE_ELEMENTS: [(&str, RectFixture); 8] = [
    ("masthead", rect(16.0, 16.0, 208.0, 57.6)),
    ("mixed-inline", rect(16.0, 87.6, 208.0, 78.4)),
    ("image-row", rect(16.0, 178.0, 208.0, 64.8)),
    ("decoded-image", rect(107.0, 178.0, 32.0, 24.0)),
    ("fallback-image", rect(72.0, 210.4, 54.0, 24.0)),
    ("preformatted", rect(16.0, 254.8, 208.0, 62.4)),
    ("scroll-anchor", rect(16.0, 329.2, 208.0, 78.4)),
    ("tail", rect(42.0, 518.0, 156.0, 72.8)),
];
const BASELINE_LINKS: [(&str, RectFixture); 7] = [
    ("/next.html", rect(156.0, 107.2, 35.0, 19.6)),
    ("/next.html", rect(16.0, 126.8, 175.0, 19.6)),
    ("/next.html", rect(16.0, 146.4, 175.0, 19.6)),
    ("/chapter.html", rect(16.0, 329.2, 154.0, 19.6)),
    ("/chapter.html", rect(16.0, 348.8, 154.0, 19.6)),
    ("/chapter.html", rect(16.0, 368.4, 147.0, 19.6)),
    ("/chapter.html", rect(16.0, 388.0, 56.0, 19.6)),
];

const fn rect(x: f64, y: f64, width: f64, height: f64) -> RectFixture {
    RectFixture {
        x,
        y,
        width,
        height,
    }
}

const REQUIRED_ELEMENT_IDS: [&str; 8] = [
    "masthead",
    "mixed-inline",
    "image-row",
    "decoded-image",
    "fallback-image",
    "preformatted",
    "scroll-anchor",
    "tail",
];

#[derive(Clone, Debug)]
pub struct DeterministicFont;

#[derive(Clone, Copy, Debug, Default)]
pub struct DeterministicText;

impl TextMeasurer for DeterministicText {
    fn measure(&self, text: &str, font: &FontSpec, max_width: Option<f64>) -> MeasureResult {
        let width = text.chars().count() as f64 * font.size * 0.5;
        let constrained = max_width.unwrap_or(width).max(font.size * 0.5);
        let lines = (width / constrained).ceil().max(1.0);
        MeasureResult {
            width: width.min(constrained),
            height: lines * font.size * font.line_height,
            baseline: font.size * 0.8,
            line_count: lines as u32,
        }
    }
}

impl FontResolver for DeterministicText {
    type Handle = DeterministicFont;

    fn resolve(&self, query: &FontQuery) -> Result<Self::Handle, FontResolutionError> {
        if query.family_names.is_empty() {
            Err(FontResolutionError::EmptyQuery)
        } else {
            Ok(DeterministicFont)
        }
    }
}

impl FontMetrics for DeterministicText {
    type Handle = DeterministicFont;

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
        "Venture Deterministic".into()
    }
}

impl TextShaper for DeterministicText {
    type Handle = DeterministicFont;

    fn shape(
        &self,
        text: &str,
        _: &Self::Handle,
        size: f32,
        options: &ShapeOptions,
    ) -> Result<ShapedText, ShapingError> {
        let advance = size * 0.5;
        let mut characters: Vec<_> = text.char_indices().collect();
        if options.direction == Direction::Rtl {
            characters.reverse();
        } else if options.direction != Direction::Ltr {
            return Err(ShapingError::UnsupportedDirection(options.direction));
        }
        let mut runs: Vec<ShapedRun> = Vec::new();
        for (cluster, character) in characters {
            let font_ref = deterministic_font_ref(character);
            let glyph = Glyph {
                glyph_id: character as u32,
                cluster: cluster as u32,
                x_advance: advance,
                y_advance: 0.0,
                x_offset: 0.0,
                y_offset: 0.0,
            };
            if let Some(run) = runs.last_mut().filter(|run| run.font_ref == font_ref) {
                run.glyphs.push(glyph);
                run.x_advance_total += advance;
            } else {
                runs.push(ShapedRun {
                    x_advance_total: advance,
                    glyphs: vec![glyph],
                    font_ref: font_ref.into(),
                });
            }
        }
        Ok(ShapedText { runs })
    }

    fn font_ref(&self, _: &Self::Handle) -> String {
        "sans".into()
    }
}

fn deterministic_font_ref(character: char) -> &'static str {
    match character as u32 {
        0x0590..=0x08ff => "sans-rtl",
        0x2e80..=0x9fff | 0x20000..=0x323af => "sans-cjk",
        0x1f000..=0x1faff | 0x2192 => "sans-symbol",
        _ => "sans",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_ir::Content;

    fn find_node<'a>(node: &'a PositionedNode, id: &str) -> Option<(&'a PositionedNode, f64, f64)> {
        let mut stack = vec![(node, 0.0, 0.0)];
        while let Some((node, parent_x, parent_y)) = stack.pop() {
            let x = parent_x + node.x;
            let y = parent_y + node.y;
            if node.id.as_deref() == Some(id) {
                return Some((node, x, y));
            }
            for child in node.children.iter().rev() {
                stack.push((child, x, y));
            }
        }
        None
    }

    fn contains_instruction(
        instructions: &[PaintInstruction],
        predicate: &impl Fn(&PaintInstruction) -> bool,
    ) -> bool {
        instructions.iter().any(|instruction| {
            predicate(instruction)
                || match instruction {
                    PaintInstruction::Group(group) => {
                        contains_instruction(&group.children, predicate)
                    }
                    PaintInstruction::Clip(clip) => contains_instruction(&clip.children, predicate),
                    PaintInstruction::Layer(layer) => {
                        contains_instruction(&layer.children, predicate)
                    }
                    _ => false,
                }
        })
    }

    #[test]
    fn representative_page_captures_initial_and_scrolled_visuals() {
        let capture = capture("http://venture.test").expect("capture fixture");
        capture.assert_valid();
        eprintln!("{}", capture.describe());
    }

    #[test]
    fn form_controls_keep_intrinsics_across_layout_contexts_and_cairo() {
        let page = load_form_controls_page("http://venture.test").expect("control fixture");
        assert_eq!(page.paint.controls.len(), 17);
        let widths = [
            "normal-control",
            "flex-control",
            "grid-control",
            "table-control",
            "float-control",
        ]
        .map(|id| find_node(&page.paint.positioned, id).unwrap().0.width);
        assert!(
            widths
                .windows(2)
                .all(|pair| (pair[0] - pair[1]).abs() < 0.01),
            "control widths differed by formatting context: {widths:?}"
        );
        assert_eq!(
            page.paint
                .controls
                .iter()
                .find(|control| control.key == "control:6:id:select-control")
                .map(|control| control.kind.name()),
            Some("select")
        );
        assert!(page
            .paint
            .controls
            .iter()
            .find(|control| control.key == "control:8:id:disabled-control")
            .is_some_and(|control| control.disabled));
        assert_eq!(
            page.paint
                .controls
                .iter()
                .skip(10)
                .map(|control| control.kind.name())
                .collect::<Vec<_>>(),
            vec![
                "date",
                "month",
                "week",
                "time",
                "datetime-local",
                "color",
                "file"
            ]
        );
        let pixels = render_fixture_scene(&page.paint.scene).expect("control fixture cairo");
        assert_eq!((pixels.width, pixels.height), (VIEWPORT_WIDTH as u32, 504));
        assert!(pixels.data.iter().any(|channel| *channel != 0));
    }

    #[test]
    fn form_groups_share_label_hits_and_effective_disabledness() {
        let page = load_form_groups_page("http://venture.test").expect("form-group fixture");
        let controls =
            venture_browser_core::BrowserControlModel::from_render_tree(&page.render_tree);
        assert!(controls
            .control("control:2:id:legend-control")
            .is_some_and(|control| !control.disabled));
        assert!(controls
            .control("control:3:id:blocked-control")
            .is_some_and(|control| control.disabled));

        let labels = page
            .paint
            .controls
            .iter()
            .filter(|region| region.label_activation)
            .collect::<Vec<_>>();
        assert_eq!(labels.len(), 4);
        assert!(labels
            .iter()
            .any(|region| region.key == "control:0:id:query-control"));
        assert!(labels
            .iter()
            .any(|region| region.key == "control:1:id:check-control"));
        assert!(labels
            .iter()
            .any(|region| { region.key == "control:3:id:blocked-control" && region.disabled }));
    }

    #[test]
    fn positioned_fixture_shares_geometry_clips_and_scroll_behavior() {
        let page = load_positioned_page("http://venture.test").expect("positioned fixture");
        let (stage, stage_x, _) = find_node(&page.paint.positioned, "clip-stage").unwrap();
        let clipped = page
            .paint
            .links
            .iter()
            .find(|region| region.url.ends_with("clip.html"))
            .unwrap();
        assert!(clipped.x + clipped.width <= stage_x + stage.width);
        let fixed = page
            .paint
            .links
            .iter()
            .find(|region| region.fixed && region.url.ends_with("fixed.html"))
            .unwrap()
            .clone();
        assert!(contains_instruction(
            &page.paint.scene.instructions,
            &|instruction| { matches!(instruction, PaintInstruction::Clip(_)) }
        ));

        let mut viewport = BrowserViewport::new(page, VIEWPORT_HEIGHT);
        viewport.scroll_command(BrowserScrollCommand::DocumentEnd);
        assert_eq!(
            viewport
                .hit_test_link(fixed.x + fixed.width / 2.0, fixed.y + fixed.height / 2.0)
                .map(|region| region.url.as_str()),
            Some(fixed.url.as_str())
        );
        let scene = viewport.viewport_scene();
        assert!(scene.instructions.iter().any(|instruction| {
            matches!(instruction, PaintInstruction::Group(group) if group.base.metadata.as_ref().and_then(|metadata| metadata.get("layout.position")).is_some_and(|value| value == "fixed"))
        }));
        assert!(contains_instruction(&scene.instructions, &|instruction| {
            matches!(instruction, PaintInstruction::Group(group) if group.base.metadata.as_ref().and_then(|metadata| metadata.get("layout.position")).is_some_and(|value| value == "sticky") && group.transform.is_some_and(|transform| transform[5] > 0.0))
        }));
    }

    #[test]
    fn representative_page_captures_incremental_subresource_repaints() {
        let capture = capture_subresource_lifecycle("http://venture.test")
            .expect("capture incremental fixture");
        assert_eq!(
            capture
                .navigation
                .requests
                .iter()
                .map(|request| request.url.as_str())
                .collect::<Vec<_>>(),
            vec![
                "http://venture.test/fixture.css",
                "http://venture.test/checker.gif",
                "http://venture.test/missing.gif"
            ]
        );
        assert!(capture.navigation.cancelled.is_empty());
        assert_eq!(
            capture
                .completions
                .iter()
                .map(|completion| completion.pending_count)
                .collect::<Vec<_>>(),
            vec![2, 1, 1, 0],
            "reverse delivery must still converge deterministically"
        );
        assert_eq!(capture.pending.full_probe.magenta_pixels, 0);
        assert_eq!(capture.pending.full_probe.cyan_pixels, 0);
        assert!(capture.completed.image.full_probe.magenta_pixels > 0);
        assert!(capture.completed.image.full_probe.cyan_pixels > 0);
        capture.completed.assert_valid();
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn representative_page_keeps_decoded_images_in_the_metal_command_stream() {
        let page = load_fixture_page("http://venture.test").expect("fixture page");
        let mut viewport = BrowserViewport::new(page, VIEWPORT_HEIGHT);
        viewport.set_scroll_offset_y(154.0);

        let pixels = paint_metal::render(&viewport.viewport_scene());
        let evidence = probe(&pixels);

        assert_eq!(
            (evidence.width, evidence.height),
            (VIEWPORT_WIDTH as u32, VIEWPORT_HEIGHT as u32)
        );
        assert!(evidence.magenta_pixels > 0, "{evidence:?}");
        assert!(evidence.cyan_pixels > 0, "{evidence:?}");
        assert!(evidence.ink_pixels > 0, "{evidence:?}");
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn isolated_gpu_layers_match_the_shared_visual_oracle_on_metal() {
        let pixels = paint_metal::render(&isolated_gpu_layer_scene());
        assert_isolated_gpu_layer_pixels(&pixels).expect("Metal isolated layer fixture");
    }

    #[test]
    fn isolated_gpu_layer_fixture_keeps_explicit_layer_semantics() {
        let scene = isolated_gpu_layer_scene();
        assert_eq!(scene.instructions.len(), 3);
        let PaintInstruction::Layer(layer) = &scene.instructions[1] else {
            panic!("second instruction must be the overlap layer");
        };
        assert_eq!(layer.children.len(), 2);
        assert_eq!(layer.opacity, Some(0.5));
        assert_eq!(layer.blend_mode, Some(BlendMode::Multiply));
    }

    #[test]
    fn fixture_router_serves_html_image_and_intentional_failure() {
        let origin = "http://venture.test";
        let page = fixture_response(origin, "http://venture.test/visual.html").unwrap();
        assert_eq!(page.status, 200);
        assert_eq!(page.body, FIXTURE_HTML.as_bytes());
        let image = fixture_response(origin, "http://venture.test/checker.gif").unwrap();
        assert_eq!(image.media_type.as_deref(), Some("image/gif"));
        let stylesheet = fixture_response(origin, "http://venture.test/fixture.css").unwrap();
        assert_eq!(
            stylesheet.media_type.as_deref(),
            Some("text/css; charset=utf-8")
        );
        assert_eq!(stylesheet.body, FIXTURE_CSS.as_bytes());
        let imported = fixture_response(origin, "http://venture.test/fixture-base.css").unwrap();
        assert_eq!(imported.body, IMPORTED_FIXTURE_CSS.as_bytes());
        assert!(fixture_response(origin, "http://venture.test/missing.gif").is_err());
    }

    #[test]
    fn disclosure_fixture_keeps_closed_content_out_of_geometry() {
        let page = load_disclosure_page("http://venture.test").expect("disclosure fixture page");
        assert_eq!(page.paint.disclosures.len(), 3);
        assert_eq!(page.paint.disclosures[0].key, "disclosure:id:shipping");
        assert!(!page.paint.disclosures[0].open);
        assert!(page.paint.disclosures[1].open);
        assert!(find_positioned_id(&page.paint.positioned, "shipping").is_some());
        assert!(find_positioned_id(&page.paint.positioned, "billing").is_some());
        assert!(find_positioned_id(&page.paint.positioned, "generated").is_some());
    }

    #[test]
    fn top_layer_fixture_keeps_dialog_and_popover_above_document_content() {
        let page = load_top_layer_page("http://venture.test").expect("top-layer fixture page");
        assert_eq!(page.paint.top_layers.len(), 1);
        assert_eq!(page.paint.top_layers[0].key, "top-layer:id:confirm");
        assert!(page.paint.top_layers[0].modal);
        assert!(page.paint.top_layers.iter().all(|surface| surface.fixed));
        assert!(find_positioned_id(&page.paint.positioned, "confirm").is_some());
    }

    #[test]
    fn image_map_fixture_keeps_shapes_order_and_accessible_names_host_neutral() {
        let page = load_image_map_page("http://venture.test").expect("image-map fixture page");
        let regions = page
            .paint
            .links
            .iter()
            .filter(|link| link.image_map_order.is_some())
            .collect::<Vec<_>>();
        assert_eq!(regions.len(), 4);
        assert_eq!(
            regions
                .iter()
                .filter_map(|region| region.accessible_name.as_deref())
                .collect::<Vec<_>>(),
            vec!["Elsewhere", "Studio", "Courtyard", "Library"]
        );
        let library = regions
            .iter()
            .find(|region| region.accessible_name.as_deref() == Some("Library"))
            .unwrap();
        assert!(library.shape.is_some());
        assert_eq!(library.effective_target, None);
        let studio = regions
            .iter()
            .find(|region| region.accessible_name.as_deref() == Some("Studio"))
            .unwrap();
        assert_eq!(studio.effective_target.as_deref(), Some("_blank"));
    }

    #[test]
    fn flex_fixture_converges_geometry_and_paint_for_every_host() {
        let page = load_flex_page("http://venture.test").expect("flex fixture page");
        let deck = find_positioned_id(&page.paint.positioned, "flex-deck").expect("flex deck");
        assert_eq!(deck.children.len(), 3);
        assert_eq!(deck.children[0].id.as_deref(), Some("flex-b"));
        assert_eq!(deck.children[1].id.as_deref(), Some("flex-c"));
        assert_eq!(deck.children[2].id.as_deref(), Some("flex-a"));
        assert_eq!((deck.children[0].x, deck.children[0].y), (0.0, 0.0));
        assert_eq!((deck.children[1].x, deck.children[1].y), (110.0, 0.0));
        assert_eq!((deck.children[2].x, deck.children[2].y), (0.0, 80.0));
        assert!(!page.paint.scene.instructions.is_empty());
    }

    #[test]
    fn grid_fixture_converges_geometry_and_paint_for_every_host() {
        let page = load_grid_page("http://venture.test").expect("grid fixture page");
        let deck = find_positioned_id(&page.paint.positioned, "grid-deck").expect("grid deck");
        assert_eq!(deck.children.len(), 3);
        assert_eq!(deck.children[0].id.as_deref(), Some("grid-side"));
        assert_eq!(deck.children[1].id.as_deref(), Some("grid-head"));
        assert_eq!(deck.children[2].id.as_deref(), Some("grid-main"));
        assert_eq!((deck.children[0].x, deck.children[0].y), (160.0, 0.0));
        assert_eq!((deck.children[1].x, deck.children[1].y), (0.0, 0.0));
        assert_eq!((deck.children[2].x, deck.children[2].y), (0.0, 40.0));
        assert_eq!(
            (deck.children[0].width, deck.children[0].height),
            (80.0, 100.0)
        );
        assert_eq!(
            (deck.children[2].width, deck.children[2].height),
            (150.0, 60.0)
        );
        assert!(!page.paint.scene.instructions.is_empty());
    }

    #[test]
    fn table_fixture_converges_sections_spans_geometry_and_paint_for_every_host() {
        let page = load_table_page("http://venture.test").expect("table fixture page");
        let deck = find_positioned_id(&page.paint.positioned, "table-deck").expect("table deck");
        assert_eq!(deck.width, 224.0);
        assert_eq!(deck.children[0].id.as_deref(), Some("table-head"));
        assert_eq!(deck.children[1].id.as_deref(), Some("table-body-a"));
        assert_eq!(deck.children[2].id.as_deref(), Some("table-body-b"));
        assert_eq!(deck.children[3].id.as_deref(), Some("table-foot"));
        assert_eq!(deck.children[4].id.as_deref(), Some("table-caption"));
        assert_eq!(deck.children[0].children[0].width, 70.0);
        assert_eq!(deck.children[0].children[1].x, 78.0);
        assert!(deck.children[1].children[0].height > deck.children[1].height);
        assert_eq!(deck.children[2].children[0].x, 78.0);
        assert_eq!(deck.children[3].children[0].width, 216.0);
        assert!(!page.paint.scene.instructions.is_empty());
    }

    #[test]
    fn float_fixture_converges_exclusions_clearance_and_paint_for_every_host() {
        let page = load_float_page("http://venture.test").expect("float fixture page");
        let stage = find_positioned_id(&page.paint.positioned, "float-stage").expect("float stage");
        let left = find_positioned_id(stage, "float-left").expect("left float");
        let right = find_positioned_id(stage, "float-right").expect("right float");
        let flow = find_positioned_id(stage, "float-flow").expect("flow block");
        let clear = find_positioned_id(stage, "float-clear").expect("clear block");
        let auto = find_positioned_id(stage, "float-auto").expect("auto float");
        assert_eq!((left.x, left.y, left.width), (0.0, 0.0, 72.0));
        assert_eq!(
            (right.x, right.y, right.width),
            (stage.width - 52.0, 0.0, 52.0)
        );
        assert!(flow.x >= 72.0);
        assert!(flow.x + flow.width <= stage.width - 52.0);
        assert!(clear.y >= 48.0);
        assert!(auto.width < stage.width);
        assert!(!page.paint.scene.instructions.is_empty());
    }

    #[test]
    fn inline_box_fixture_converges_fragment_edges_paint_and_hit_regions() {
        let page = load_inline_box_page("http://venture.test").expect("inline box fixture page");
        let mut sliced = Vec::new();
        let mut cloned = Vec::new();
        collect_positioned_href(&page.paint.positioned, "slice.html", &mut sliced);
        collect_positioned_href(&page.paint.positioned, "clone.html", &mut cloned);
        assert!(sliced.len() >= 2);
        assert!(cloned.len() >= 2);
        assert!(sliced.windows(2).all(|pair| pair[0].y < pair[1].y));
        assert!(cloned.iter().all(|fragment| fragment.width > 10.0));
        assert_eq!(
            page.paint
                .links
                .iter()
                .filter(|link| link.url.ends_with("slice.html"))
                .count(),
            sliced.len()
        );
        assert_eq!(
            page.paint
                .links
                .iter()
                .filter(|link| link.url.ends_with("clone.html"))
                .count(),
            cloned.len()
        );
        assert!(!page.paint.scene.instructions.is_empty());
    }

    #[test]
    fn replaced_fixture_converges_decoded_intrinsics_and_cover_fit() {
        let page = load_replaced_page("http://venture.test").expect("replaced fixture page");
        let intrinsic = find_positioned_id(&page.paint.positioned, "intrinsic-image").unwrap();
        let cover = find_positioned_id(&page.paint.positioned, "cover-image").unwrap();
        assert_eq!((intrinsic.width, intrinsic.height), (4.0, 4.0));
        assert_eq!((cover.width, cover.height), (80.0, 40.0));
        assert!(has_clip_with_image(
            &page.paint.scene.instructions,
            80.0,
            40.0
        ));
    }

    #[test]
    fn generated_fixture_converges_counters_markers_paint_and_semantics() {
        let page = load_generated_page("http://venture.test").expect("generated fixture page");
        let heading = find_positioned_id(&page.paint.positioned, "generated-heading").unwrap();
        let outside = find_positioned_id(&page.paint.positioned, "outside").unwrap();
        let inside = find_positioned_id(&page.paint.positioned, "inside").unwrap();
        let link = find_positioned_id(&page.paint.positioned, "generated-link").unwrap();
        assert_eq!(positioned_text(heading), "Chapter I: Atlas -Layout /");
        assert_eq!(positioned_text(outside), "C.Outside marker");
        assert_eq!(positioned_text(inside), "G. Inside marker");
        assert!(outside.children[0].x < outside.children[1].x);
        assert!(inside.children[0].x <= inside.children[1].x);
        assert!(outside.children[0].id.is_none() && inside.children[0].id.is_none());
        assert_eq!(positioned_text(link), "Open page");
        assert!(page
            .paint
            .links
            .iter()
            .any(|region| region.url.ends_with("generated-next.html") && region.width > 40.0));
        assert!(!page.paint.scene.instructions.is_empty());
    }

    #[test]
    fn effects_fixture_converges_layers_rounding_and_transformed_hit_regions() {
        let page = load_effects_page("http://venture.test").expect("effects fixture page");
        let (_, link_x, link_y) = find_node(&page.paint.positioned, "effect-link").unwrap();
        let link = page
            .paint
            .links
            .iter()
            .find(|region| region.url.ends_with("effect-next.html"))
            .unwrap();
        assert_ne!((link.x, link.y), (link_x, link_y));
        assert!(contains_instruction(
            &page.paint.scene.instructions,
            &|instruction| matches!(
                instruction,
                PaintInstruction::Layer(layer)
                    if layer.opacity == Some(0.7)
                        && layer.blend_mode == Some(BlendMode::Multiply)
                        && layer.transform.is_some()
                        && layer.filters.as_ref().is_some_and(|filters| filters.len() == 2)
            )
        ));
        assert!(contains_instruction(
            &page.paint.scene.instructions,
            &|instruction| matches!(
                instruction,
                PaintInstruction::Path(path)
                    if path.commands.iter().any(|command| matches!(
                        command,
                        paint_instructions::PathCommand::CubicTo { .. }
                    ))
            )
        ));
    }

    #[test]
    fn backgrounds_fixture_converges_gradients_boxes_and_elliptical_corners() {
        let page = load_backgrounds_page("http://venture.test").expect("background fixture page");
        let gradients = page
            .paint
            .scene
            .instructions
            .iter()
            .filter(|instruction| matches!(instruction, PaintInstruction::Gradient(_)))
            .count();
        assert_eq!(gradients, 5, "repeat-x must emit four radial tiles");
        assert!(page.paint.scene.instructions.iter().any(|instruction| {
            matches!(instruction, PaintInstruction::Path(path) if path.commands.iter().any(|command| matches!(command, paint_instructions::PathCommand::CubicTo { .. })))
        }));
        assert!(contains_instruction(
            &page.paint.scene.instructions,
            &|instruction| matches!(instruction, PaintInstruction::Clip(clip) if clip.path.is_some())
        ));
        assert!(contains_instruction(
            &page.paint.scene.instructions,
            &|instruction| {
                matches!(instruction, PaintInstruction::Image(image) if matches!(image.src, paint_instructions::ImageSrc::Pixels(_)))
            }
        ));
    }

    #[test]
    fn international_page_converges_direction_wrap_and_font_fallback() {
        let page = load_international_page("http://venture.test").expect("international page");
        for id in [
            "international-title",
            "rtl-run",
            "bidi-controls",
            "cjk-wrap",
            "thai-wrap",
            "lao-wrap",
            "khmer-wrap",
            "cluster-run",
        ] {
            assert!(
                find_positioned_id(&page.paint.positioned, id).is_some(),
                "missing #{id}"
            );
        }
        let cjk = find_positioned_id(&page.paint.positioned, "cjk-wrap").unwrap();
        assert!(cjk.height > 14.0 * 1.4, "CJK fixture should wrap: {cjk:?}");
        for id in ["thai-wrap", "lao-wrap", "khmer-wrap"] {
            let complex = find_positioned_id(&page.paint.positioned, id).unwrap();
            assert!(
                complex.height > 14.0 * 1.4,
                "dictionary-segmented fixture #{id} should wrap: {complex:?}"
            );
        }

        let font_refs: std::collections::HashSet<_> = page
            .paint
            .scene
            .instructions
            .iter()
            .filter_map(|instruction| match instruction {
                PaintInstruction::GlyphRun(run) => Some(run.font_ref.as_str()),
                _ => None,
            })
            .collect();
        assert!(font_refs.contains("sans-rtl"));
        assert!(font_refs.contains("sans-cjk"));
        assert!(font_refs.contains("sans-symbol"));
    }

    fn positioned_text(node: &PositionedNode) -> String {
        let mut value = match &node.content {
            Some(Content::Text(text)) => text.value.clone(),
            _ => String::new(),
        };
        for child in &node.children {
            value.push_str(&positioned_text(child));
        }
        value
    }

    fn find_positioned_id<'a>(node: &'a PositionedNode, id: &str) -> Option<&'a PositionedNode> {
        if node.id.as_deref() == Some(id) {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| find_positioned_id(child, id))
    }

    fn collect_positioned_href<'a>(
        node: &'a PositionedNode,
        href: &str,
        matches: &mut Vec<&'a PositionedNode>,
    ) {
        let node_href = node.ext.get("html").and_then(|value| match value {
            layout_ir::ExtValue::Map(values) => match values.get("href") {
                Some(layout_ir::ExtValue::Str(value)) => Some(value.as_str()),
                _ => None,
            },
            _ => None,
        });
        if node_href.is_some_and(|value| value.ends_with(href)) {
            matches.push(node);
        }
        for child in &node.children {
            collect_positioned_href(child, href, matches);
        }
    }

    fn has_clip_with_image(instructions: &[PaintInstruction], width: f64, height: f64) -> bool {
        instructions.iter().any(|instruction| match instruction {
            PaintInstruction::Clip(clip) => {
                (clip.width, clip.height) == (width, height)
                    && clip
                        .children
                        .iter()
                        .any(|child| matches!(child, PaintInstruction::Image(_)))
            }
            PaintInstruction::Group(group) => has_clip_with_image(&group.children, width, height),
            PaintInstruction::Layer(layer) => has_clip_with_image(&layer.children, width, height),
            _ => false,
        })
    }

    #[test]
    fn rgba_probe_rejects_malformed_host_frames() {
        assert!(probe_rgba(2, 2, &[0; 15]).is_err());
        assert_eq!(
            probe_rgba(1, 1, &[255, 0, 255, 255])
                .unwrap()
                .magenta_pixels,
            1
        );
    }
}
