//! Convert [`BrowserRenderTree`] values from `html-parser` into the shared
//! [`LayoutNode`] intermediate representation.
//!
//! This crate is deliberately a front-end adapter. Parsing stays in
//! `html-parser`; geometry stays in layout engines such as `layout-block`; and
//! painting stays in `layout-to-paint`.

use std::cmp::Ordering;
use std::collections::HashMap;

use browser_form_controls::{control_key, project_control};
use coding_adventures_css_parser::create_css_parser;
use coding_adventures_html_parser::{BrowserRenderNode, BrowserRenderTree};
use layout_backgrounds::{
    BackgroundBox, BackgroundColor, BackgroundLayer, BackgroundRepeat, BackgroundSize,
    BackgroundSource, BackgroundStyle, BoxEdges, CornerRadius, GradientStop, LengthPercent,
};
use layout_controls::{ControlAppearance, ControlKind};
use layout_effects::{
    multiply, rotation, scale, translation, EffectBlendMode, EffectColor, EffectFilter,
    EffectStyle, OriginComponent, Transform2D, TransformOrigin, IDENTITY,
};
use layout_flexbox::{
    flex_ext, AlignContent, AlignItems, AlignSelf, FlexBasis, FlexContainerStyle, FlexDirection,
    FlexItemStyle, FlexWrap, JustifyContent,
};
use layout_float::{float_ext, Clear, FloatSide, FloatStyle};
use layout_generated::{
    evaluate_content, format_marker, generated_ext, ContentPart, CounterChange, CounterContext,
    CounterStyle, GeneratedKind, MarkerPosition,
};
use layout_grid::{
    grid_ext, GridAlignment, GridAutoFlow, GridContainerStyle, GridContentAlignment, GridItemStyle,
    GridSelfAlignment, GridTrack,
};
use layout_inline_box::{inline_box_ext, BoxDecorationBreak};
use layout_ir::{
    color_black, edges_all, edges_xy, font_bold, font_italic, font_spec, rgb, Color, Content,
    Edges, ExtValue, FontSpec, ImageContent, ImageFit, LayoutNode, SizeValue, TextAlign,
    TextContent, TextDecoration,
};
use layout_positioned::{positioned_ext, Overflow, Position, PositionedStyle};
use layout_replaced::replaced_ext;
use layout_table::{
    table_ext, BorderCollapse, CaptionSide, TableContainerStyle, TableItemStyle, TableLayout,
    VerticalAlign,
};
use lexer::token::TokenType;
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

pub const VERSION: &str = "0.7.0";

/// A parsed author stylesheet ready for deterministic cascade evaluation.
///
/// CSS syntax is validated by the shared grammar-backed parser. This adapter
/// only performs the semantic projection needed by HTML layout; hosts never
/// parse selectors or declarations themselves.
#[derive(Clone, Debug, PartialEq)]
pub struct HtmlAuthorStylesheet {
    rules: Vec<StyleRule>,
    imports: Vec<HtmlStylesheetImport>,
}

/// One grammar-validated `@import`, still independent from fetch policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HtmlStylesheetImport {
    pub href: String,
    pub media: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HtmlStyleError {
    pub message: String,
}

impl std::fmt::Display for HtmlStyleError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for HtmlStyleError {}

impl HtmlAuthorStylesheet {
    pub fn parse(source: &str) -> Result<Self, HtmlStyleError> {
        let ast = create_css_parser(source)
            .parse()
            .map_err(|error| HtmlStyleError {
                message: error.to_string(),
            })?;
        let mut rules = Vec::new();
        collect_style_rules(&ast, &[], &mut rules);
        let mut imports = Vec::new();
        collect_stylesheet_imports(&ast, &mut imports);
        Ok(Self { rules, imports })
    }

    pub fn imports(&self) -> &[HtmlStylesheetImport] {
        &self.imports
    }
}

/// Reusable UA/author cascade input consumed by HTML layout and paint.
#[derive(Clone, Debug, PartialEq)]
pub struct HtmlStyleContext {
    pub theme: HtmlTheme,
    pub author_stylesheets: Vec<HtmlAuthorStylesheet>,
    pub viewport_width: f64,
    pub viewport_height: f64,
    pub image_intrinsics: HashMap<String, (f64, f64)>,
}

impl HtmlStyleContext {
    pub fn new(theme: HtmlTheme) -> Self {
        Self {
            theme,
            author_stylesheets: Vec::new(),
            viewport_width: 800.0,
            viewport_height: 600.0,
            image_intrinsics: HashMap::new(),
        }
    }

    pub fn with_viewport(mut self, width: f64, height: f64) -> Self {
        self.viewport_width = finite_non_negative(width);
        self.viewport_height = finite_non_negative(height);
        self
    }

    pub fn with_image_intrinsics(
        mut self,
        values: impl IntoIterator<Item = (String, f64, f64)>,
    ) -> Self {
        self.image_intrinsics = values
            .into_iter()
            .filter_map(|(url, width, height)| {
                (width.is_finite() && width > 0.0 && height.is_finite() && height > 0.0)
                    .then_some((url, (width, height)))
            })
            .collect();
        self
    }

    pub fn with_author_stylesheets(
        theme: HtmlTheme,
        sources: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self, HtmlStyleError> {
        let author_stylesheets = sources
            .into_iter()
            .map(|source| HtmlAuthorStylesheet::parse(source.as_ref()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            theme,
            author_stylesheets,
            viewport_width: 800.0,
            viewport_height: 600.0,
            image_intrinsics: HashMap::new(),
        })
    }
}

/// The resolved visual values at the layout boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct HtmlComputedStyle {
    pub font: FontSpec,
    pub color: Color,
    pub decoration: Option<TextDecoration>,
    pub display: Option<String>,
    pub background: Option<Color>,
    pub width: Option<f64>,
    pub width_percent: Option<f64>,
    pub width_auto: bool,
    pub height: Option<f64>,
    pub min_width: Option<f64>,
    pub max_width: Option<f64>,
    pub min_height: Option<f64>,
    pub max_height: Option<f64>,
    pub margin: Option<Edges>,
    pub padding: Option<Edges>,
    pub margin_auto: [bool; 4],
    pub border_width: Edges,
    pub border_color: [Option<Color>; 4],
    pub border_style: [String; 4],
    pub corner_radius: Option<f64>,
    pub box_sizing: String,
    pub text_align: TextAlign,
    pub white_space: String,
    pub box_decoration_break: BoxDecorationBreak,
    pub aspect_ratio: Option<f64>,
    pub object_fit: ImageFit,
    pub appearance: ControlAppearance,
    pub float: FloatStyle,
    pub flex_container: FlexContainerStyle,
    pub flex_item: FlexItemStyle,
    pub grid_container: GridContainerStyle,
    pub grid_item: GridItemStyle,
    pub table_container: TableContainerStyle,
    pub table_item: TableItemStyle,
    pub positioned: PositionedStyle,
    pub effects: EffectStyle,
    pub box_shadow: Option<EffectFilter>,
    pub text_shadow: Option<EffectFilter>,
    pub background_properties: HashMap<String, Vec<String>>,
    pub generated_content: Option<Vec<ContentPart>>,
    pub list_style_type: Option<CounterStyle>,
    pub list_style_position: MarkerPosition,
    pub counter_reset: Vec<CounterChange>,
    pub counter_set: Vec<CounterChange>,
    pub counter_increment: Vec<CounterChange>,
    pub custom_properties: HashMap<String, Vec<String>>,
}

/// Fully resolved visual defaults applied before a future CSS cascade exists.
#[derive(Clone, Debug, PartialEq)]
pub struct HtmlTheme {
    pub body_font: FontSpec,
    pub heading_fonts: [FontSpec; 6],
    pub code_font: FontSpec,
    pub text_color: Color,
    pub heading_color: Color,
    pub link_color: Color,
    pub visited_link_color: Color,
    pub link_decoration: Option<TextDecoration>,
    pub page_background: Color,
    pub page_padding: f64,
    pub block_spacing: f64,
    pub heading_spacing: f64,
}

/// The recognizable defaults used by Mosaic-era HTML documents.
pub fn mosaic_html_theme() -> HtmlTheme {
    HtmlTheme {
        body_font: FontSpec {
            line_height: 1.4,
            ..font_spec("Times New Roman", 14.0)
        },
        heading_fonts: [
            font_bold(font_spec("Times New Roman", 24.0)),
            font_bold(font_spec("Times New Roman", 20.0)),
            font_bold(font_spec("Times New Roman", 18.0)),
            font_bold(font_spec("Times New Roman", 16.0)),
            font_bold(font_spec("Times New Roman", 14.0)),
            font_bold(font_spec("Times New Roman", 12.0)),
        ],
        code_font: font_spec("Courier New", 13.0),
        text_color: color_black(),
        heading_color: color_black(),
        link_color: rgb(0, 0, 238),
        visited_link_color: rgb(85, 26, 139),
        link_decoration: Some(TextDecoration::underline()),
        page_background: rgb(192, 192, 192),
        page_padding: 16.0,
        block_spacing: 12.0,
        heading_spacing: 12.0,
    }
}

/// Evaluate the shared screen-media profile for a concrete logical viewport.
/// Loading and cascade callers use this same function so inactive resources
/// and inactive rules cannot disagree.
pub fn html_media_query_applies(media: Option<&str>, width: f64, height: f64) -> bool {
    let Some(media) = media.map(str::trim).filter(|media| !media.is_empty()) else {
        return true;
    };
    media_query_list_applies(&[media.to_string()], width, height)
}

/// Convert a browser render tree into a shared layout tree.
///
/// The returned root fills the available width, wraps its content height, and
/// carries the theme's page background in the `paint` extension namespace.
pub fn html_render_tree_to_layout(
    render_tree: &BrowserRenderTree,
    theme: &HtmlTheme,
) -> LayoutNode {
    html_render_tree_to_layout_with_link_state(render_tree, theme, &never_visited)
}

/// Convert a browser render tree while resolving session-owned link state.
///
/// The callback is intentionally narrower than browser history: HTML layout
/// receives only a resolved URL and a visited answer, so navigation policy and
/// storage remain reusable and independent from layout.
pub fn html_render_tree_to_layout_with_link_state<F>(
    render_tree: &BrowserRenderTree,
    theme: &HtmlTheme,
    is_visited: &F,
) -> LayoutNode
where
    F: Fn(&str) -> bool + ?Sized,
{
    html_render_tree_to_layout_with_style_context(
        render_tree,
        &HtmlStyleContext::new(theme.clone()),
        is_visited,
    )
}

/// Convert HTML through the reusable UA/author computed-style boundary.
pub fn html_render_tree_to_layout_with_style_context<F>(
    render_tree: &BrowserRenderTree,
    context: &HtmlStyleContext,
    is_visited: &F,
) -> LayoutNode
where
    F: Fn(&str) -> bool + ?Sized,
{
    let theme = &context.theme;
    let style = root_computed_style(context);
    let ancestors = Vec::new();
    let mut state = ConversionState {
        image_maps: collect_image_maps(&render_tree.children),
        ..ConversionState::default()
    };
    let _root_counter_scope = state
        .counters
        .enter(&style.counter_reset, &style.counter_set);
    state.counters.increment(&style.counter_increment);
    let mut children = convert_children(
        &render_tree.children,
        context,
        &style,
        &ancestors,
        &mut state,
        is_visited,
    );
    children.append(&mut state.top_layers);

    let mut root = LayoutNode::container(children)
        .with_padding(
            style
                .padding
                .unwrap_or_else(|| edges_all(theme.page_padding)),
        )
        .with_width(SizeValue::Fill)
        .with_height(SizeValue::Wrap)
        .with_ext("block", display_ext("block"))
        .with_ext("positioned", positioned_ext(style.positioned))
        .with_ext("html", root_html_ext());
    root.ext.insert(
        "paint".into(),
        background_ext(style.background.unwrap_or(theme.page_background)),
    );
    let effects = effect_style_for_layout(&style, false);
    if !effects.is_default() {
        root.ext.insert("effects".into(), effects.to_ext());
    }
    let backgrounds = background_style_for_layout(&style, root.padding.unwrap_or_default());
    if !backgrounds.layers.is_empty()
        || backgrounds.corners != [CornerRadius::default(); 4]
        || backgrounds.border != layout_backgrounds::BoxEdges::default()
    {
        root.ext.insert("backgrounds".into(), backgrounds.to_ext());
    }
    root
}

#[derive(Default)]
struct ConversionState {
    counters: CounterContext,
    control_index: usize,
    image_index: usize,
    disclosure_index: usize,
    top_layer_index: usize,
    focus_index: usize,
    access_index: usize,
    top_layers: Vec<LayoutNode>,
    /// Whether the node being converted is in an `inert` subtree.
    inert: bool,
    image_maps: Vec<ImageMapDefinition>,
}

#[derive(Clone, Debug)]
struct ImageMapDefinition {
    name: String,
    areas: Vec<BrowserRenderNode>,
}

fn collect_image_maps(nodes: &[BrowserRenderNode]) -> Vec<ImageMapDefinition> {
    fn visit(nodes: &[BrowserRenderNode], maps: &mut Vec<ImageMapDefinition>) {
        for node in nodes {
            if node.role == "image_map" {
                if let Some(name) = node
                    .image_map_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                {
                    maps.push(ImageMapDefinition {
                        name: name.to_string(),
                        areas: node
                            .children
                            .iter()
                            .filter(|child| child.role == "image_map_area")
                            .cloned()
                            .collect(),
                    });
                }
            }
            visit(&node.children, maps);
        }
    }

    let mut maps = Vec::new();
    visit(nodes, &mut maps);
    maps
}

fn convert_node<F>(
    node: &BrowserRenderNode,
    context: &HtmlStyleContext,
    inherited: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    state: &mut ConversionState,
    is_visited: &F,
) -> Option<LayoutNode>
where
    F: Fn(&str) -> bool + ?Sized,
{
    let style = style_for_node(node, context, inherited, ancestors, position, is_visited);
    let display = style.display.as_deref().unwrap_or(&node.display);
    let disclosure_index = (node.disclosure_kind.as_deref() == Some("details")).then(|| {
        let index = state.disclosure_index;
        state.disclosure_index += 1;
        index
    });
    let top_layer_kind = if node.disclosure_kind.as_deref() == Some("dialog") {
        Some("dialog")
    } else if node.popover.is_some() {
        Some("popover")
    } else {
        None
    };
    let top_layer_index = top_layer_kind.map(|_| {
        let index = state.top_layer_index;
        state.top_layer_index += 1;
        index
    });
    let image_index = (node.role == "image").then(|| {
        let index = state.image_index;
        state.image_index += 1;
        index
    });
    if display == "none"
        || node.hidden
        || (top_layer_kind.is_some() && !node.open)
        || (node.role == "control" && node.control_type.as_deref() == Some("hidden"))
    {
        state.disclosure_index += count_details_nodes(&node.children);
        state.top_layer_index += count_top_layer_nodes(&node.children);
        return None;
    }

    // HTML: `inert` covers the whole subtree. A modal dialog escapes it.
    let modal = top_layer_kind == Some("dialog") && node.aria_modal.as_deref() == Some("true");
    let outer_inert = state.inert;
    state.inert = node.inert || (outer_inert && !modal);

    let focus_order = sequential_focus_order(node)
        .filter(|_| !state.inert)
        .map(|_| {
            let index = state.focus_index;
            state.focus_index += 1;
            index
        });
    let access_order = (!state.inert && access_key_eligible(node)).then(|| {
        let index = state.access_index;
        state.access_index += 1;
        index
    });

    let counter_scope = state
        .counters
        .enter(&style.counter_reset, &style.counter_set);
    state.counters.increment(&style.counter_increment);

    let supports_generated = node.name.is_some()
        && node.role != "control"
        && !matches!(display, "inline-text" | "line-break" | "inline-replaced");
    let mut generated = Vec::new();
    if supports_generated {
        if display == "list-item" {
            state
                .counters
                .set("list-item", list_item_ordinal(node, ancestors));
            if let Some(marker) = marker_box(
                node,
                context,
                &style,
                ancestors,
                position,
                &state.counters,
                is_visited,
            ) {
                generated.push(marker);
            }
        }
        if let Some(before) = pseudo_box(
            node,
            PseudoElement::Before,
            GeneratedKind::Before,
            context,
            &style,
            ancestors,
            position,
            &state.counters,
            is_visited,
        ) {
            generated.push(before);
        }
    }

    let mut next_ancestors = ancestors.to_vec();
    next_ancestors.push(node);
    let control_key = (node.role == "control").then(|| {
        let key = control_key(node, state.control_index);
        state.control_index += 1;
        key
    });
    let mut layout = match display {
        "inline-text" => text_leaf(node.text.as_deref().unwrap_or_default(), &style),
        "line-break" => text_leaf("\n", &style),
        "inline-replaced" if node.role == "image" => image_leaf(node, &style, context),
        _ if node.role == "control" => {
            control_leaf(node, &style, control_key.as_deref().unwrap_or("control"))
        }
        _ => container_or_fallback(node, context, &style, &next_ancestors, state, is_visited),
    };

    if supports_generated {
        if display == "list-item" {
            state
                .counters
                .set("list-item", list_item_ordinal(node, ancestors));
        }
        let after = pseudo_box(
            node,
            PseudoElement::After,
            GeneratedKind::After,
            context,
            &style,
            ancestors,
            position,
            &state.counters,
            is_visited,
        );
        if !generated.is_empty() || after.is_some() {
            if layout.content.is_some() {
                layout = LayoutNode::container(vec![layout]);
            }
            generated.append(&mut layout.children);
            if let Some(after) = after {
                generated.push(after);
            }
            layout.children = generated;
        }
    }

    if let Some(id) = &node.id {
        layout = layout.with_id(id);
    }
    apply_size_hints(&mut layout, node, &style, display);
    apply_spacing(&mut layout, node, &context.theme, &style);
    if let Some(padding) = style.padding {
        layout.padding = Some(padding);
    } else if display == "list-item" && style.list_style_position == MarkerPosition::Outside {
        layout.padding = Some(Edges {
            left: style.font.size * 1.75,
            ..Edges::default()
        });
    }
    if style.background.is_some() || style.border_width != Edges::default() {
        layout.ext.insert("paint".into(), box_paint_ext(&style));
    }
    let effects = effect_style_for_layout(&style, matches!(layout.content, Some(Content::Text(_))));
    if !effects.is_default() {
        layout.ext.insert("effects".into(), effects.to_ext());
    }
    let backgrounds = background_style_for_layout(&style, layout.padding.unwrap_or_default());
    if !backgrounds.layers.is_empty()
        || backgrounds.corners != [CornerRadius::default(); 4]
        || backgrounds.border != layout_backgrounds::BoxEdges::default()
    {
        layout
            .ext
            .insert("backgrounds".into(), backgrounds.to_ext());
    }
    layout.ext.insert(
        "html".into(),
        html_ext(
            node,
            disclosure_index,
            top_layer_index,
            top_layer_kind,
            focus_order,
            access_order,
        ),
    );
    if let Some(image_map) = image_map_ext(node, state, image_index) {
        layout.ext.insert("imageMap".into(), image_map);
    }
    layout
        .ext
        .insert("block".into(), block_ext(node, display, &style));
    layout.ext.insert("float".into(), float_ext(style.float));
    layout.ext.insert(
        "inlineBox".into(),
        inline_box_ext(style.box_decoration_break),
    );
    layout.ext.insert(
        "flex".into(),
        flex_ext(style.flex_container, style.flex_item),
    );
    layout.ext.insert(
        "grid".into(),
        grid_ext(&style.grid_container, &style.grid_item),
    );
    layout.ext.insert(
        "table".into(),
        table_ext(style.table_container, &table_item_for_node(node, &style)),
    );
    layout
        .ext
        .insert("positioned".into(), positioned_ext(style.positioned));
    if let (Some(index), Some(kind)) = (top_layer_index, top_layer_kind) {
        let mut positioned = style.positioned;
        positioned.position = Position::Fixed;
        positioned.z_index = Some(1_000_000 + index as i64);
        if positioned.insets.top.is_none() && positioned.insets.bottom.is_none() {
            positioned.insets.top = Some(24.0 + index as f64 * 12.0);
        }
        if positioned.insets.left.is_none() && positioned.insets.right.is_none() {
            positioned.insets.left = Some(24.0 + index as f64 * 12.0);
        }
        layout
            .ext
            .insert("positioned".into(), positioned_ext(positioned));
        if kind == "dialog" && node.aria_modal.as_deref() == Some("true") {
            state.top_layers.push(top_layer_backdrop(index));
        }
        state.top_layers.push(layout);
        state.counters.exit(counter_scope);
        state.inert = outer_inert;
        return None;
    }
    state.counters.exit(counter_scope);
    state.inert = outer_inert;
    Some(layout)
}

fn count_details_nodes(nodes: &[BrowserRenderNode]) -> usize {
    nodes
        .iter()
        .map(|node| {
            usize::from(node.disclosure_kind.as_deref() == Some("details"))
                + count_details_nodes(&node.children)
        })
        .sum()
}

fn count_top_layer_nodes(nodes: &[BrowserRenderNode]) -> usize {
    nodes
        .iter()
        .map(|node| {
            usize::from(node.disclosure_kind.as_deref() == Some("dialog") || node.popover.is_some())
                + count_top_layer_nodes(&node.children)
        })
        .sum()
}

fn top_layer_backdrop(index: usize) -> LayoutNode {
    let mut backdrop = LayoutNode::container(Vec::new())
        .with_width(SizeValue::Fill)
        .with_height(SizeValue::Fill)
        .with_ext(
            "positioned",
            positioned_ext(PositionedStyle {
                position: Position::Fixed,
                insets: layout_positioned::Insets {
                    top: Some(0.0),
                    right: Some(0.0),
                    bottom: Some(0.0),
                    left: Some(0.0),
                },
                z_index: Some(999_999 + index as i64),
                ..PositionedStyle::default()
            }),
        )
        .with_ext("block", display_ext("block"));
    backdrop.ext.insert(
        "paint".into(),
        background_ext(Color {
            r: 0,
            g: 0,
            b: 0,
            a: 72,
        }),
    );
    backdrop.ext.insert(
        "html".into(),
        ExtValue::Map(HashMap::from([
            ("role".into(), ExtValue::Str("presentation".into())),
            ("topLayerBackdrop".into(), ExtValue::Bool(true)),
            ("topLayerIndex".into(), ExtValue::Int(index as i64)),
        ])),
    );
    backdrop
}

fn convert_children<F>(
    nodes: &[BrowserRenderNode],
    context: &HtmlStyleContext,
    inherited: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    state: &mut ConversionState,
    is_visited: &F,
) -> Vec<LayoutNode>
where
    F: Fn(&str) -> bool + ?Sized,
{
    let element_count = nodes.iter().filter(|node| node.name.is_some()).count();
    let mut element_index = 0;
    nodes
        .iter()
        .filter_map(|node| {
            let position = node.name.as_ref().map(|_| {
                element_index += 1;
                NodePosition {
                    index: element_index,
                    count: element_count,
                }
            });
            convert_node(
                node, context, inherited, ancestors, position, state, is_visited,
            )
        })
        .collect()
}

fn container_or_fallback<F>(
    node: &BrowserRenderNode,
    context: &HtmlStyleContext,
    style: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    state: &mut ConversionState,
    is_visited: &F,
) -> LayoutNode
where
    F: Fn(&str) -> bool + ?Sized,
{
    let visible_children = if node.disclosure_kind.as_deref() == Some("details") && !node.open {
        node.children
            .iter()
            .find(|child| child.disclosure_kind.as_deref() == Some("summary"))
            .map(std::slice::from_ref)
            .unwrap_or_default()
    } else {
        node.children.as_slice()
    };
    let mut children = convert_children(
        visible_children,
        context,
        style,
        ancestors,
        state,
        is_visited,
    );

    if node.disclosure_kind.as_deref() == Some("details")
        && !node
            .children
            .iter()
            .any(|child| child.disclosure_kind.as_deref() == Some("summary"))
    {
        let focus_order = state.focus_index;
        state.focus_index += 1;
        let mut summary = text_leaf("Details", style);
        summary.ext.insert(
            "html".into(),
            ExtValue::Map(HashMap::from([
                ("role".into(), ExtValue::Str("disclosure_summary".into())),
                ("tag".into(), ExtValue::Str("summary".into())),
                ("disclosureKind".into(), ExtValue::Str("summary".into())),
                ("focusOrder".into(), ExtValue::Int(focus_order as i64)),
                ("tabIndex".into(), ExtValue::Int(0)),
            ])),
        );
        children.insert(0, summary);
    }

    if !children.is_empty() {
        return LayoutNode::container(children);
    }

    let fallback = node
        .text
        .as_deref()
        .or(node.accessible_name.as_deref())
        .or(node.value.as_deref())
        .or(node.alt.as_deref());
    match fallback {
        Some(text) if !text.is_empty() => text_leaf(text, style),
        _ => LayoutNode::empty(),
    }
}

fn text_leaf(value: &str, style: &HtmlComputedStyle) -> LayoutNode {
    LayoutNode::leaf_text(TextContent {
        value: value.to_string(),
        font: style.font.clone(),
        color: style.color,
        decoration: style.decoration,
        max_lines: None,
        wrap: !matches!(style.white_space.as_str(), "nowrap" | "pre"),
        text_align: style.text_align,
    })
    .with_width(SizeValue::Wrap)
    .with_height(SizeValue::Wrap)
}

#[allow(clippy::too_many_arguments)]
fn pseudo_box<F>(
    node: &BrowserRenderNode,
    pseudo: PseudoElement,
    kind: GeneratedKind,
    context: &HtmlStyleContext,
    inherited: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    counters: &CounterContext,
    is_visited: &F,
) -> Option<LayoutNode>
where
    F: Fn(&str) -> bool + ?Sized,
{
    let style = style_for_pseudo(
        node, pseudo, inherited, ancestors, position, context, is_visited,
    );
    let content = style.generated_content.as_ref()?;
    if style.display.as_deref() == Some("none") {
        return None;
    }
    let value = evaluate_content(content, counters, |name| node_attribute(node, name));
    if value.is_empty() {
        return None;
    }
    Some(generated_text_box(
        &value,
        &style,
        kind,
        MarkerPosition::Inside,
    ))
}

#[allow(clippy::too_many_arguments)]
fn marker_box<F>(
    node: &BrowserRenderNode,
    context: &HtmlStyleContext,
    inherited: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    counters: &CounterContext,
    is_visited: &F,
) -> Option<LayoutNode>
where
    F: Fn(&str) -> bool + ?Sized,
{
    let mut style = style_for_pseudo(
        node,
        PseudoElement::Marker,
        inherited,
        ancestors,
        position,
        context,
        is_visited,
    );
    if style.display.as_deref() == Some("none") {
        return None;
    }
    style.white_space = "nowrap".into();
    let marker_style = inherited
        .list_style_type
        .or_else(|| html_marker_style(node, ancestors))
        .unwrap_or(CounterStyle::Disc);
    let value = if let Some(content) = style.generated_content.as_ref() {
        evaluate_content(content, counters, |name| node_attribute(node, name))
    } else {
        format_marker(list_item_ordinal(node, ancestors), marker_style)
    };
    if value.is_empty() {
        return None;
    }
    let value = if inherited.list_style_position == MarkerPosition::Inside {
        format!("{value} ")
    } else {
        value
    };
    Some(generated_text_box(
        &value,
        &style,
        GeneratedKind::Marker,
        inherited.list_style_position,
    ))
}

fn generated_text_box(
    value: &str,
    style: &HtmlComputedStyle,
    kind: GeneratedKind,
    position: MarkerPosition,
) -> LayoutNode {
    let mut node = text_leaf(value, style);
    let effects = effect_style_for_layout(style, true);
    if !effects.is_default() {
        node.ext.insert("effects".into(), effects.to_ext());
    }
    let backgrounds = background_style_for_layout(style, node.padding.unwrap_or_default());
    if !backgrounds.layers.is_empty()
        || backgrounds.corners != [CornerRadius::default(); 4]
        || backgrounds.border != layout_backgrounds::BoxEdges::default()
    {
        node.ext.insert("backgrounds".into(), backgrounds.to_ext());
    }
    node.ext
        .insert("generated".into(), generated_ext(kind, position));
    node.ext.insert("block".into(), display_ext("inline-text"));
    node
}

fn html_marker_style(
    node: &BrowserRenderNode,
    ancestors: &[&BrowserRenderNode],
) -> Option<CounterStyle> {
    node.list_marker_type
        .as_deref()
        .and_then(CounterStyle::parse)
        .or_else(|| {
            ancestors
                .iter()
                .rev()
                .find(|ancestor| ancestor.role == "list")
                .and_then(|list| {
                    list.list_marker_type
                        .as_deref()
                        .and_then(CounterStyle::parse)
                        .or(match list.list_kind.as_deref() {
                            Some("ordered") => Some(CounterStyle::Decimal),
                            Some("unordered" | "menu" | "directory") => Some(CounterStyle::Disc),
                            _ => None,
                        })
                })
        })
}

fn list_item_ordinal(node: &BrowserRenderNode, ancestors: &[&BrowserRenderNode]) -> i64 {
    let Some(list) = ancestors
        .iter()
        .rev()
        .find(|ancestor| ancestor.role == "list")
    else {
        return 1;
    };
    let item_count = list
        .children
        .iter()
        .filter(|child| child.role == "list_item")
        .count() as i64;
    let reversed = list.list_reversed;
    let mut value = list
        .list_start
        .as_deref()
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(if reversed { item_count } else { 1 });
    let step = if reversed { -1 } else { 1 };
    for child in &list.children {
        if child.role != "list_item" {
            continue;
        }
        if let Some(authored) = child
            .list_item_value
            .as_deref()
            .and_then(|value| value.parse::<i64>().ok())
        {
            value = authored;
        }
        if std::ptr::eq(child, node) {
            return value;
        }
        value = value.saturating_add(step);
    }
    value
}

fn image_leaf(
    node: &BrowserRenderNode,
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> LayoutNode {
    let source = node
        .resolved_src
        .as_deref()
        .or(node.src.as_deref())
        .unwrap_or_default();
    let mut layout = LayoutNode::leaf_image(ImageContent {
        src: source.to_string(),
        fit: style.object_fit,
    });
    let intrinsic = context.image_intrinsics.get(source).copied();
    layout.ext.insert(
        "replaced".into(),
        replaced_ext(
            intrinsic.map(|size| size.0),
            intrinsic.map(|size| size.1),
            style.aspect_ratio,
        ),
    );
    layout
}

fn control_leaf(node: &BrowserRenderNode, style: &HtmlComputedStyle, key: &str) -> LayoutNode {
    let mut state = project_control(node, key);
    state.appearance = style.appearance;

    let size = state.intrinsic_size(style.font.size);
    let display = state.display_value();
    let paint_value = if display.is_empty() {
        "\u{200b}".to_string()
    } else {
        display
    };
    let mut layout = text_leaf(&paint_value, style)
        .with_width(SizeValue::Fixed(size.width))
        .with_height(SizeValue::Fixed(size.height));
    layout
        .ext
        .insert(layout_controls::EXT_KEY.into(), state.to_ext());
    layout
}

fn control_kind(node: &BrowserRenderNode) -> ControlKind {
    match node.name.as_deref() {
        Some("textarea") => ControlKind::TextArea,
        Some("select") => ControlKind::Select,
        Some("button") => ControlKind::Button,
        _ => node
            .control_type
            .as_deref()
            .and_then(ControlKind::parse)
            .unwrap_or(ControlKind::Text),
    }
}

fn apply_control_ua_defaults(style: &mut HtmlComputedStyle, node: &BrowserRenderNode) {
    if node.role != "control" {
        return;
    }
    style.background = Some(
        if matches!(
            control_kind(node),
            ControlKind::Button | ControlKind::Select
        ) {
            rgb(224, 224, 224)
        } else {
            rgb(255, 255, 255)
        },
    );
    style.border_width = edges_all(1.0);
    style.border_color = [Some(rgb(96, 96, 96)); 4];
    style.border_style = std::array::from_fn(|_| "solid".into());
    if node.value.as_deref().unwrap_or_default().is_empty() && node.placeholder.is_some() {
        style.color = rgb(112, 112, 112);
    }
    if node.control_focused {
        style.border_width = edges_all(2.0);
        style.border_color = [Some(rgb(0, 95, 204)); 4];
    }
    if node.disabled {
        style.color = rgb(112, 112, 112);
        style.background = Some(rgb(235, 235, 235));
    }
}

fn style_for_node<F>(
    node: &BrowserRenderNode,
    context: &HtmlStyleContext,
    inherited: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    is_visited: &F,
) -> HtmlComputedStyle
where
    F: Fn(&str) -> bool + ?Sized,
{
    let theme = &context.theme;
    let mut style = inherited.clone();
    style.display = None;
    style.background = None;
    style.width = None;
    style.width_percent = None;
    style.width_auto = false;
    style.height = None;
    style.min_width = None;
    style.max_width = None;
    style.min_height = None;
    style.max_height = None;
    style.margin = None;
    style.padding = None;
    style.margin_auto = [false; 4];
    style.border_width = Edges::default();
    style.border_color = [None; 4];
    style.border_style = std::array::from_fn(|_| "none".into());
    style.corner_radius = None;
    style.box_sizing = "content-box".into();
    style.box_decoration_break = BoxDecorationBreak::Slice;
    style.aspect_ratio = None;
    style.object_fit = ImageFit::Fill;
    style.appearance = ControlAppearance::Auto;
    style.float = FloatStyle::default();
    style.flex_container = FlexContainerStyle::default();
    style.flex_item = FlexItemStyle::default();
    style.grid_container = GridContainerStyle::default();
    style.grid_item = GridItemStyle::default();
    style.table_container = TableContainerStyle::default();
    style.table_item = TableItemStyle::default();
    style.positioned = PositionedStyle::default();
    style.effects = EffectStyle::default();
    style.box_shadow = None;
    style.background_properties.clear();
    style.generated_content = None;
    style.counter_reset.clear();
    style.counter_set.clear();
    style.counter_increment.clear();
    if node.role == "heading" {
        let level = node.heading_level.unwrap_or(1).clamp(1, 6);
        style.font = theme.heading_fonts[usize::from(level - 1)].clone();
        style.color = theme.heading_color;
    } else if node.role == "preformatted" {
        style.font = theme.code_font.clone();
    }

    match node.name.as_deref() {
        Some("b" | "strong") => style.font = font_bold(style.font),
        Some("em" | "i") => style.font = font_italic(style.font),
        _ => {}
    }
    if node.disclosure_kind.as_deref() == Some("dialog") || node.popover.is_some() {
        style.background = Some(rgb(255, 255, 255));
        style.border_width = edges_all(1.0);
        style.border_color = [Some(rgb(72, 72, 72)); 4];
        style.border_style = std::array::from_fn(|_| "solid".into());
        style.padding = Some(edges_all(theme.page_padding.max(12.0)));
        style.width = Some(320.0);
    }
    if node.role == "link" {
        let href = node.resolved_href.as_deref().or(node.href.as_deref());
        style.color = if href.is_some_and(is_visited) {
            theme.visited_link_color
        } else {
            theme.link_color
        };
        style.decoration = theme.link_decoration;
    }
    apply_author_cascade(&mut style, node, ancestors, position, context, is_visited);
    if node.role == "control" && style.appearance == ControlAppearance::Auto {
        // Native defaults sit below author declarations in the cascade. Reapply
        // the author layer after adding them so appearance:none can expose an
        // entirely author-painted control without erasing authored paint.
        apply_control_ua_defaults(&mut style, node);
        apply_author_cascade(&mut style, node, ancestors, position, context, is_visited);
    }
    style
}

#[derive(Clone, Debug, PartialEq)]
struct StyleRule {
    selectors: Vec<Selector>,
    declarations: Vec<Declaration>,
    media: Vec<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq)]
struct Declaration {
    property: String,
    value: Vec<String>,
    important: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Selector {
    compounds: Vec<CompoundSelector>,
    relations: Vec<SelectorRelation>,
    specificity: (u16, u16, u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SelectorRelation {
    Descendant,
    Child,
    Unsupported,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct CompoundSelector {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    attributes: Vec<AttributeSelector>,
    link_state: Option<LinkState>,
    structural: Vec<StructuralPseudo>,
    pseudo_element: Option<PseudoElement>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PseudoElement {
    Before,
    After,
    Marker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AttributeSelector {
    name: String,
    operator: Option<String>,
    value: Option<String>,
    case_insensitive: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StructuralPseudo {
    First,
    Last,
    Nth(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NodePosition {
    index: usize,
    count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinkState {
    Link,
    Visited,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CascadePriority {
    important: bool,
    specificity: (u16, u16, u16),
    order: usize,
}

impl Ord for CascadePriority {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.important, self.specificity, self.order).cmp(&(
            other.important,
            other.specificity,
            other.order,
        ))
    }
}

impl PartialOrd for CascadePriority {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn root_computed_style(context: &HtmlStyleContext) -> HtmlComputedStyle {
    let mut style = HtmlComputedStyle {
        font: context.theme.body_font.clone(),
        color: context.theme.text_color,
        decoration: None,
        display: Some("block".into()),
        background: Some(context.theme.page_background),
        width: None,
        width_percent: None,
        width_auto: false,
        height: None,
        min_width: None,
        max_width: None,
        min_height: None,
        max_height: None,
        margin: None,
        padding: Some(edges_all(context.theme.page_padding)),
        margin_auto: [false; 4],
        border_width: Edges::default(),
        border_color: [None; 4],
        border_style: std::array::from_fn(|_| "none".into()),
        corner_radius: None,
        box_sizing: "content-box".into(),
        text_align: TextAlign::Start,
        white_space: "normal".into(),
        box_decoration_break: BoxDecorationBreak::Slice,
        aspect_ratio: None,
        object_fit: ImageFit::Fill,
        appearance: ControlAppearance::Auto,
        float: FloatStyle::default(),
        flex_container: FlexContainerStyle::default(),
        flex_item: FlexItemStyle::default(),
        grid_container: GridContainerStyle::default(),
        grid_item: GridItemStyle::default(),
        table_container: TableContainerStyle::default(),
        table_item: TableItemStyle::default(),
        positioned: PositionedStyle::default(),
        effects: EffectStyle::default(),
        box_shadow: None,
        text_shadow: None,
        background_properties: HashMap::new(),
        generated_content: None,
        list_style_type: None,
        list_style_position: MarkerPosition::Outside,
        counter_reset: Vec::new(),
        counter_set: Vec::new(),
        counter_increment: Vec::new(),
        custom_properties: HashMap::new(),
    };
    let mut winners = HashMap::new();
    let mut order = 0;
    for stylesheet in &context.author_stylesheets {
        for rule in &stylesheet.rules {
            if !rule_media_applies(rule, context) {
                continue;
            }
            for selector in &rule.selectors {
                if selector.matches_virtual_body() {
                    record_declarations(
                        &mut winners,
                        &rule.declarations,
                        selector.specificity,
                        &mut order,
                    );
                }
            }
        }
    }
    apply_declaration_winners(&mut style, winners, context);
    style
}

fn apply_author_cascade<F>(
    style: &mut HtmlComputedStyle,
    node: &BrowserRenderNode,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    context: &HtmlStyleContext,
    is_visited: &F,
) where
    F: Fn(&str) -> bool + ?Sized,
{
    let mut winners = HashMap::new();
    let mut order = 0;
    for stylesheet in &context.author_stylesheets {
        for rule in &stylesheet.rules {
            if !rule_media_applies(rule, context) {
                continue;
            }
            for selector in &rule.selectors {
                if selector.pseudo_element().is_none()
                    && selector.matches(node, ancestors, position, is_visited)
                {
                    record_declarations(
                        &mut winners,
                        &rule.declarations,
                        selector.specificity,
                        &mut order,
                    );
                }
            }
        }
    }
    if let Some(inline_style) = node.style.as_deref() {
        if let Ok(declarations) = parse_inline_declarations(inline_style) {
            record_declarations(&mut winners, &declarations, (u16::MAX, 0, 0), &mut order);
        }
    }
    apply_declaration_winners(style, winners, context);
}

fn style_for_pseudo<F>(
    node: &BrowserRenderNode,
    pseudo: PseudoElement,
    inherited: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    context: &HtmlStyleContext,
    is_visited: &F,
) -> HtmlComputedStyle
where
    F: Fn(&str) -> bool + ?Sized,
{
    let mut style = inherited.clone();
    style.display = Some("inline-text".into());
    style.background = None;
    style.border_width = Edges::default();
    style.border_color = [None; 4];
    style.border_style = std::array::from_fn(|_| "none".into());
    style.corner_radius = None;
    style.effects = EffectStyle::default();
    style.box_shadow = None;
    style.background_properties.clear();
    style.generated_content = None;
    style.counter_reset.clear();
    style.counter_set.clear();
    style.counter_increment.clear();
    let mut winners = HashMap::new();
    let mut order = 0;
    for stylesheet in &context.author_stylesheets {
        for rule in &stylesheet.rules {
            if !rule_media_applies(rule, context) {
                continue;
            }
            for selector in &rule.selectors {
                if selector.pseudo_element() == Some(pseudo)
                    && selector.matches(node, ancestors, position, is_visited)
                {
                    record_declarations(
                        &mut winners,
                        &rule.declarations,
                        selector.specificity,
                        &mut order,
                    );
                }
            }
        }
    }
    apply_declaration_winners(&mut style, winners, context);
    style
}

fn record_declarations(
    winners: &mut HashMap<String, (CascadePriority, Vec<String>)>,
    declarations: &[Declaration],
    specificity: (u16, u16, u16),
    order: &mut usize,
) {
    for declaration in declarations {
        for (property, value) in expand_declaration(declaration) {
            let priority = CascadePriority {
                important: declaration.important,
                specificity,
                order: *order,
            };
            *order += 1;
            let should_replace = winners
                .get(&property)
                .is_none_or(|(current, _)| priority >= *current);
            if should_replace {
                winners.insert(property, (priority, value));
            }
        }
    }
}

fn apply_declaration_winners(
    style: &mut HtmlComputedStyle,
    winners: HashMap<String, (CascadePriority, Vec<String>)>,
    context: &HtmlStyleContext,
) {
    let inherited_font_size = style.font.size;
    let mut custom_winners = winners
        .iter()
        .filter(|(property, _)| property.starts_with("--"))
        .map(|(property, (_, value))| (property.clone(), value.clone()))
        .collect::<Vec<_>>();
    custom_winners.sort_by(|left, right| left.0.cmp(&right.0));
    for (property, value) in custom_winners {
        style.custom_properties.insert(property, value);
    }
    if let Some((_, raw_value)) = winners.get("font-size") {
        if let Some(value) = resolve_css_value(raw_value, &style.custom_properties, 0) {
            if let Some(size) = parse_css_length_in_context(
                &value,
                inherited_font_size,
                context.theme.body_font.size,
                inherited_font_size,
            ) {
                style.font.size = size;
            }
        }
    }
    // A shadow with no colour of its own takes `currentColor`: the element's
    // computed `color`, wherever `color` sits in the declarations. So, like
    // `font-size`, the winning `color` is settled before anything reads it.
    if let Some((_, raw_value)) = winners.get("color") {
        if let Some(color) = resolve_css_value(raw_value, &style.custom_properties, 0)
            .and_then(|value| parse_color(&value))
        {
            style.color = color;
        }
    }
    let mut resolved_winners = winners.into_iter().collect::<Vec<_>>();
    // Apply in ascending cascade priority, not by name: where a shorthand and a
    // longhand set the same value, the one that wins the cascade must be last.
    resolved_winners.sort_by_key(|(_, (priority, _))| *priority);
    for (property, (_, raw_value)) in resolved_winners {
        if property.starts_with("--") {
            continue;
        }
        let Some(value) = resolve_css_value(&raw_value, &style.custom_properties, 0) else {
            continue;
        };
        match property.as_str() {
            // Both were settled above, before the loop.
            "color" | "font-size" => {}
            "background-color" => style.background = parse_color(&value),
            "background" => {
                style.background = parse_color(&value);
                style.background_properties.insert(property, value);
            }
            "background-image"
            | "background-position"
            | "background-size"
            | "background-repeat"
            | "background-origin"
            | "background-clip" => {
                style.background_properties.insert(property, value);
            }
            "opacity" => {
                if let Some(opacity) = value.first().and_then(|value| value.parse::<f64>().ok()) {
                    style.effects.opacity = opacity.clamp(0.0, 1.0);
                }
            }
            "transform" => {
                if let Some(transform) = parse_transform(&value, style, context) {
                    style.effects.transform = transform;
                }
            }
            "transform-origin" => {
                if let Some(origin) = parse_transform_origin(&value, style, context) {
                    style.effects.transform_origin = origin;
                }
            }
            "filter" => style.effects.filters = parse_filter_list(&value, style, context),
            "mix-blend-mode" => {
                style.effects.blend_mode = parse_blend_mode(value.first().map(String::as_str))
            }
            "isolation" => {
                style.effects.isolation = value.first().is_some_and(|value| value == "isolate")
            }
            "box-shadow" => style.box_shadow = parse_shadow(&value, style, context),
            "text-shadow" => style.text_shadow = parse_shadow(&value, style, context),
            "font-family" => {
                if let Some(family) = value.first() {
                    style.font.family = family.trim_matches(['\'', '"']).to_string();
                }
            }
            "font-weight" => {
                if value.first().is_some_and(|value| value == "bold") {
                    style.font = font_bold(style.font.clone());
                } else if value.first().is_some_and(|value| value == "normal") {
                    style.font.weight = 400;
                } else if let Some(weight) = value.first().and_then(|value| value.parse().ok()) {
                    style.font.weight = weight;
                }
            }
            "font-style"
                if value
                    .first()
                    .is_some_and(|value| matches!(value.as_str(), "italic" | "oblique")) =>
            {
                style.font = font_italic(style.font.clone());
            }
            "font-style" if value.first().is_some_and(|value| value == "normal") => {
                style.font.italic = false;
            }
            "line-height" => {
                if let Some(line_height) = value.first().and_then(|value| value.parse().ok()) {
                    if line_height > 0.0 {
                        style.font.line_height = line_height;
                    }
                }
            }
            "text-decoration" | "text-decoration-line" => {
                style.decoration = value
                    .iter()
                    .any(|value| value == "underline")
                    .then(TextDecoration::underline);
            }
            "display" => style.display = value.first().cloned(),
            "content" => style.generated_content = parse_generated_content(&value),
            "list-style-type" => {
                style.list_style_type = value.first().and_then(|value| CounterStyle::parse(value))
            }
            "list-style-position" => {
                style.list_style_position = if value.first().is_some_and(|value| value == "inside")
                {
                    MarkerPosition::Inside
                } else {
                    MarkerPosition::Outside
                }
            }
            "list-style" => apply_list_style(style, &value),
            "counter-reset" => style.counter_reset = parse_counter_changes(&value, 0),
            "counter-set" => style.counter_set = parse_counter_changes(&value, 0),
            "counter-increment" => style.counter_increment = parse_counter_changes(&value, 1),
            "box-decoration-break" => {
                style.box_decoration_break = if value.first().is_some_and(|value| value == "clone")
                {
                    BoxDecorationBreak::Clone
                } else {
                    BoxDecorationBreak::Slice
                }
            }
            "aspect-ratio" => {
                style.aspect_ratio = parse_aspect_ratio(&value);
            }
            "object-fit" => {
                style.object_fit = match value.first().map(String::as_str) {
                    Some("contain") | Some("scale-down") => ImageFit::Contain,
                    Some("cover") => ImageFit::Cover,
                    Some("none") => ImageFit::None,
                    _ => ImageFit::Fill,
                }
            }
            "appearance" => {
                style.appearance = if value.first().is_some_and(|value| value == "none") {
                    ControlAppearance::None
                } else {
                    ControlAppearance::Auto
                };
            }
            "float" => {
                style.float.side = match value.first().map(String::as_str) {
                    Some("left") => FloatSide::Left,
                    Some("right") => FloatSide::Right,
                    _ => FloatSide::None,
                }
            }
            "clear" => {
                style.float.clear = match value.first().map(String::as_str) {
                    Some("left") => Clear::Left,
                    Some("right") => Clear::Right,
                    Some("both") => Clear::Both,
                    _ => Clear::None,
                }
            }
            "position" => {
                style.positioned.position = match value.first().map(String::as_str) {
                    Some("relative") => Position::Relative,
                    Some("absolute") => Position::Absolute,
                    Some("fixed") => Position::Fixed,
                    Some("sticky") => Position::Sticky,
                    _ => Position::Static,
                }
            }
            "top" => style.positioned.insets.top = parse_inset(&value, style, context, false),
            "right" => style.positioned.insets.right = parse_inset(&value, style, context, true),
            "bottom" => style.positioned.insets.bottom = parse_inset(&value, style, context, false),
            "left" => style.positioned.insets.left = parse_inset(&value, style, context, true),
            "inset" => apply_inset_shorthand(style, &value, context),
            "z-index" => {
                style.positioned.z_index = value
                    .first()
                    .filter(|value| value.as_str() != "auto")
                    .and_then(|value| value.parse().ok())
            }
            "overflow" => {
                let first = parse_overflow(&value);
                style.positioned.overflow_x = first;
                style.positioned.overflow_y = value
                    .get(1)
                    .map(|value| parse_overflow(std::slice::from_ref(value)))
                    .unwrap_or(first);
            }
            "overflow-x" => style.positioned.overflow_x = parse_overflow(&value),
            "overflow-y" => style.positioned.overflow_y = parse_overflow(&value),
            "table-layout" => {
                style.table_container.layout =
                    if value.first().is_some_and(|value| value == "fixed") {
                        TableLayout::Fixed
                    } else {
                        TableLayout::Auto
                    }
            }
            "border-collapse" => {
                style.table_container.border_collapse =
                    if value.first().is_some_and(|value| value == "collapse") {
                        BorderCollapse::Collapse
                    } else {
                        BorderCollapse::Separate
                    }
            }
            "border-spacing" => apply_border_spacing(style, &value, context),
            "caption-side" => {
                style.table_container.caption_side =
                    if value.first().is_some_and(|value| value == "bottom") {
                        CaptionSide::Bottom
                    } else {
                        CaptionSide::Top
                    }
            }
            "vertical-align" => {
                style.table_item.vertical_align = match value.first().map(String::as_str) {
                    Some("top" | "text-top") => VerticalAlign::Top,
                    Some("bottom" | "text-bottom") => VerticalAlign::Bottom,
                    _ => VerticalAlign::Middle,
                }
            }
            "flex-direction" => {
                style.flex_container.direction = match value.first().map(String::as_str) {
                    Some("row-reverse") => FlexDirection::RowReverse,
                    Some("column") => FlexDirection::Column,
                    Some("column-reverse") => FlexDirection::ColumnReverse,
                    _ => FlexDirection::Row,
                }
            }
            "flex-wrap" => {
                style.flex_container.wrap = match value.first().map(String::as_str) {
                    Some("wrap") => FlexWrap::Wrap,
                    Some("wrap-reverse") => FlexWrap::WrapReverse,
                    _ => FlexWrap::NoWrap,
                }
            }
            "flex-flow" => apply_flex_flow(style, &value),
            "gap" | "grid-gap" => apply_layout_gap(style, &value, context),
            "row-gap" | "grid-row-gap" => {
                if let Some(gap) = parse_box_length(&value, style, context, context.viewport_width)
                {
                    style.flex_container.row_gap = gap;
                    style.grid_container.row_gap = gap;
                }
            }
            "column-gap" | "grid-column-gap" => {
                if let Some(gap) = parse_box_length(&value, style, context, context.viewport_width)
                {
                    style.flex_container.column_gap = gap;
                    style.grid_container.column_gap = gap;
                }
            }
            "justify-content" => {
                style.flex_container.justify_content = parse_justify_content(&value);
                style.grid_container.justify_content = parse_grid_content_alignment(&value);
            }
            "align-items" => {
                style.flex_container.align_items = parse_align_items(&value);
                style.grid_container.align_items = parse_grid_alignment(&value);
            }
            "align-content" => {
                style.flex_container.align_content = parse_align_content(&value);
                style.grid_container.align_content = parse_grid_content_alignment(&value);
            }
            "align-self" => {
                style.flex_item.align_self = parse_align_self(&value);
                style.grid_item.align_self = parse_grid_self_alignment(&value);
            }
            "justify-items" => style.grid_container.justify_items = parse_grid_alignment(&value),
            "justify-self" => style.grid_item.justify_self = parse_grid_self_alignment(&value),
            "place-items" => apply_place_items(style, &value),
            "place-self" => apply_place_self(style, &value),
            "place-content" => apply_place_content(style, &value),
            "order" => {
                if let Some(order) = value.first().and_then(|value| value.parse().ok()) {
                    style.flex_item.order = order;
                    style.grid_item.order = order;
                }
            }
            "flex-grow" => {
                if let Some(grow) = parse_non_negative_number(&value) {
                    style.flex_item.grow = grow;
                }
            }
            "flex-shrink" => {
                if let Some(shrink) = parse_non_negative_number(&value) {
                    style.flex_item.shrink = shrink;
                }
            }
            "flex-basis" => style.flex_item.basis = parse_flex_basis(&value, style, context),
            "flex" => apply_flex_shorthand(style, &value, context),
            "grid-template-columns" => {
                if let Some(tracks) = parse_grid_track_list(&value, style, context) {
                    style.grid_container.template_columns = tracks;
                }
            }
            "grid-template-rows" => {
                if let Some(tracks) = parse_grid_track_list(&value, style, context) {
                    style.grid_container.template_rows = tracks;
                }
            }
            "grid-template-areas" => {
                style.grid_container.template_areas = parse_grid_template_areas(&value)
            }
            "grid-template" => apply_grid_template(style, &value, context),
            "grid" => apply_grid_template(style, &value, context),
            "grid-auto-columns" => {
                if let Some(track) = parse_grid_track(&value, style, context) {
                    style.grid_container.auto_columns = track;
                }
            }
            "grid-auto-rows" => {
                if let Some(track) = parse_grid_track(&value, style, context) {
                    style.grid_container.auto_rows = track;
                }
            }
            "grid-auto-flow" => style.grid_container.auto_flow = parse_grid_auto_flow(&value),
            "grid-column-start" => apply_grid_line(&mut style.grid_item, true, true, &value),
            "grid-column-end" => apply_grid_line(&mut style.grid_item, true, false, &value),
            "grid-row-start" => apply_grid_line(&mut style.grid_item, false, true, &value),
            "grid-row-end" => apply_grid_line(&mut style.grid_item, false, false, &value),
            "grid-column" => apply_grid_axis_shorthand(&mut style.grid_item, true, &value),
            "grid-row" => apply_grid_axis_shorthand(&mut style.grid_item, false, &value),
            "grid-area" => apply_grid_area(&mut style.grid_item, &value),
            "width" => apply_width_value(style, &value, context),
            "height" => {
                style.height = parse_css_length_in_context(
                    &value,
                    style.font.size,
                    context.theme.body_font.size,
                    context.viewport_height,
                )
            }
            "min-width" => {
                style.min_width = parse_box_length(&value, style, context, context.viewport_width)
            }
            "max-width" => {
                style.max_width = parse_box_length(&value, style, context, context.viewport_width)
            }
            "min-height" => {
                style.min_height = parse_box_length(&value, style, context, context.viewport_height)
            }
            "max-height" => {
                style.max_height = parse_box_length(&value, style, context, context.viewport_height)
            }
            "margin-top" => apply_edge_value(style, EdgeSide::Top, &value, context, true),
            "margin-right" => apply_edge_value(style, EdgeSide::Right, &value, context, true),
            "margin-bottom" => apply_edge_value(style, EdgeSide::Bottom, &value, context, true),
            "margin-left" => apply_edge_value(style, EdgeSide::Left, &value, context, true),
            "padding-top" => apply_edge_value(style, EdgeSide::Top, &value, context, false),
            "padding-right" => apply_edge_value(style, EdgeSide::Right, &value, context, false),
            "padding-bottom" => apply_edge_value(style, EdgeSide::Bottom, &value, context, false),
            "padding-left" => apply_edge_value(style, EdgeSide::Left, &value, context, false),
            "box-sizing" if value.first().is_some_and(|value| value == "border-box") => {
                style.box_sizing = "border-box".into();
            }
            "border-width" => {
                if let Some(width) =
                    parse_box_length(&value, style, context, context.viewport_width)
                {
                    style.border_width = edges_all(width);
                }
            }
            "border-top-width" => apply_border_width(style, EdgeSide::Top, &value, context),
            "border-right-width" => apply_border_width(style, EdgeSide::Right, &value, context),
            "border-bottom-width" => apply_border_width(style, EdgeSide::Bottom, &value, context),
            "border-left-width" => apply_border_width(style, EdgeSide::Left, &value, context),
            "border-color" => {
                if let Some(color) = parse_color(&value) {
                    style.border_color = [Some(color); 4];
                }
            }
            "border-style" => {
                if let Some(value) = value.first().filter(|value| is_border_style(value)) {
                    style.border_style = std::array::from_fn(|_| value.clone());
                }
            }
            "border-top-color" => apply_border_color(style, EdgeSide::Top, &value),
            "border-right-color" => apply_border_color(style, EdgeSide::Right, &value),
            "border-bottom-color" => apply_border_color(style, EdgeSide::Bottom, &value),
            "border-left-color" => apply_border_color(style, EdgeSide::Left, &value),
            "border-top-style" => apply_border_style(style, EdgeSide::Top, &value),
            "border-right-style" => apply_border_style(style, EdgeSide::Right, &value),
            "border-bottom-style" => apply_border_style(style, EdgeSide::Bottom, &value),
            "border-left-style" => apply_border_style(style, EdgeSide::Left, &value),
            "border-radius" => {
                style.background_properties.insert(property, value.clone());
                style.corner_radius = parse_box_length(
                    value.split(|token| token == "/").next().unwrap_or_default(),
                    style,
                    context,
                    context.viewport_width,
                )
            }
            "text-align" => {
                style.text_align = match value.first().map(String::as_str) {
                    Some("center") => TextAlign::Center,
                    Some("right" | "end") => TextAlign::End,
                    _ => TextAlign::Start,
                }
            }
            "white-space" => {
                if let Some(value) = value
                    .first()
                    .filter(|value| matches!(value.as_str(), "normal" | "nowrap" | "pre"))
                {
                    style.white_space = value.clone();
                }
            }
            _ => {}
        }
    }
}

fn background_style_for_layout(style: &HtmlComputedStyle, padding: Edges) -> BackgroundStyle {
    let source_value = style
        .background_properties
        .get("background-image")
        .or_else(|| style.background_properties.get("background"));
    let mut layers = source_value
        .map(|value| {
            split_top_level(&css_component_text(value), ',')
                .into_iter()
                .filter_map(|source| parse_background_source(&source))
                .map(BackgroundLayer::new)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    apply_background_list(style, "background-position", &mut layers, |layer, value| {
        let parts = value.split_whitespace().collect::<Vec<_>>();
        let (mut x, mut y) = (parts.first().copied(), parts.get(1).copied());
        // CSS Backgrounds 3: `top` and `bottom` always name the vertical axis,
        // and `left` and `right` the horizontal, in whichever order they come.
        if matches!(x, Some("top" | "bottom")) || matches!(y, Some("left" | "right")) {
            std::mem::swap(&mut x, &mut y);
        }
        layer.position_x = parse_background_position(x, true, style);
        layer.position_y = parse_background_position(y, false, style);
    });
    apply_background_list(style, "background-size", &mut layers, |layer, value| {
        layer.size = match value.trim() {
            "cover" => BackgroundSize::Cover,
            "contain" => BackgroundSize::Contain,
            "auto" => BackgroundSize::Auto,
            value => {
                let parts = value.split_whitespace().collect::<Vec<_>>();
                BackgroundSize::Explicit {
                    width: parse_background_length(parts.first().copied(), style),
                    height: parts
                        .get(1)
                        .and_then(|value| parse_background_length(Some(value), style)),
                }
            }
        }
    });
    apply_background_list(style, "background-repeat", &mut layers, |layer, value| {
        let parts = value.split_whitespace().collect::<Vec<_>>();
        if parts.first() == Some(&"repeat-x") {
            layer.repeat_x = BackgroundRepeat::Repeat;
            layer.repeat_y = BackgroundRepeat::NoRepeat;
            return;
        }
        if parts.first() == Some(&"repeat-y") {
            layer.repeat_x = BackgroundRepeat::NoRepeat;
            layer.repeat_y = BackgroundRepeat::Repeat;
            return;
        }
        layer.repeat_x = parse_background_repeat(parts.first().copied());
        layer.repeat_y = parts
            .get(1)
            .map(|value| parse_background_repeat(Some(value)))
            .unwrap_or(layer.repeat_x);
    });
    apply_background_list(style, "background-origin", &mut layers, |layer, value| {
        layer.origin = parse_background_box(value, BackgroundBox::Padding)
    });
    apply_background_list(style, "background-clip", &mut layers, |layer, value| {
        layer.clip = parse_background_box(value, BackgroundBox::Border)
    });
    let corners = style
        .background_properties
        .get("border-radius")
        .map(|value| parse_corner_radii(&css_component_text(value), style))
        .unwrap_or_default();
    let color_clip = style
        .background_properties
        .get("background-clip")
        .map(|value| split_top_level(&css_component_text(value), ','))
        .filter(|values| !values.is_empty())
        .map(|values| {
            let index = layers.len().saturating_sub(1) % values.len();
            parse_background_box(&values[index], BackgroundBox::Border)
        })
        .unwrap_or(BackgroundBox::Border);
    BackgroundStyle {
        layers,
        color_clip,
        corners,
        border: BoxEdges {
            top: style.border_width.top,
            right: style.border_width.right,
            bottom: style.border_width.bottom,
            left: style.border_width.left,
        },
        padding: BoxEdges {
            top: padding.top,
            right: padding.right,
            bottom: padding.bottom,
            left: padding.left,
        },
    }
}

fn apply_background_list(
    style: &HtmlComputedStyle,
    property: &str,
    layers: &mut [BackgroundLayer],
    mut apply: impl FnMut(&mut BackgroundLayer, &str),
) {
    let Some(value) = style.background_properties.get(property) else {
        return;
    };
    let values = split_top_level(&css_component_text(value), ',');
    if values.is_empty() {
        return;
    }
    for (index, layer) in layers.iter_mut().enumerate() {
        apply(layer, &values[index % values.len()]);
    }
}

fn parse_background_source(source: &str) -> Option<BackgroundSource> {
    let source = source.trim();
    if source == "none" {
        return None;
    }
    if let Some(inner) = function_inner(source, "url") {
        return Some(BackgroundSource::Image(
            inner.trim().trim_matches(['\'', '"']).to_string(),
        ));
    }
    if let Some(inner) = function_inner(source, "linear-gradient") {
        let mut parts = split_top_level(inner, ',');
        let angle = if let Some(angle) = parts.first().and_then(|value| parse_angle(value.trim())) {
            parts.remove(0);
            angle
        } else {
            180.0
        };
        let stops = parts
            .iter()
            .filter_map(|value| parse_gradient_stop(value))
            .collect();
        return Some(BackgroundSource::LinearGradient {
            angle_degrees: angle,
            stops,
        });
    }
    if let Some(inner) = function_inner(source, "radial-gradient") {
        let stops = split_top_level(inner, ',')
            .iter()
            .filter_map(|value| parse_gradient_stop(value))
            .collect();
        return Some(BackgroundSource::RadialGradient { stops });
    }
    None
}

fn parse_gradient_stop(value: &str) -> Option<GradientStop> {
    let mut parts = value.split_whitespace().collect::<Vec<_>>();
    let offset = parts.last().and_then(|part| {
        part.strip_suffix('%')
            .and_then(|value| value.parse::<f64>().ok())
            .map(|value| value / 100.0)
    });
    if offset.is_some() {
        parts.pop();
    }
    let color = parse_color(&[parts.join(" ")])?;
    Some(GradientStop {
        color: BackgroundColor {
            r: color.r,
            g: color.g,
            b: color.b,
            a: color.a,
        },
        offset,
    })
}

fn parse_background_position(
    value: Option<&str>,
    horizontal: bool,
    style: &HtmlComputedStyle,
) -> LengthPercent {
    match (value, horizontal) {
        (Some("left" | "top"), _) => LengthPercent::percent(0.0),
        (Some("center"), _) | (None, _) => LengthPercent::percent(0.5),
        (Some("right" | "bottom"), _) => LengthPercent::percent(1.0),
        (Some(value), _) => parse_background_length(Some(value), style).unwrap_or_default(),
    }
}

fn parse_background_length(
    value: Option<&str>,
    style: &HtmlComputedStyle,
) -> Option<LengthPercent> {
    let value = value?;
    if value == "auto" {
        return None;
    }
    if let Some(percent) = value.strip_suffix('%') {
        return percent
            .parse::<f64>()
            .ok()
            .map(|value| LengthPercent::percent(value / 100.0));
    }
    let length = if let Some(value) = value.strip_suffix("px") {
        value.parse::<f64>().ok()
    } else if let Some(value) = value.strip_suffix("em") {
        value
            .parse::<f64>()
            .ok()
            .map(|value| value * style.font.size)
    } else if value == "0" {
        Some(0.0)
    } else {
        value.parse::<f64>().ok()
    };
    length.map(LengthPercent::length)
}

fn parse_background_repeat(value: Option<&str>) -> BackgroundRepeat {
    match value {
        Some("no-repeat") => BackgroundRepeat::NoRepeat,
        Some("space") => BackgroundRepeat::Space,
        Some("round") => BackgroundRepeat::Round,
        _ => BackgroundRepeat::Repeat,
    }
}

fn parse_background_box(value: &str, default: BackgroundBox) -> BackgroundBox {
    match value.trim() {
        "border-box" => BackgroundBox::Border,
        "padding-box" => BackgroundBox::Padding,
        "content-box" => BackgroundBox::Content,
        _ => default,
    }
}

fn parse_corner_radii(source: &str, style: &HtmlComputedStyle) -> [CornerRadius; 4] {
    let halves = split_top_level(source, '/');
    let horizontal = expand_four(
        halves.first().map(String::as_str).unwrap_or_default(),
        style,
    );
    let vertical = halves
        .get(1)
        .map(|value| expand_four(value, style))
        .unwrap_or(horizontal);
    std::array::from_fn(|index| CornerRadius {
        x: horizontal[index],
        y: vertical[index],
    })
}

fn expand_four(source: &str, style: &HtmlComputedStyle) -> [LengthPercent; 4] {
    let values = source
        .split_whitespace()
        .filter_map(|value| parse_background_length(Some(value), style))
        .collect::<Vec<_>>();
    match values.as_slice() {
        [a] => [*a; 4],
        [a, b] => [*a, *b, *a, *b],
        [a, b, c] => [*a, *b, *c, *b],
        [a, b, c, d, ..] => [*a, *b, *c, *d],
        _ => [LengthPercent::default(); 4],
    }
}

fn function_inner<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let source = source.trim();
    source
        .strip_prefix(name)?
        .strip_prefix('(')?
        .strip_suffix(')')
}

fn split_top_level(source: &str, separator: char) -> Vec<String> {
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut out = Vec::new();
    for (index, character) in source.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            character if character == separator && depth == 0 => {
                out.push(source[start..index].trim().to_string());
                start = index + character.len_utf8();
            }
            _ => {}
        }
    }
    out.push(source[start..].trim().to_string());
    out.into_iter().filter(|value| !value.is_empty()).collect()
}

fn effect_style_for_layout(style: &HtmlComputedStyle, text: bool) -> EffectStyle {
    let mut effects = style.effects.clone();
    if let Some(shadow) = style.box_shadow.clone() {
        effects.filters.insert(0, shadow);
    }
    if text {
        if let Some(shadow) = style.text_shadow.clone() {
            effects.filters.insert(0, shadow);
        }
    }
    effects
}

fn parse_transform(
    value: &[String],
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> Option<Transform2D> {
    if value.first().is_some_and(|value| value == "none") {
        return Some(IDENTITY);
    }
    let mut result = IDENTITY;
    let calls = function_calls(value)?;
    if calls.is_empty() {
        return None;
    }
    for (name, arguments) in calls {
        let args = function_arguments(&arguments);
        let transform = match name.as_str() {
            "matrix" if args.len() == 6 => args
                .iter()
                .map(|value| value.parse::<f64>().ok())
                .collect::<Option<Vec<_>>>()?
                .try_into()
                .ok()?,
            "translate" => translation(
                parse_effect_length(args.first()?, style, context)?,
                args.get(1)
                    .and_then(|value| parse_effect_length(value, style, context))
                    .unwrap_or(0.0),
            ),
            "translatex" => translation(parse_effect_length(args.first()?, style, context)?, 0.0),
            "translatey" => translation(0.0, parse_effect_length(args.first()?, style, context)?),
            "scale" => {
                let x = args.first()?.parse::<f64>().ok()?;
                let y = args
                    .get(1)
                    .and_then(|value| value.parse::<f64>().ok())
                    .unwrap_or(x);
                scale(x, y)
            }
            "scalex" => scale(args.first()?.parse::<f64>().ok()?, 1.0),
            "scaley" => scale(1.0, args.first()?.parse::<f64>().ok()?),
            "rotate" => rotation(parse_angle(args.first()?)?),
            "skewx" => [
                1.0,
                0.0,
                parse_angle(args.first()?)?.to_radians().tan(),
                1.0,
                0.0,
                0.0,
            ],
            "skewy" => [
                1.0,
                parse_angle(args.first()?)?.to_radians().tan(),
                0.0,
                1.0,
                0.0,
                0.0,
            ],
            _ => return None,
        };
        result = multiply(result, transform);
    }
    Some(result)
}

fn parse_transform_origin(
    value: &[String],
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> Option<TransformOrigin> {
    let values = value
        .iter()
        .filter(|token| !matches!(token.as_str(), "," | "/"))
        .collect::<Vec<_>>();
    let first = values.first()?;
    let second = values.get(1);
    let (x, y) = if matches!(first.as_str(), "top" | "bottom") {
        (
            second
                .and_then(|value| parse_origin_component(value, true, style, context))
                .unwrap_or(OriginComponent::percent(0.5)),
            parse_origin_component(first, false, style, context)?,
        )
    } else {
        (
            parse_origin_component(first, true, style, context)?,
            second
                .and_then(|value| parse_origin_component(value, false, style, context))
                .unwrap_or(OriginComponent::percent(0.5)),
        )
    };
    Some(TransformOrigin { x, y })
}

fn parse_origin_component(
    value: &str,
    horizontal: bool,
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> Option<OriginComponent> {
    match (value, horizontal) {
        ("left", true) | ("top", false) => Some(OriginComponent::percent(0.0)),
        ("center", _) => Some(OriginComponent::percent(0.5)),
        ("right", true) | ("bottom", false) => Some(OriginComponent::percent(1.0)),
        (value, _) if value.ends_with('%') => value
            .trim_end_matches('%')
            .parse::<f64>()
            .ok()
            .map(|value| OriginComponent::percent(value / 100.0)),
        (value, _) => parse_effect_length(value, style, context).map(OriginComponent::length),
    }
}

fn parse_filter_list(
    value: &[String],
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> Vec<EffectFilter> {
    if value.first().is_some_and(|value| value == "none") {
        return Vec::new();
    }
    function_calls(value)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, arguments)| {
            let args = function_arguments(&arguments);
            match name.as_str() {
                "blur" => Some(EffectFilter::Blur {
                    radius: parse_effect_length(args.first()?, style, context)?.max(0.0),
                }),
                "drop-shadow" => parse_shadow_arguments(&args, style, context),
                "brightness" => Some(EffectFilter::Brightness {
                    amount: parse_filter_amount(args.first()?)?.max(0.0),
                }),
                "contrast" => Some(EffectFilter::Contrast {
                    amount: parse_filter_amount(args.first()?)?.max(0.0),
                }),
                "saturate" => Some(EffectFilter::Saturate {
                    amount: parse_filter_amount(args.first()?)?.max(0.0),
                }),
                "hue-rotate" => Some(EffectFilter::HueRotate {
                    angle: parse_angle(args.first()?)?,
                }),
                "invert" => Some(EffectFilter::Invert {
                    amount: parse_filter_amount(args.first()?)?.clamp(0.0, 1.0),
                }),
                "opacity" => Some(EffectFilter::Opacity {
                    amount: parse_filter_amount(args.first()?)?.clamp(0.0, 1.0),
                }),
                _ => None,
            }
        })
        .collect()
}

fn parse_shadow(
    value: &[String],
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> Option<EffectFilter> {
    if value.first().is_some_and(|value| value == "none") {
        return None;
    }
    let first_shadow = value.split(|token| token == ",").next().unwrap_or_default();
    let args = first_shadow
        .iter()
        .filter(|token| token.as_str() != "inset")
        .map(String::as_str)
        .collect::<Vec<_>>();
    parse_shadow_arguments(&args, style, context)
}

fn parse_shadow_arguments(
    args: &[&str],
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> Option<EffectFilter> {
    let color = args
        .iter()
        .find_map(|value| parse_color(&[(*value).to_string()]))
        .unwrap_or(style.color);
    let lengths = args
        .iter()
        .filter_map(|value| parse_effect_length(value, style, context))
        .collect::<Vec<_>>();
    Some(EffectFilter::DropShadow {
        dx: *lengths.first()?,
        dy: *lengths.get(1)?,
        blur: lengths.get(2).copied().unwrap_or(0.0).max(0.0),
        color: EffectColor {
            r: color.r,
            g: color.g,
            b: color.b,
            a: color.a,
        },
    })
}

fn parse_blend_mode(value: Option<&str>) -> EffectBlendMode {
    match value {
        Some("multiply") => EffectBlendMode::Multiply,
        Some("screen") => EffectBlendMode::Screen,
        Some("overlay") => EffectBlendMode::Overlay,
        Some("darken") => EffectBlendMode::Darken,
        Some("lighten") => EffectBlendMode::Lighten,
        Some("color-dodge") => EffectBlendMode::ColorDodge,
        Some("color-burn") => EffectBlendMode::ColorBurn,
        Some("hard-light") => EffectBlendMode::HardLight,
        Some("soft-light") => EffectBlendMode::SoftLight,
        Some("difference") => EffectBlendMode::Difference,
        Some("exclusion") => EffectBlendMode::Exclusion,
        Some("hue") => EffectBlendMode::Hue,
        Some("saturation") => EffectBlendMode::Saturation,
        Some("color") => EffectBlendMode::Color,
        Some("luminosity") => EffectBlendMode::Luminosity,
        _ => EffectBlendMode::Normal,
    }
}

fn parse_effect_length(
    value: &str,
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> Option<f64> {
    parse_css_length_in_context(
        &[value.to_string()],
        style.font.size,
        context.theme.body_font.size,
        context.viewport_width,
    )
}

fn parse_filter_amount(value: &str) -> Option<f64> {
    if let Some(percent) = value.strip_suffix('%') {
        return percent.parse::<f64>().ok().map(|value| value / 100.0);
    }
    value.parse().ok()
}

fn parse_angle(value: &str) -> Option<f64> {
    if let Some(value) = value.strip_suffix("deg") {
        value.parse().ok()
    } else if let Some(value) = value.strip_suffix("rad") {
        value.parse::<f64>().ok().map(|value| value.to_degrees())
    } else if let Some(value) = value.strip_suffix("turn") {
        value.parse::<f64>().ok().map(|value| value * 360.0)
    } else {
        value.parse().ok()
    }
}

fn function_calls(tokens: &[String]) -> Option<Vec<(String, String)>> {
    let source = css_component_text(tokens);
    let bytes = source.as_bytes();
    let mut index = 0;
    let mut calls = Vec::new();
    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let name_start = index;
        while index < bytes.len() && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'-')
        {
            index += 1;
        }
        if name_start == index || bytes.get(index) != Some(&b'(') {
            return None;
        }
        let name = source[name_start..index].to_ascii_lowercase();
        index += 1;
        let argument_start = index;
        let mut depth = 1usize;
        while index < bytes.len() && depth > 0 {
            match bytes[index] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            index += 1;
        }
        if depth != 0 {
            return None;
        }
        calls.push((name, source[argument_start..index - 1].to_string()));
    }
    Some(calls)
}

fn function_arguments(source: &str) -> Vec<&str> {
    source
        .split(|character: char| character == ',' || character.is_whitespace())
        .filter(|value| !value.is_empty())
        .collect()
}

fn apply_flex_flow(style: &mut HtmlComputedStyle, value: &[String]) {
    for token in value {
        match token.as_str() {
            "row" => style.flex_container.direction = FlexDirection::Row,
            "row-reverse" => style.flex_container.direction = FlexDirection::RowReverse,
            "column" => style.flex_container.direction = FlexDirection::Column,
            "column-reverse" => style.flex_container.direction = FlexDirection::ColumnReverse,
            "nowrap" => style.flex_container.wrap = FlexWrap::NoWrap,
            "wrap" => style.flex_container.wrap = FlexWrap::Wrap,
            "wrap-reverse" => style.flex_container.wrap = FlexWrap::WrapReverse,
            _ => {}
        }
    }
}

fn apply_list_style(style: &mut HtmlComputedStyle, value: &[String]) {
    for token in value {
        if token == "inside" {
            style.list_style_position = MarkerPosition::Inside;
        } else if token == "outside" {
            style.list_style_position = MarkerPosition::Outside;
        } else if let Some(counter_style) = CounterStyle::parse(token) {
            style.list_style_type = Some(counter_style);
        }
    }
}

fn parse_counter_changes(value: &[String], default_value: i64) -> Vec<CounterChange> {
    if value.first().is_some_and(|token| token == "none") {
        return Vec::new();
    }
    let tokens = value
        .iter()
        .filter(|token| !matches!(token.as_str(), "," | "(" | ")"))
        .collect::<Vec<_>>();
    let mut changes = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let name = tokens[index];
        if name.parse::<i64>().is_ok() {
            index += 1;
            continue;
        }
        let authored = tokens
            .get(index + 1)
            .and_then(|token| token.parse::<i64>().ok());
        changes.push(CounterChange {
            name: name.to_string(),
            value: authored.unwrap_or(default_value),
        });
        index += usize::from(authored.is_some()) + 1;
    }
    changes
}

fn parse_generated_content(value: &[String]) -> Option<Vec<ContentPart>> {
    if value
        .first()
        .is_some_and(|token| matches!(token.as_str(), "none" | "normal"))
    {
        return None;
    }
    let source = value.join(" ");
    let mut parts = Vec::new();
    let mut index = 0;
    let bytes = source.as_bytes();
    while index < bytes.len() {
        if bytes[index].is_ascii_whitespace() || bytes[index] == b',' {
            index += 1;
            continue;
        }
        if matches!(bytes[index], b'\'' | b'"') {
            let quote = bytes[index];
            index += 1;
            let start = index;
            while index < bytes.len() && bytes[index] != quote {
                if bytes[index] == b'\\' && index + 1 < bytes.len() {
                    index += 1;
                }
                index += 1;
            }
            let text = String::from_utf8_lossy(&bytes[start..index])
                .replace("\\\"", "\"")
                .replace("\\'", "'")
                .replace("\\\\", "\\");
            index += usize::from(index < bytes.len());
            parts.push(ContentPart::Text(text));
            continue;
        }
        let start = index;
        while index < bytes.len()
            && (bytes[index].is_ascii_alphanumeric() || matches!(bytes[index], b'-' | b'_'))
        {
            index += 1;
        }
        if start == index {
            index += 1;
            continue;
        }
        let name = source[start..index].to_ascii_lowercase();
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'(' {
            continue;
        }
        index += 1;
        let arguments_start = index;
        let mut depth = 1;
        let mut quote = None;
        while index < bytes.len() && depth > 0 {
            let byte = bytes[index];
            if let Some(active) = quote {
                if byte == active && bytes.get(index.wrapping_sub(1)) != Some(&b'\\') {
                    quote = None;
                }
            } else if matches!(byte, b'\'' | b'"') {
                quote = Some(byte);
            } else if byte == b'(' {
                depth += 1;
            } else if byte == b')' {
                depth -= 1;
            }
            index += 1;
        }
        let arguments_end = index.saturating_sub(1);
        let arguments = split_css_arguments(&source[arguments_start..arguments_end]);
        match name.as_str() {
            "attr" => {
                if let Some(attribute) = arguments.first() {
                    parts.push(ContentPart::Attribute(
                        attribute.trim().to_ascii_lowercase(),
                    ));
                }
            }
            "counter" => {
                if let Some(counter) = arguments.first() {
                    parts.push(ContentPart::Counter {
                        name: counter.trim().to_string(),
                        style: arguments
                            .get(1)
                            .and_then(|style| CounterStyle::parse(style.trim()))
                            .unwrap_or_default(),
                    });
                }
            }
            "counters" => {
                if let Some(counter) = arguments.first() {
                    parts.push(ContentPart::Counters {
                        name: counter.trim().to_string(),
                        separator: arguments
                            .get(1)
                            // Only the quotes come off: `")"` is a separator.
                            .map(|separator| separator.trim().trim_matches(['\'', '"']).to_string())
                            .unwrap_or_default(),
                        style: arguments
                            .get(2)
                            .and_then(|style| CounterStyle::parse(style.trim()))
                            .unwrap_or_default(),
                    });
                }
            }
            _ => {}
        }
    }
    (!parts.is_empty()).then_some(parts)
}

fn split_css_arguments(value: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut start = 0;
    let mut quote = None;
    for (index, character) in value.char_indices() {
        if let Some(active) = quote {
            if character == active {
                quote = None;
            }
        } else if matches!(character, '\'' | '"') {
            quote = Some(character);
        } else if character == ',' {
            values.push(value[start..index].trim().to_string());
            start = index + 1;
        }
    }
    values.push(value[start..].trim().to_string());
    values
}

fn apply_layout_gap(style: &mut HtmlComputedStyle, value: &[String], context: &HtmlStyleContext) {
    let values = value
        .iter()
        .filter(|token| token.as_str() != ",")
        .collect::<Vec<_>>();
    let parse = |token: &String| {
        parse_box_length(
            std::slice::from_ref(token),
            style,
            context,
            context.viewport_width,
        )
    };
    if let Some(row_gap) = values.first().and_then(|token| parse(token)) {
        let column_gap = values
            .get(1)
            .and_then(|token| parse(token))
            .unwrap_or(row_gap);
        style.flex_container.row_gap = row_gap;
        style.flex_container.column_gap = column_gap;
        style.grid_container.row_gap = row_gap;
        style.grid_container.column_gap = column_gap;
    }
}

fn parse_inset(
    value: &[String],
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
    horizontal: bool,
) -> Option<f64> {
    if value.first().is_some_and(|value| value == "auto") {
        return None;
    }
    parse_box_length(
        value,
        style,
        context,
        if horizontal {
            context.viewport_width
        } else {
            context.viewport_height
        },
    )
}

fn apply_inset_shorthand(
    style: &mut HtmlComputedStyle,
    value: &[String],
    context: &HtmlStyleContext,
) {
    let expanded = match value {
        [all] => [all, all, all, all],
        [vertical, horizontal] => [vertical, horizontal, vertical, horizontal],
        [top, horizontal, bottom] => [top, horizontal, bottom, horizontal],
        [top, right, bottom, left, ..] => [top, right, bottom, left],
        _ => return,
    };
    style.positioned.insets.top =
        parse_inset(std::slice::from_ref(expanded[0]), style, context, false);
    style.positioned.insets.right =
        parse_inset(std::slice::from_ref(expanded[1]), style, context, true);
    style.positioned.insets.bottom =
        parse_inset(std::slice::from_ref(expanded[2]), style, context, false);
    style.positioned.insets.left =
        parse_inset(std::slice::from_ref(expanded[3]), style, context, true);
}

fn parse_overflow(value: &[String]) -> Overflow {
    match value.first().map(String::as_str) {
        Some("hidden") => Overflow::Hidden,
        Some("auto") => Overflow::Auto,
        Some("scroll") => Overflow::Scroll,
        _ => Overflow::Visible,
    }
}

fn apply_border_spacing(
    style: &mut HtmlComputedStyle,
    value: &[String],
    context: &HtmlStyleContext,
) {
    let tokens: Vec<_> = value.iter().filter(|token| token.as_str() != ",").collect();
    let Some(horizontal) = tokens.first().and_then(|token| {
        parse_box_length(
            std::slice::from_ref(*token),
            style,
            context,
            context.viewport_width,
        )
    }) else {
        return;
    };
    let vertical = tokens
        .get(1)
        .and_then(|token| {
            parse_box_length(
                std::slice::from_ref(*token),
                style,
                context,
                context.viewport_height,
            )
        })
        .unwrap_or(horizontal);
    style.table_container.border_spacing_x = horizontal;
    style.table_container.border_spacing_y = vertical;
}

fn parse_grid_alignment(value: &[String]) -> GridAlignment {
    match value.first().map(String::as_str) {
        Some("start" | "flex-start" | "self-start" | "left") => GridAlignment::Start,
        Some("end" | "flex-end" | "self-end" | "right") => GridAlignment::End,
        Some("center") => GridAlignment::Center,
        _ => GridAlignment::Stretch,
    }
}

fn parse_grid_self_alignment(value: &[String]) -> GridSelfAlignment {
    match value.first().map(String::as_str) {
        Some("start" | "flex-start" | "self-start" | "left") => GridSelfAlignment::Start,
        Some("end" | "flex-end" | "self-end" | "right") => GridSelfAlignment::End,
        Some("center") => GridSelfAlignment::Center,
        Some("stretch") => GridSelfAlignment::Stretch,
        _ => GridSelfAlignment::Auto,
    }
}

fn parse_grid_content_alignment(value: &[String]) -> GridContentAlignment {
    match value.first().map(String::as_str) {
        Some("start" | "flex-start" | "left") => GridContentAlignment::Start,
        Some("end" | "flex-end" | "right") => GridContentAlignment::End,
        Some("center") => GridContentAlignment::Center,
        Some("space-between") => GridContentAlignment::SpaceBetween,
        Some("space-around") => GridContentAlignment::SpaceAround,
        Some("space-evenly") => GridContentAlignment::SpaceEvenly,
        _ => GridContentAlignment::Stretch,
    }
}

fn apply_place_items(style: &mut HtmlComputedStyle, value: &[String]) {
    if value.is_empty() {
        return;
    }
    style.grid_container.align_items = parse_grid_alignment(&value[..1]);
    style.grid_container.justify_items = value
        .get(1)
        .map(|_| parse_grid_alignment(&value[1..2]))
        .unwrap_or(style.grid_container.align_items);
}

fn apply_place_self(style: &mut HtmlComputedStyle, value: &[String]) {
    if value.is_empty() {
        return;
    }
    style.grid_item.align_self = parse_grid_self_alignment(&value[..1]);
    style.grid_item.justify_self = value
        .get(1)
        .map(|_| parse_grid_self_alignment(&value[1..2]))
        .unwrap_or(style.grid_item.align_self);
}

fn apply_place_content(style: &mut HtmlComputedStyle, value: &[String]) {
    if value.is_empty() {
        return;
    }
    style.grid_container.align_content = parse_grid_content_alignment(&value[..1]);
    style.grid_container.justify_content = value
        .get(1)
        .map(|_| parse_grid_content_alignment(&value[1..2]))
        .unwrap_or(style.grid_container.align_content);
}

fn parse_grid_auto_flow(value: &[String]) -> GridAutoFlow {
    let column = value.iter().any(|token| token == "column");
    let dense = value.iter().any(|token| token == "dense");
    match (column, dense) {
        (true, true) => GridAutoFlow::ColumnDense,
        (true, false) => GridAutoFlow::Column,
        (false, true) => GridAutoFlow::RowDense,
        (false, false) => GridAutoFlow::Row,
    }
}

fn parse_grid_track_list(
    value: &[String],
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> Option<Vec<GridTrack>> {
    let source = normalized_grid_track_source(value, style, context);
    GridTrack::parse_list(&source).ok()
}

fn parse_grid_track(
    value: &[String],
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> Option<GridTrack> {
    let source = normalized_grid_track_source(value, style, context);
    GridTrack::parse(&source).ok()
}

fn normalized_grid_track_source(
    value: &[String],
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> String {
    let converted = value
        .iter()
        .map(|token| {
            if token == "0" {
                return "0px".into();
            }
            if token.ends_with("em") || token.ends_with("rem") {
                return parse_css_length_in_context(
                    std::slice::from_ref(token),
                    style.font.size,
                    context.theme.body_font.size,
                    context.viewport_width,
                )
                .map(|value| format!("{value}px"))
                .unwrap_or_else(|| token.clone());
            }
            token.clone()
        })
        .collect::<Vec<_>>();
    css_component_text(&converted)
}

fn css_component_text(tokens: &[String]) -> String {
    let mut result = String::new();
    for token in tokens {
        let punctuation = matches!(token.as_str(), "(" | ")" | ",");
        let adjacent =
            result.ends_with('(') || result.ends_with(',') || token == ")" || token == ",";
        if !result.is_empty() && !punctuation && !adjacent {
            result.push(' ');
        }
        if token == "(" && result.ends_with(' ') {
            result.pop();
        }
        result.push_str(token);
    }
    result
}

fn parse_grid_template_areas(value: &[String]) -> Vec<Vec<Option<String>>> {
    value
        .iter()
        .filter(|token| !matches!(token.as_str(), "none" | "," | "/"))
        .map(|row| {
            row.trim_matches(['\'', '"'])
                .split_whitespace()
                .map(|name| (name != ".").then(|| name.to_string()))
                .collect()
        })
        .collect()
}

fn apply_grid_template(
    style: &mut HtmlComputedStyle,
    value: &[String],
    context: &HtmlStyleContext,
) {
    let Some(slash) = value.iter().position(|token| token == "/") else {
        return;
    };
    if let Some(rows) = parse_grid_track_list(&value[..slash], style, context) {
        style.grid_container.template_rows = rows;
    }
    if let Some(columns) = parse_grid_track_list(&value[slash + 1..], style, context) {
        style.grid_container.template_columns = columns;
    }
}

fn apply_grid_line(item: &mut GridItemStyle, column: bool, start: bool, value: &[String]) {
    if value.first().is_some_and(|token| token == "auto") {
        set_grid_line(item, column, start, None);
        return;
    }
    if let Some(span) = value
        .iter()
        .position(|token| token == "span")
        .and_then(|index| value.get(index + 1))
        .and_then(|token| token.parse::<usize>().ok())
        .filter(|span| *span > 0)
    {
        if column {
            item.column_span = span;
        } else {
            item.row_span = span;
        }
        return;
    }
    let line = value
        .iter()
        .find_map(|token| token.parse::<usize>().ok())
        .filter(|line| *line > 0);
    set_grid_line(item, column, start, line);
}

fn set_grid_line(item: &mut GridItemStyle, column: bool, start: bool, value: Option<usize>) {
    match (column, start) {
        (true, true) => item.column_start = value,
        (true, false) => item.column_end = value,
        (false, true) => item.row_start = value,
        (false, false) => item.row_end = value,
    }
}

fn apply_grid_axis_shorthand(item: &mut GridItemStyle, column: bool, value: &[String]) {
    let slash = value.iter().position(|token| token == "/");
    let (start, end) = slash
        .map(|index| (&value[..index], &value[index + 1..]))
        .unwrap_or((value, &[]));
    apply_grid_line(item, column, true, start);
    if !end.is_empty() {
        apply_grid_line(item, column, false, end);
    }
}

fn apply_grid_area(item: &mut GridItemStyle, value: &[String]) {
    if !value.iter().any(|token| token == "/") {
        item.area = value
            .first()
            .filter(|token| token.as_str() != "auto")
            .cloned();
        return;
    }
    let parts = value.split(|token| token == "/").collect::<Vec<_>>();
    for (index, part) in parts.into_iter().take(4).enumerate() {
        match index {
            0 => apply_grid_line(item, false, true, part),
            1 => apply_grid_line(item, true, true, part),
            2 => apply_grid_line(item, false, false, part),
            3 => apply_grid_line(item, true, false, part),
            _ => unreachable!(),
        }
    }
}

fn parse_justify_content(value: &[String]) -> JustifyContent {
    match value.first().map(String::as_str) {
        Some("end" | "flex-end" | "right") => JustifyContent::End,
        Some("center") => JustifyContent::Center,
        Some("space-between") => JustifyContent::SpaceBetween,
        Some("space-around") => JustifyContent::SpaceAround,
        Some("space-evenly") => JustifyContent::SpaceEvenly,
        _ => JustifyContent::Start,
    }
}

fn parse_align_items(value: &[String]) -> AlignItems {
    match value.first().map(String::as_str) {
        Some("start" | "flex-start" | "self-start") => AlignItems::Start,
        Some("end" | "flex-end" | "self-end") => AlignItems::End,
        Some("center") => AlignItems::Center,
        _ => AlignItems::Stretch,
    }
}

fn parse_align_self(value: &[String]) -> AlignSelf {
    match value.first().map(String::as_str) {
        Some("start" | "flex-start" | "self-start") => AlignSelf::Start,
        Some("end" | "flex-end" | "self-end") => AlignSelf::End,
        Some("center") => AlignSelf::Center,
        Some("stretch") => AlignSelf::Stretch,
        _ => AlignSelf::Auto,
    }
}

fn parse_align_content(value: &[String]) -> AlignContent {
    match value.first().map(String::as_str) {
        Some("start" | "flex-start") => AlignContent::Start,
        Some("end" | "flex-end") => AlignContent::End,
        Some("center") => AlignContent::Center,
        Some("space-between") => AlignContent::SpaceBetween,
        Some("space-around") => AlignContent::SpaceAround,
        Some("space-evenly") => AlignContent::SpaceEvenly,
        _ => AlignContent::Stretch,
    }
}

fn parse_non_negative_number(value: &[String]) -> Option<f64> {
    value
        .first()?
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
}

fn parse_flex_basis(
    value: &[String],
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> FlexBasis {
    let Some(value) = value.first() else {
        return FlexBasis::Auto;
    };
    match value.as_str() {
        "auto" => FlexBasis::Auto,
        "content" => FlexBasis::Content,
        "min-content" => FlexBasis::MinContent,
        _ if value.ends_with('%') => value
            .strip_suffix('%')
            .and_then(|value| value.parse::<f64>().ok())
            .map(|value| FlexBasis::Percent((value / 100.0).max(0.0)))
            .unwrap_or(FlexBasis::Auto),
        _ => parse_css_length_in_context(
            std::slice::from_ref(value),
            style.font.size,
            context.theme.body_font.size,
            context.viewport_width,
        )
        .map(FlexBasis::Points)
        .unwrap_or(FlexBasis::Auto),
    }
}

fn apply_flex_shorthand(
    style: &mut HtmlComputedStyle,
    value: &[String],
    context: &HtmlStyleContext,
) {
    match value.first().map(String::as_str) {
        Some("none") => {
            style.flex_item.grow = 0.0;
            style.flex_item.shrink = 0.0;
            style.flex_item.basis = FlexBasis::Auto;
            return;
        }
        Some("auto") => {
            style.flex_item.grow = 1.0;
            style.flex_item.shrink = 1.0;
            style.flex_item.basis = FlexBasis::Auto;
            return;
        }
        Some("initial") => {
            style.flex_item = FlexItemStyle::default();
            return;
        }
        _ => {}
    }
    // CSS Flexbox 7.1.1: `flex: <basis>` alone means `1 1 <basis>`.
    if let [only] = value {
        let basis = parse_flex_basis(std::slice::from_ref(only), style, context);
        if only.parse::<f64>().is_err() && basis != FlexBasis::Auto {
            style.flex_item.grow = 1.0;
            style.flex_item.shrink = 1.0;
            style.flex_item.basis = basis;
            return;
        }
    }
    let mut numbers = value
        .iter()
        .filter_map(|token| token.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0);
    if let Some(grow) = numbers.next() {
        style.flex_item.grow = grow;
        style.flex_item.shrink = numbers.next().unwrap_or(1.0);
        style.flex_item.basis = value
            .iter()
            .find(|token| token.parse::<f64>().is_err())
            .map(|token| parse_flex_basis(std::slice::from_ref(token), style, context))
            .unwrap_or(FlexBasis::Percent(0.0));
    }
}

impl Selector {
    fn pseudo_element(&self) -> Option<PseudoElement> {
        self.compounds
            .last()
            .and_then(|compound| compound.pseudo_element)
    }

    fn matches<F>(
        &self,
        node: &BrowserRenderNode,
        ancestors: &[&BrowserRenderNode],
        position: Option<NodePosition>,
        is_visited: &F,
    ) -> bool
    where
        F: Fn(&str) -> bool + ?Sized,
    {
        let Some(last) = self.compounds.last() else {
            return false;
        };
        if !last.matches(node, position, is_visited) {
            return false;
        }
        let mut ancestor_limit = ancestors.len();
        for index in (0..self.compounds.len().saturating_sub(1)).rev() {
            let relation = &self.relations[index];
            let compound = &self.compounds[index];
            match relation {
                SelectorRelation::Child => {
                    if ancestor_limit == 0 {
                        return false;
                    }
                    ancestor_limit -= 1;
                    if !compound.matches(ancestors[ancestor_limit], None, is_visited) {
                        return false;
                    }
                }
                SelectorRelation::Descendant => {
                    let Some(found) = (0..ancestor_limit)
                        .rev()
                        .find(|position| compound.matches(ancestors[*position], None, is_visited))
                    else {
                        return false;
                    };
                    ancestor_limit = found;
                }
                SelectorRelation::Unsupported => return false,
            }
        }
        true
    }

    fn matches_virtual_body(&self) -> bool {
        self.compounds.len() == 1
            && self.compounds[0].tag.as_deref() == Some("body")
            && self.compounds[0].id.is_none()
            && self.compounds[0].classes.is_empty()
            && self.compounds[0].attributes.is_empty()
            && self.compounds[0].link_state.is_none()
            && self.compounds[0].structural.is_empty()
            && self.compounds[0].pseudo_element.is_none()
    }
}

impl CompoundSelector {
    fn matches<F>(
        &self,
        node: &BrowserRenderNode,
        position: Option<NodePosition>,
        is_visited: &F,
    ) -> bool
    where
        F: Fn(&str) -> bool + ?Sized,
    {
        if self
            .tag
            .as_deref()
            .is_some_and(|tag| tag != "*" && node.name.as_deref() != Some(tag))
        {
            return false;
        }
        if self
            .id
            .as_deref()
            .is_some_and(|id| node.id.as_deref() != Some(id))
        {
            return false;
        }
        if self
            .classes
            .iter()
            .any(|class| !node.classes.iter().any(|candidate| candidate == class))
        {
            return false;
        }
        if self
            .attributes
            .iter()
            .any(|selector| !selector.matches(node))
        {
            return false;
        }
        if self
            .structural
            .iter()
            .any(|selector| !selector.matches(position))
        {
            return false;
        }
        match self.link_state {
            Some(LinkState::Link) => node.role == "link",
            Some(LinkState::Visited) => {
                node.role == "link"
                    && node
                        .resolved_href
                        .as_deref()
                        .or(node.href.as_deref())
                        .is_some_and(is_visited)
            }
            None => true,
        }
    }
}

impl AttributeSelector {
    fn matches(&self, node: &BrowserRenderNode) -> bool {
        let Some(actual) = node_attribute(node, &self.name) else {
            return false;
        };
        let Some(expected) = self.value.as_deref() else {
            return true;
        };
        let (actual, expected) = if self.case_insensitive {
            (actual.to_ascii_lowercase(), expected.to_ascii_lowercase())
        } else {
            (actual, expected.to_string())
        };
        match self.operator.as_deref() {
            Some("=") => actual == expected,
            Some("~=") => actual.split_whitespace().any(|part| part == expected),
            Some("|=") => actual == expected || actual.starts_with(&format!("{expected}-")),
            Some("^=") => actual.starts_with(&expected),
            Some("$=") => actual.ends_with(&expected),
            Some("*=") => actual.contains(&expected),
            None => true,
            _ => false,
        }
    }
}

impl StructuralPseudo {
    fn matches(self, position: Option<NodePosition>) -> bool {
        let Some(position) = position else {
            return false;
        };
        match self {
            Self::First => position.index == 1,
            Self::Last => position.index == position.count,
            Self::Nth(index) => position.index == index,
        }
    }
}

fn collect_style_rules(node: &GrammarASTNode, media: &[Vec<String>], rules: &mut Vec<StyleRule>) {
    match node.rule_name.as_str() {
        "qualified_rule" => {
            if let Some(mut rule) = parse_style_rule(node) {
                rule.media = media.to_vec();
                rules.push(rule);
            }
            return;
        }
        "at_rule" => {
            let keyword = node.children.iter().find_map(|child| match child {
                ASTNodeOrToken::Token(token) => Some(token.value.as_str()),
                ASTNodeOrToken::Node(_) => None,
            });
            let prelude = child_nodes(node)
                .into_iter()
                .find(|child| child.rule_name == "at_prelude")
                .map(descendant_tokens)
                .unwrap_or_default();
            if keyword == Some("@media") {
                let mut nested_media = media.to_vec();
                nested_media.push(prelude);
                for child in child_nodes(node) {
                    if child.rule_name == "block" {
                        collect_style_rules(child, &nested_media, rules);
                    }
                }
            }
            return;
        }
        _ => {}
    }
    for child in child_nodes(node) {
        collect_style_rules(child, media, rules);
    }
}

fn collect_stylesheet_imports(node: &GrammarASTNode, imports: &mut Vec<HtmlStylesheetImport>) {
    if node.rule_name == "qualified_rule" {
        return;
    }
    if node.rule_name == "at_rule" {
        let keyword = node.children.iter().find_map(|child| match child {
            ASTNodeOrToken::Token(token) => Some(token.value.as_str()),
            ASTNodeOrToken::Node(_) => None,
        });
        if keyword == Some("@import") {
            if let Some(prelude) = child_nodes(node)
                .into_iter()
                .find(|child| child.rule_name == "at_prelude")
                .map(descendant_tokens)
                .and_then(parse_stylesheet_import)
            {
                imports.push(prelude);
            }
        }
        return;
    }
    for child in child_nodes(node) {
        collect_stylesheet_imports(child, imports);
    }
}

fn parse_stylesheet_import(tokens: Vec<String>) -> Option<HtmlStylesheetImport> {
    let href_index = tokens
        .iter()
        .position(|token| {
            token.starts_with(['\'', '"']) || token.starts_with("url(") || token == "url"
        })
        .or((!tokens.is_empty()).then_some(0))?;
    let token = &tokens[href_index];
    let (href, consumed) = if token == "url" || token == "url(" {
        let value = tokens.get(href_index + 1)?;
        (trim_css_string(value), 2)
    } else if let Some(value) = token.strip_prefix("url(") {
        (trim_css_string(value.trim_end_matches(')')), 1)
    } else {
        (trim_css_string(token), 1)
    };
    if href.is_empty() {
        return None;
    }
    let media = tokens[href_index + consumed..]
        .iter()
        .filter(|token| token.as_str() != ")")
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    Some(HtmlStylesheetImport {
        href,
        media: (!media.trim().is_empty()).then(|| media.trim().to_string()),
    })
}

fn parse_style_rule(node: &GrammarASTNode) -> Option<StyleRule> {
    let selector_list = child_nodes(node)
        .into_iter()
        .find(|child| child.rule_name == "selector_list")?;
    let block = child_nodes(node)
        .into_iter()
        .find(|child| child.rule_name == "block")?;
    let selectors = child_nodes(selector_list)
        .into_iter()
        .filter(|child| child.rule_name == "complex_selector")
        .filter_map(parse_selector)
        .collect::<Vec<_>>();
    let mut declarations = Vec::new();
    collect_direct_declarations(block, &mut declarations);
    (!selectors.is_empty() && !declarations.is_empty()).then_some(StyleRule {
        selectors,
        declarations,
        media: Vec::new(),
    })
}

fn parse_inline_declarations(source: &str) -> Result<Vec<Declaration>, HtmlStyleError> {
    // CSS Syntax makes the last semicolon of a declaration list optional, and
    // the grammar rejects the empty declaration that appending one would make.
    let source = source.trim_end_matches(|c: char| c == ';' || c.is_ascii_whitespace());
    let stylesheet = HtmlAuthorStylesheet::parse(&format!("* {{{source};}}"))?;
    Ok(stylesheet
        .rules
        .into_iter()
        .next()
        .map(|rule| rule.declarations)
        .unwrap_or_default())
}

fn collect_direct_declarations(node: &GrammarASTNode, declarations: &mut Vec<Declaration>) {
    if node.rule_name == "qualified_rule" || node.rule_name == "at_rule" {
        return;
    }
    if node.rule_name == "declaration" {
        let property = descendant_named_node(node, "property")
            .and_then(|property| descendant_tokens(property).first().cloned());
        let value = descendant_named_node(node, "value_list").map(descendant_css_value_tokens);
        if let (Some(property), Some(value)) = (property, value) {
            declarations.push(Declaration {
                property: property.to_ascii_lowercase(),
                value,
                important: descendant_named_node(node, "priority").is_some(),
            });
        }
        return;
    }
    for child in child_nodes(node) {
        collect_direct_declarations(child, declarations);
    }
}

fn parse_selector(node: &GrammarASTNode) -> Option<Selector> {
    let mut compounds = Vec::new();
    let mut relations = Vec::new();
    for child in child_nodes(node) {
        match child.rule_name.as_str() {
            "compound_selector" => {
                if !compounds.is_empty() && relations.len() < compounds.len() {
                    relations.push(SelectorRelation::Descendant);
                }
                compounds.push(parse_compound_selector(child));
            }
            "combinator" => {
                let relation = match descendant_tokens(child).first().map(String::as_str) {
                    Some(">") => SelectorRelation::Child,
                    Some("+" | "~") => SelectorRelation::Unsupported,
                    _ => SelectorRelation::Descendant,
                };
                if !compounds.is_empty() {
                    if relations.len() == compounds.len() {
                        relations.pop();
                    }
                    relations.push(relation);
                }
            }
            _ => {}
        }
    }
    if compounds.is_empty() {
        return None;
    }
    while relations.len() + 1 < compounds.len() {
        relations.push(SelectorRelation::Descendant);
    }
    let specificity = compounds.iter().fold((0, 0, 0), |mut total, compound| {
        total.0 += u16::from(compound.id.is_some());
        total.1 += compound.classes.len() as u16
            + compound.attributes.len() as u16
            + compound.structural.len() as u16
            + u16::from(compound.link_state.is_some());
        total.2 += u16::from(compound.tag.as_deref().is_some_and(|tag| tag != "*"));
        total.2 += u16::from(compound.pseudo_element.is_some());
        total
    });
    Some(Selector {
        compounds,
        relations,
        specificity,
    })
}

fn parse_compound_selector(node: &GrammarASTNode) -> CompoundSelector {
    let mut compound = CompoundSelector::default();
    collect_compound_parts(node, &mut compound);
    compound
}

fn collect_compound_parts(node: &GrammarASTNode, compound: &mut CompoundSelector) {
    for child in child_nodes(node) {
        match child.rule_name.as_str() {
            "simple_selector" => {
                compound.tag = descendant_tokens(child)
                    .first()
                    .map(|tag| tag.to_ascii_lowercase())
            }
            "class_selector" => {
                if let Some(class) = descendant_tokens(child).get(1) {
                    compound.classes.push(class.clone());
                }
            }
            "id_selector" => {
                compound.id = descendant_tokens(child)
                    .first()
                    .map(|id| id.trim_start_matches('#').to_string())
            }
            "attribute_selector" => {
                if let Some(selector) = parse_attribute_selector(&descendant_tokens(child)) {
                    compound.attributes.push(selector);
                }
            }
            "pseudo_class" => {
                let tokens = descendant_tokens(child);
                if tokens.iter().any(|token| token == "visited") {
                    compound.link_state = Some(LinkState::Visited);
                } else if tokens.iter().any(|token| token == "link") {
                    compound.link_state = Some(LinkState::Link);
                } else if tokens.iter().any(|token| token == "first-child") {
                    compound.structural.push(StructuralPseudo::First);
                } else if tokens.iter().any(|token| token == "last-child") {
                    compound.structural.push(StructuralPseudo::Last);
                } else if tokens.iter().any(|token| token.starts_with("nth-child")) {
                    if let Some(index) = tokens.iter().find_map(|token| token.parse().ok()) {
                        compound.structural.push(StructuralPseudo::Nth(index));
                    }
                }
            }
            "pseudo_element" => {
                compound.pseudo_element = descendant_tokens(child).iter().find_map(|token| {
                    match token.trim_start_matches(':') {
                        "before" => Some(PseudoElement::Before),
                        "after" => Some(PseudoElement::After),
                        "marker" => Some(PseudoElement::Marker),
                        _ => None,
                    }
                });
            }
            _ => collect_compound_parts(child, compound),
        }
    }
}

fn parse_attribute_selector(tokens: &[String]) -> Option<AttributeSelector> {
    let tokens = tokens
        .iter()
        .filter(|token| !matches!(token.as_str(), "[" | "]"))
        .collect::<Vec<_>>();
    let name = tokens.first()?.to_ascii_lowercase();
    let operator_index = tokens
        .iter()
        .position(|token| matches!(token.as_str(), "=" | "~=" | "|=" | "^=" | "$=" | "*="));
    let operator = operator_index.map(|index| tokens[index].to_string());
    let value = operator_index
        .and_then(|index| tokens.get(index + 1))
        .map(|value| trim_css_string(value));
    let case_insensitive = operator_index
        .and_then(|index| tokens.get(index + 2))
        .is_some_and(|flag| flag.eq_ignore_ascii_case("i"));
    Some(AttributeSelector {
        name,
        operator,
        value,
        case_insensitive,
    })
}

fn child_nodes(node: &GrammarASTNode) -> Vec<&GrammarASTNode> {
    node.children
        .iter()
        .filter_map(|child| match child {
            ASTNodeOrToken::Node(node) => Some(node),
            ASTNodeOrToken::Token(_) => None,
        })
        .collect()
}

fn descendant_named_node<'a>(node: &'a GrammarASTNode, name: &str) -> Option<&'a GrammarASTNode> {
    if node.rule_name == name {
        return Some(node);
    }
    child_nodes(node)
        .into_iter()
        .find_map(|child| descendant_named_node(child, name))
}

fn descendant_tokens(node: &GrammarASTNode) -> Vec<String> {
    let mut tokens = Vec::new();
    collect_tokens(node, &mut tokens);
    tokens
}

fn descendant_css_value_tokens(node: &GrammarASTNode) -> Vec<String> {
    let mut tokens = Vec::new();
    collect_css_value_tokens(node, &mut tokens);
    tokens
}

fn collect_css_value_tokens(node: &GrammarASTNode, tokens: &mut Vec<String>) {
    for child in &node.children {
        match child {
            ASTNodeOrToken::Node(node) => collect_css_value_tokens(node, tokens),
            ASTNodeOrToken::Token(token) if token.type_ == TokenType::String => {
                tokens.push(format!("{:?}", token.value));
            }
            ASTNodeOrToken::Token(token) => tokens.push(token.value.clone()),
        }
    }
}

fn collect_tokens(node: &GrammarASTNode, tokens: &mut Vec<String>) {
    for child in &node.children {
        match child {
            ASTNodeOrToken::Node(node) => collect_tokens(node, tokens),
            ASTNodeOrToken::Token(token) => tokens.push(token.value.clone()),
        }
    }
}

fn node_attribute(node: &BrowserRenderNode, name: &str) -> Option<String> {
    match name {
        "id" => node.id.clone(),
        "class" => (!node.classes.is_empty()).then(|| node.classes.join(" ")),
        "style" => node.style.clone(),
        "title" => node.title.clone(),
        "lang" => node.lang.clone(),
        "dir" => node.dir.clone(),
        "href" => node.href.clone(),
        "target" => node.target.clone(),
        "rel" => node.rel.clone(),
        "src" => node.src.clone(),
        "alt" => node.alt.clone(),
        "width" => node.width.clone(),
        "height" => node.height.clone(),
        "type" => node.type_hint.clone(),
        "media" => node.media.clone(),
        "value" => node.value.clone(),
        "placeholder" => node.placeholder.clone(),
        "disabled" if node.disabled => Some(String::new()),
        "required" if node.required => Some(String::new()),
        "readonly" if node.readonly => Some(String::new()),
        "checked" if node.checked => Some(String::new()),
        "selected" if node.selected => Some(String::new()),
        "multiple" if node.multiple => Some(String::new()),
        "hidden" if node.hidden => Some(String::new()),
        "open" if node.open => Some(String::new()),
        _ => None,
    }
}

fn rule_media_applies(rule: &StyleRule, context: &HtmlStyleContext) -> bool {
    rule.media.iter().all(|query| {
        media_query_list_applies(query, context.viewport_width, context.viewport_height)
    })
}

fn media_query_list_applies(tokens: &[String], width: f64, height: f64) -> bool {
    let query = tokens.join(" ").to_ascii_lowercase();
    query.split(',').any(|candidate| {
        let candidate = candidate.trim();
        if candidate.starts_with("not ") || candidate.contains("print") {
            return false;
        }
        let type_applies =
            candidate.contains("screen") || candidate.contains("all") || candidate.starts_with('(');
        type_applies
            && media_feature_applies(candidate, "min-width", width, |actual, limit| {
                actual >= limit
            })
            && media_feature_applies(candidate, "max-width", width, |actual, limit| {
                actual <= limit
            })
            && media_feature_applies(candidate, "min-height", height, |actual, limit| {
                actual >= limit
            })
            && media_feature_applies(candidate, "max-height", height, |actual, limit| {
                actual <= limit
            })
    })
}

fn media_feature_applies(
    query: &str,
    feature: &str,
    actual: f64,
    compare: impl Fn(f64, f64) -> bool,
) -> bool {
    let Some(index) = query.find(feature) else {
        return true;
    };
    let remainder = &query[index + feature.len()..];
    let value = remainder
        .trim_start_matches([' ', ':'])
        .split(|character: char| character == ')' || character.is_whitespace())
        .find(|part| !part.is_empty())
        .and_then(|part| parse_css_length(&[part.to_string()]));
    value.is_some_and(|limit| compare(actual, limit))
}

fn expand_declaration(declaration: &Declaration) -> Vec<(String, Vec<String>)> {
    if declaration.property == "border" {
        let mut expanded = Vec::new();
        if let Some(width) = declaration
            .value
            .iter()
            .find(|token| parse_css_length(&[(*token).clone()]).is_some())
        {
            expanded.push(("border-width".into(), vec![width.clone()]));
        }
        if let Some(color) = declaration
            .value
            .iter()
            .find(|token| parse_color(&[(*token).clone()]).is_some())
        {
            expanded.push(("border-color".into(), vec![color.clone()]));
        }
        if let Some(style) = declaration
            .value
            .iter()
            .find(|token| is_border_style(token))
        {
            expanded.push(("border-style".into(), vec![style.clone()]));
        }
        return expanded;
    }
    if let Some(side) = declaration
        .property
        .strip_prefix("border-")
        .filter(|side| matches!(*side, "top" | "right" | "bottom" | "left"))
    {
        let mut expanded = Vec::new();
        if let Some(width) = declaration
            .value
            .iter()
            .find(|token| parse_css_length(&[(*token).clone()]).is_some())
        {
            expanded.push((format!("border-{side}-width"), vec![width.clone()]));
        }
        if let Some(color) = declaration
            .value
            .iter()
            .find(|token| parse_color(&[(*token).clone()]).is_some())
        {
            expanded.push((format!("border-{side}-color"), vec![color.clone()]));
        }
        if let Some(style) = declaration
            .value
            .iter()
            .find(|token| is_border_style(token))
        {
            expanded.push((format!("border-{side}-style"), vec![style.clone()]));
        }
        return expanded;
    }
    if matches!(
        declaration.property.as_str(),
        "border-width" | "border-color" | "border-style"
    ) {
        let Some(values) = expand_edge_values(&declaration.value) else {
            return Vec::new();
        };
        let suffix = declaration.property.trim_start_matches("border-");
        return ["top", "right", "bottom", "left"]
            .into_iter()
            .zip(values)
            .map(|(side, value)| (format!("border-{side}-{suffix}"), vec![value]))
            .collect();
    }
    if !matches!(declaration.property.as_str(), "margin" | "padding") {
        return vec![(declaration.property.clone(), declaration.value.clone())];
    }
    let Some(edges) = expand_edge_values(&declaration.value) else {
        return Vec::new();
    };
    ["top", "right", "bottom", "left"]
        .into_iter()
        .zip(edges)
        .map(|(side, value)| (format!("{}-{side}", declaration.property), vec![value]))
        .collect()
}

fn is_border_style(value: &str) -> bool {
    matches!(
        value,
        "none" | "hidden" | "solid" | "dashed" | "dotted" | "double"
    )
}

fn expand_edge_values(value: &[String]) -> Option<[String; 4]> {
    let values = value
        .iter()
        .filter(|token| token.as_str() != ",")
        .take(4)
        .cloned()
        .collect::<Vec<_>>();
    match values.as_slice() {
        [all] => Some([all.clone(), all.clone(), all.clone(), all.clone()]),
        [vertical, horizontal] => Some([
            vertical.clone(),
            horizontal.clone(),
            vertical.clone(),
            horizontal.clone(),
        ]),
        [top, horizontal, bottom] => Some([
            top.clone(),
            horizontal.clone(),
            bottom.clone(),
            horizontal.clone(),
        ]),
        [top, right, bottom, left] => {
            Some([top.clone(), right.clone(), bottom.clone(), left.clone()])
        }
        _ => None,
    }
}

fn resolve_css_value(
    value: &[String],
    custom_properties: &HashMap<String, Vec<String>>,
    depth: usize,
) -> Option<Vec<String>> {
    if depth > 16 {
        return None;
    }
    let Some(var_index) = value
        .iter()
        .position(|token| token == "var" || token.starts_with("var("))
    else {
        return Some(value.to_vec());
    };
    let name_index = value[var_index..]
        .iter()
        .position(|token| token.starts_with("--"))?
        + var_index;
    let name = &value[name_index];
    let end_index = value[name_index..]
        .iter()
        .position(|token| token == ")")
        .map(|index| name_index + index)
        .unwrap_or(name_index);
    let replacement = custom_properties.get(name).cloned().or_else(|| {
        value[name_index + 1..=end_index]
            .iter()
            .position(|token| token == ",")
            .map(|comma| value[name_index + 2 + comma..end_index].to_vec())
    })?;
    let mut resolved = value[..var_index].to_vec();
    resolved.extend(replacement);
    resolved.extend_from_slice(&value[end_index.saturating_add(1)..]);
    resolve_css_value(&resolved, custom_properties, depth + 1)
}

#[derive(Clone, Copy)]
enum EdgeSide {
    Top,
    Right,
    Bottom,
    Left,
}

impl EdgeSide {
    fn index(self) -> usize {
        match self {
            Self::Top => 0,
            Self::Right => 1,
            Self::Bottom => 2,
            Self::Left => 3,
        }
    }
}

fn set_edge(edges: &mut Option<Edges>, side: EdgeSide, value: Option<f64>) {
    let Some(value) = value else {
        return;
    };
    let edges = edges.get_or_insert_with(Edges::default);
    match side {
        EdgeSide::Top => edges.top = value,
        EdgeSide::Right => edges.right = value,
        EdgeSide::Bottom => edges.bottom = value,
        EdgeSide::Left => edges.left = value,
    }
}

fn trim_css_string(value: &str) -> String {
    value
        .trim()
        .trim_matches(['\'', '"'])
        .trim_end_matches(')')
        .to_string()
}

fn finite_non_negative(value: f64) -> f64 {
    if value.is_finite() && value >= 0.0 {
        value
    } else {
        0.0
    }
}

fn parse_css_length(value: &[String]) -> Option<f64> {
    let value = value.first()?.trim();
    if value == "0" {
        return Some(0.0);
    }
    value
        .strip_suffix("px")?
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
}

fn parse_css_length_in_context(
    value: &[String],
    em_size: f64,
    rem_size: f64,
    percentage_basis: f64,
) -> Option<f64> {
    let value = value.first()?.trim().to_ascii_lowercase();
    if value == "0" {
        return Some(0.0);
    }
    let (number, scale) = if let Some(number) = value.strip_suffix("rem") {
        (number, rem_size)
    } else if let Some(number) = value.strip_suffix("em") {
        (number, em_size)
    } else if let Some(number) = value.strip_suffix("px") {
        (number, 1.0)
    } else {
        let number = value.strip_suffix('%')?;
        (number, percentage_basis / 100.0)
    };
    number
        .parse::<f64>()
        .ok()
        .map(|number| number * scale)
        .filter(|value| value.is_finite() && *value >= 0.0)
}

fn parse_percentage(value: &[String]) -> Option<f64> {
    value
        .first()?
        .trim()
        .strip_suffix('%')?
        .parse::<f64>()
        .ok()
        .map(|value| value / 100.0)
        .filter(|value| value.is_finite() && *value >= 0.0)
}

fn parse_aspect_ratio(value: &[String]) -> Option<f64> {
    let authored = value
        .iter()
        .filter(|token| token.as_str() != "auto")
        .cloned()
        .collect::<String>();
    let (numerator, denominator) = authored.split_once('/').unwrap_or((authored.as_str(), "1"));
    let numerator = numerator.parse::<f64>().ok()?;
    let denominator = denominator.parse::<f64>().ok()?;
    let ratio = numerator / denominator;
    (ratio.is_finite() && ratio > 0.0).then_some(ratio)
}

fn parse_box_length(
    value: &[String],
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
    percentage_basis: f64,
) -> Option<f64> {
    parse_css_length_in_context(
        value,
        style.font.size,
        context.theme.body_font.size,
        percentage_basis,
    )
}

fn apply_width_value(style: &mut HtmlComputedStyle, value: &[String], context: &HtmlStyleContext) {
    style.width_auto = value.first().is_some_and(|value| value == "auto");
    style.width_percent = parse_percentage(value);
    style.width = if style.width_percent.is_some() || style.width_auto {
        None
    } else {
        parse_box_length(value, style, context, context.viewport_width)
    };
}

fn apply_edge_value(
    style: &mut HtmlComputedStyle,
    side: EdgeSide,
    value: &[String],
    context: &HtmlStyleContext,
    margin: bool,
) {
    if margin && value.first().is_some_and(|value| value == "auto") {
        style.margin_auto[side.index()] = true;
        set_edge(&mut style.margin, side, Some(0.0));
        return;
    }
    let length = parse_box_length(value, style, context, context.viewport_width);
    if margin {
        set_edge(&mut style.margin, side, length);
    } else {
        set_edge(&mut style.padding, side, length);
    }
}

fn apply_border_width(
    style: &mut HtmlComputedStyle,
    side: EdgeSide,
    value: &[String],
    context: &HtmlStyleContext,
) {
    if let Some(width) = parse_box_length(value, style, context, context.viewport_width) {
        match side {
            EdgeSide::Top => style.border_width.top = width,
            EdgeSide::Right => style.border_width.right = width,
            EdgeSide::Bottom => style.border_width.bottom = width,
            EdgeSide::Left => style.border_width.left = width,
        }
    }
}

fn apply_border_color(style: &mut HtmlComputedStyle, side: EdgeSide, value: &[String]) {
    style.border_color[side.index()] = parse_color(value);
}

fn apply_border_style(style: &mut HtmlComputedStyle, side: EdgeSide, value: &[String]) {
    if let Some(value) = value.first().filter(|value| is_border_style(value)) {
        style.border_style[side.index()] = value.clone();
    }
}

fn parse_color(value: &[String]) -> Option<Color> {
    let value = value.first()?.to_ascii_lowercase();
    match value.as_str() {
        "black" => Some(rgb(0, 0, 0)),
        "white" => Some(rgb(255, 255, 255)),
        "red" => Some(rgb(255, 0, 0)),
        "green" => Some(rgb(0, 128, 0)),
        "blue" => Some(rgb(0, 0, 255)),
        "yellow" => Some(rgb(255, 255, 0)),
        "gray" | "grey" => Some(rgb(128, 128, 128)),
        "silver" => Some(rgb(192, 192, 192)),
        "maroon" => Some(rgb(128, 0, 0)),
        "navy" => Some(rgb(0, 0, 128)),
        "purple" => Some(rgb(128, 0, 128)),
        "teal" => Some(rgb(0, 128, 128)),
        _ if value.starts_with('#') => parse_hex_color(&value),
        _ => None,
    }
}

fn parse_hex_color(value: &str) -> Option<Color> {
    let hex = value.strip_prefix('#')?;
    match hex.len() {
        3 => Some(rgb(
            u8::from_str_radix(&hex[0..1].repeat(2), 16).ok()?,
            u8::from_str_radix(&hex[1..2].repeat(2), 16).ok()?,
            u8::from_str_radix(&hex[2..3].repeat(2), 16).ok()?,
        )),
        6 => Some(rgb(
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
        )),
        _ => None,
    }
}

fn never_visited(_url: &str) -> bool {
    false
}

fn apply_size_hints(
    layout: &mut LayoutNode,
    node: &BrowserRenderNode,
    style: &HtmlComputedStyle,
    display: &str,
) {
    let horizontal_insets = style.padding.unwrap_or_default().left
        + style.padding.unwrap_or_default().right
        + style.border_width.left
        + style.border_width.right;
    if let Some(fraction) = style.width_percent {
        layout.width = Some(SizeValue::Percent(fraction));
    } else if let Some(width) = style
        .width
        .or_else(|| parse_dimension(node.width.as_deref()))
    {
        let width = if style.box_sizing == "content-box" {
            width + horizontal_insets
        } else {
            width
        };
        layout.width = Some(SizeValue::Fixed(width));
    } else if display == "block"
        || display == "list-item"
        || display == "flex"
        || display == "grid"
        || display.starts_with("table")
    {
        layout.width = Some(SizeValue::Fill);
    } else if layout.width.is_none() {
        layout.width = Some(SizeValue::Wrap);
    }

    if let Some(height) = style
        .height
        .or_else(|| parse_dimension(node.height.as_deref()))
    {
        layout.height = Some(SizeValue::Fixed(height));
    } else if layout.height.is_none() {
        layout.height = Some(SizeValue::Wrap);
    }
    layout.min_width = style.min_width;
    layout.max_width = style.max_width;
    layout.min_height = style.min_height;
    layout.max_height = style.max_height;
}

fn apply_spacing(
    layout: &mut LayoutNode,
    node: &BrowserRenderNode,
    theme: &HtmlTheme,
    style: &HtmlComputedStyle,
) {
    if let Some(margin) = style.margin {
        layout.margin = Some(margin);
        return;
    }
    let spacing = if node.role == "heading" {
        theme.heading_spacing
    } else if matches!(
        node.role.as_str(),
        "paragraph" | "preformatted" | "list" | "quote_block" | "description_list" | "figure"
    ) {
        theme.block_spacing
    } else {
        0.0
    };
    if spacing > 0.0 {
        layout.margin = Some(edges_xy(0.0, spacing / 2.0));
    }
}

fn parse_dimension(value: Option<&str>) -> Option<f64> {
    value?
        .trim()
        .trim_end_matches("px")
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
}

fn table_item_for_node(node: &BrowserRenderNode, style: &HtmlComputedStyle) -> TableItemStyle {
    let mut item = style.table_item.clone();
    item.column_span = positive_attribute(node.colspan.as_deref())
        .or_else(|| positive_attribute(node.span.as_deref()))
        .unwrap_or(item.column_span)
        .min(1024);
    item.row_span = positive_attribute(node.rowspan.as_deref())
        .unwrap_or(item.row_span)
        .min(65_534);
    item.section_kind = node.table_section_kind.clone();
    item
}

fn positive_attribute(value: Option<&str>) -> Option<usize> {
    value?
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|value| *value > 0)
}

fn html_ext(
    node: &BrowserRenderNode,
    disclosure_index: Option<usize>,
    top_layer_index: Option<usize>,
    top_layer_kind: Option<&str>,
    focus_order: Option<usize>,
    access_order: Option<usize>,
) -> ExtValue {
    let mut values = HashMap::new();
    values.insert("role".into(), ExtValue::Str(node.role.clone()));
    values.insert("display".into(), ExtValue::Str(node.display.clone()));
    insert_optional(&mut values, "tag", node.name.as_deref());
    insert_optional(&mut values, "id", node.id.as_deref());
    insert_optional(
        &mut values,
        "accessibleName",
        node.accessible_name.as_deref(),
    );
    insert_optional(&mut values, "authoredRole", node.authored_role.as_deref());
    if let Some(target) = node
        .command_for
        .as_deref()
        .or(node.popover_target.as_deref())
    {
        values.insert("activationTarget".into(), ExtValue::Str(target.into()));
        values.insert(
            "activationCommand".into(),
            ExtValue::Str(node.command.clone().unwrap_or_else(|| {
                format!(
                    "popover-{}",
                    node.popover_target_action.as_deref().unwrap_or("toggle")
                )
            })),
        );
    }
    if !node.accesskey.is_empty() {
        values.insert(
            "accessKeys".into(),
            ExtValue::List(node.accesskey.iter().cloned().map(ExtValue::Str).collect()),
        );
    }
    insert_optional(&mut values, "editingMode", node.editing_mode.as_deref());
    insert_optional(&mut values, "name", node.anchor_name.as_deref());
    insert_optional(
        &mut values,
        "disclosureKind",
        node.disclosure_kind.as_deref(),
    );
    values.insert("open".into(), ExtValue::Bool(node.open));
    if let Some(order) = focus_order {
        values.insert("focusOrder".into(), ExtValue::Int(order as i64));
        values.insert(
            "tabIndex".into(),
            ExtValue::Int(sequential_focus_order(node).unwrap_or_default() as i64),
        );
    }
    if let Some(order) = access_order {
        values.insert("accessOrder".into(), ExtValue::Int(order as i64));
    }
    if let Some(index) = disclosure_index {
        values.insert("disclosureIndex".into(), ExtValue::Int(index as i64));
    }
    if let (Some(index), Some(kind)) = (top_layer_index, top_layer_kind) {
        values.insert("topLayerIndex".into(), ExtValue::Int(index as i64));
        values.insert("topLayerKind".into(), ExtValue::Str(kind.into()));
        values.insert("topLayer".into(), ExtValue::Bool(true));
        values.insert(
            "topLayerModal".into(),
            ExtValue::Bool(kind == "dialog" && node.aria_modal.as_deref() == Some("true")),
        );
        insert_optional(&mut values, "popover", node.popover.as_deref());
    }
    insert_optional(
        &mut values,
        "href",
        node.resolved_href.as_deref().or(node.href.as_deref()),
    );
    insert_optional(&mut values, "target", node.target.as_deref());
    insert_optional(
        &mut values,
        "effectiveTarget",
        node.effective_target.as_deref(),
    );
    insert_optional(&mut values, "download", node.download.as_deref());
    values.insert(
        "relOpener".into(),
        ExtValue::Bool(node.rel_tokens.iter().any(|token| token == "opener")),
    );
    values.insert(
        "relNoopener".into(),
        ExtValue::Bool(node.rel_tokens.iter().any(|token| token == "noopener")),
    );
    values.insert(
        "relNoreferrer".into(),
        ExtValue::Bool(node.rel_tokens.iter().any(|token| token == "noreferrer")),
    );
    insert_optional(&mut values, "labelFor", node.label_for.as_deref());
    insert_optional(&mut values, "lang", node.lang.as_deref());
    insert_optional(&mut values, "dir", node.dir.as_deref());
    insert_optional(&mut values, "alt", node.alt.as_deref());
    insert_optional(&mut values, "colspan", node.colspan.as_deref());
    insert_optional(&mut values, "rowspan", node.rowspan.as_deref());
    insert_optional(
        &mut values,
        "sectionKind",
        node.table_section_kind.as_deref(),
    );
    ExtValue::Map(values)
}

/// ARIA (`aria-disabled`, `aria-hidden`) describes a page to assistive
/// technology and takes nothing out of the focus order, here or below.
fn sequential_focus_order(node: &BrowserRenderNode) -> Option<i32> {
    if node.disabled || node.hidden || node.inert {
        return None;
    }
    let naturally_focusable = ((node.role == "link" || node.role == "image_map_area")
        && node
            .resolved_href
            .as_deref()
            .or(node.href.as_deref())
            .is_some_and(|href| !href.is_empty()))
        || node.role == "control"
        || node.disclosure_kind.as_deref() == Some("summary")
        || node.focusable == Some(true)
        || node.editing_mode.is_some();
    let tab_index = node
        .tabindex
        .as_deref()
        .and_then(|value| value.trim().parse::<i32>().ok())
        .unwrap_or_default();
    (naturally_focusable && tab_index >= 0).then_some(tab_index)
}

fn access_key_eligible(node: &BrowserRenderNode) -> bool {
    !node.accesskey.is_empty() && !node.disabled && !node.hidden && !node.inert
}

fn image_map_ext(
    node: &BrowserRenderNode,
    state: &mut ConversionState,
    image_index: Option<usize>,
) -> Option<ExtValue> {
    if node.role != "image" {
        return None;
    }
    let name = node.usemap.as_deref()?.trim().strip_prefix('#')?.trim();
    if name.is_empty() {
        return None;
    }
    let map = state
        .image_maps
        .iter()
        .find(|map| map.name == name)?
        .clone();
    let image_index = image_index?;
    let image_key = node
        .id
        .as_deref()
        .filter(|id| !id.is_empty())
        .map(|id| format!("id:{id}"))
        .unwrap_or_else(|| format!("index:{image_index}"));
    let areas = map
        .areas
        .iter()
        .enumerate()
        .filter_map(|(index, area)| {
            let href = area.resolved_href.as_deref().or(area.href.as_deref())?;
            if href.is_empty() {
                return None;
            }
            let mut values = HashMap::new();
            values.insert(
                "shape".into(),
                ExtValue::Str(
                    area.image_map_shape
                        .as_deref()
                        .unwrap_or("rect")
                        .to_ascii_lowercase(),
                ),
            );
            insert_optional(&mut values, "coords", area.image_map_coords.as_deref());
            values.insert("href".into(), ExtValue::Str(href.to_string()));
            values.insert(
                "key".into(),
                ExtValue::Str(
                    area.id
                        .as_deref()
                        .filter(|id| !id.is_empty())
                        .map(|id| format!("image-map:{image_key}:map:{name}:id:{id}"))
                        .unwrap_or_else(|| {
                            format!("image-map:{image_key}:map:{name}:area:{index}")
                        }),
                ),
            );
            values.insert("areaIndex".into(), ExtValue::Int(index as i64));
            if !area.accesskey.is_empty() {
                values.insert(
                    "accessKeys".into(),
                    ExtValue::List(area.accesskey.iter().cloned().map(ExtValue::Str).collect()),
                );
                if !state.inert && access_key_eligible(area) {
                    values.insert(
                        "accessOrder".into(),
                        ExtValue::Int(state.access_index as i64),
                    );
                    state.access_index += 1;
                }
            }
            if let Some(tab_index) = sequential_focus_order(area).filter(|_| !state.inert) {
                let order = state.focus_index;
                state.focus_index += 1;
                values.insert("focusOrder".into(), ExtValue::Int(order as i64));
                values.insert("tabIndex".into(), ExtValue::Int(i64::from(tab_index)));
            }
            insert_optional(&mut values, "name", area.alt.as_deref());
            insert_optional(&mut values, "target", area.target.as_deref());
            insert_optional(
                &mut values,
                "effectiveTarget",
                area.effective_target.as_deref(),
            );
            insert_optional(&mut values, "download", area.download.as_deref());
            values.insert(
                "relOpener".into(),
                ExtValue::Bool(area.rel_tokens.iter().any(|token| token == "opener")),
            );
            values.insert(
                "relNoopener".into(),
                ExtValue::Bool(area.rel_tokens.iter().any(|token| token == "noopener")),
            );
            values.insert(
                "relNoreferrer".into(),
                ExtValue::Bool(area.rel_tokens.iter().any(|token| token == "noreferrer")),
            );
            Some(ExtValue::Map(values))
        })
        .collect();
    let mut values = HashMap::from([
        ("name".into(), ExtValue::Str(map.name.clone())),
        ("imageIndex".into(), ExtValue::Int(image_index as i64)),
        ("areas".into(), ExtValue::List(areas)),
    ]);
    if let Some(width) = parse_dimension(node.width.as_deref()).filter(|width| *width > 0.0) {
        values.insert("coordinateWidth".into(), ExtValue::Float(width));
    }
    if let Some(height) = parse_dimension(node.height.as_deref()).filter(|height| *height > 0.0) {
        values.insert("coordinateHeight".into(), ExtValue::Float(height));
    }
    Some(ExtValue::Map(values))
}

fn root_html_ext() -> ExtValue {
    ExtValue::Map(HashMap::from([(
        "role".into(),
        ExtValue::Str("document".into()),
    )]))
}

fn display_ext(display: &str) -> ExtValue {
    ExtValue::Map(HashMap::from([(
        "display".into(),
        ExtValue::Str(display.to_string()),
    )]))
}

fn block_ext(node: &BrowserRenderNode, display: &str, style: &HtmlComputedStyle) -> ExtValue {
    let mut values = HashMap::from([("display".into(), ExtValue::Str(display.to_string()))]);
    if node.role == "preformatted" || style.white_space != "normal" {
        let white_space = if node.role == "preformatted" {
            "pre"
        } else {
            &style.white_space
        };
        values.insert("whiteSpace".into(), ExtValue::Str(white_space.to_string()));
    }
    values.insert(
        "marginLeftAuto".into(),
        ExtValue::Bool(style.margin_auto[EdgeSide::Left.index()]),
    );
    values.insert(
        "marginRightAuto".into(),
        ExtValue::Bool(style.margin_auto[EdgeSide::Right.index()]),
    );
    ExtValue::Map(values)
}

fn background_ext(color: Color) -> ExtValue {
    ExtValue::Map(HashMap::from([(
        "backgroundColor".into(),
        color_ext(color),
    )]))
}

fn box_paint_ext(style: &HtmlComputedStyle) -> ExtValue {
    let mut values = HashMap::new();
    if let Some(background) = style.background {
        values.insert("backgroundColor".into(), color_ext(background));
    }
    if let Some(radius) = style.corner_radius.filter(|radius| *radius >= 0.0) {
        values.insert("cornerRadius".into(), ExtValue::Float(radius));
    }
    for (name, side, width) in [
        ("Top", EdgeSide::Top, style.border_width.top),
        ("Right", EdgeSide::Right, style.border_width.right),
        ("Bottom", EdgeSide::Bottom, style.border_width.bottom),
        ("Left", EdgeSide::Left, style.border_width.left),
    ] {
        if width > 0.0 {
            values.insert(format!("border{name}Width"), ExtValue::Float(width));
            values.insert(
                format!("border{name}Color"),
                color_ext(style.border_color[side.index()].unwrap_or(style.color)),
            );
            values.insert(
                format!("border{name}Style"),
                ExtValue::Str(style.border_style[side.index()].clone()),
            );
        }
    }
    ExtValue::Map(values)
}

fn color_ext(color: Color) -> ExtValue {
    ExtValue::Map(HashMap::from([
        ("r".into(), ExtValue::Int(i64::from(color.r))),
        ("g".into(), ExtValue::Int(i64::from(color.g))),
        ("b".into(), ExtValue::Int(i64::from(color.b))),
        ("a".into(), ExtValue::Int(i64::from(color.a))),
    ]))
}

fn insert_optional(values: &mut HashMap<String, ExtValue>, key: &str, value: Option<&str>) {
    if let Some(value) = value {
        values.insert(key.into(), ExtValue::Str(value.into()));
    }
}

#[cfg(test)]
mod tests;
