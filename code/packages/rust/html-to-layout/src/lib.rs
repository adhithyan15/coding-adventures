//! Convert [`BrowserRenderTree`] values from `html-parser` into the shared
//! [`LayoutNode`] intermediate representation.
//!
//! This crate is deliberately a front-end adapter. Parsing stays in
//! `html-parser`; geometry stays in layout engines such as `layout-block`; and
//! painting stays in `layout-to-paint`.

#![forbid(unsafe_code)]

pub mod limits;

mod budget;
use budget::WorkBudget;
mod grid;
mod selectors;
mod values;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use browser_form_controls::{control_key, project_control};
use coding_adventures_css_lexer::decode_css_escapes;
use coding_adventures_css_parser::parse_css_recovering;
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

use grid::{apply_grid_line, clamp_placement};
use limits::*;
use selectors::{link_target, parse_selector, NodePosition, PseudoElement, Selector, Specificity};
use values::{inline_declaration_list, media_query_list_applies, number, resolve_css_value, resolve_css_value_counted};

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
    /// Constructs error recovery left out.
    dropped: usize,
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
    /// Parse one stylesheet. `source` is untrusted. As CSS requires, a
    /// declaration, rule or at-rule that is not understood is dropped alone and
    /// the rest of the sheet applies; [`dropped`](Self::dropped) counts them.
    ///
    /// The whole sheet is an `Err` only when it is over a size limit: longer
    /// than [`limits::MAX_STYLESHEET_BYTES`], more tokens than the parser
    /// accepts, or more than [`limits::MAX_STYLE_RULES`] rules.
    pub fn parse(source: &str) -> Result<Self, HtmlStyleError> {
        if source.len() > MAX_STYLESHEET_BYTES {
            return Err(limit_error("stylesheet bytes", MAX_STYLESHEET_BYTES));
        }
        // The error is a limit, and never quotes the sheet (CWE-209).
        let recovered = parse_css_recovering(source).map_err(|error| HtmlStyleError {
            message: error.to_string(),
        })?;
        let ast = recovered.stylesheet;
        let mut rules = Vec::new();
        collect_style_rules(&ast, &[], &mut rules);
        if rules.len() > MAX_STYLE_RULES {
            return Err(limit_error("style rules", MAX_STYLE_RULES));
        }
        let mut imports = Vec::new();
        collect_stylesheet_imports(&ast, &mut imports);
        let dropped = recovered.dropped.len();
        Ok(Self {
            rules,
            imports,
            dropped,
        })
    }

    pub fn imports(&self) -> &[HtmlStylesheetImport] {
        &self.imports
    }

    /// How many declarations, rules and at-rules the parser did not accept.
    pub fn dropped(&self) -> usize {
        self.dropped
    }
}

fn limit_error(what: &str, limit: usize) -> HtmlStyleError {
    HtmlStyleError {
        message: format!("too many {what}: the limit is {limit}"),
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

    /// Parse every source. Any sheet that is refused, or more than
    /// [`limits::MAX_AUTHOR_STYLESHEETS`] of them, is an error.
    pub fn with_author_stylesheets(
        theme: HtmlTheme,
        sources: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self, HtmlStyleError> {
        let mut author_stylesheets = Vec::new();
        for source in sources {
            if author_stylesheets.len() == MAX_AUTHOR_STYLESHEETS {
                return Err(limit_error("author stylesheets", MAX_AUTHOR_STYLESHEETS));
            }
            author_stylesheets.push(HtmlAuthorStylesheet::parse(source.as_ref())?);
        }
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
    /// The text colour history does not affect. `currentColor` in a shadow
    /// means this one.
    pub color: Color,
    /// What text and borders without a colour of their own are painted in
    /// when history says so.
    pub visited_color: Option<Color>,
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

impl HtmlComputedStyle {
    /// Give the element a colour of its own, which drops an inherited
    /// visited one.
    fn set_color(&mut self, color: Color) {
        self.color = color;
        self.visited_color = None;
    }

    /// The colour put on screen.
    fn painted_color(&self) -> Color {
        self.visited_color.unwrap_or(self.color)
    }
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

/// `z-index` of the first open dialog or popover, and of its backdrop.
///
/// An authored `z-index` is clamped to 32 bits, so these start just above
/// `i32::MAX`: nothing a page positions can cover its own top layer
/// (CWE-451).
const TOP_LAYER_Z: i64 = 2_147_483_649;
const BACKDROP_Z: i64 = 2_147_483_648;

/// A count as the Layout IR's integer.
fn int(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

/// Where the `index`th open dialog or popover sits, so stacked ones show.
fn cascade_offset(index: usize) -> f64 {
    let index = u32::try_from(index).unwrap_or(u32::MAX);
    24.0 + f64::from(index) * 12.0
}

/// `source[from..to]`, or nothing if that is not a piece of it.
fn between(source: &str, from: usize, to: usize) -> &str {
    source.get(from..to).unwrap_or_default()
}

/// The first position from `index` whose byte `keep` rejects, or the end.
fn skip_while(bytes: &[u8], mut index: usize, mut keep: impl FnMut(u8) -> bool) -> usize {
    while bytes.get(index).is_some_and(|&byte| keep(byte)) {
        index = index.saturating_add(1);
    }
    index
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
    convert_tree(render_tree, context, is_visited, limits::MAX_MATCH_WORK).0
}

/// What one conversion cost, in counts that do not depend on the machine.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ConversionStats {
    /// List children visited to number list items.
    ordinal_steps: u64,
    /// Image-map areas visited on behalf of images.
    area_steps: u64,
    /// Selector-matching units spent.
    match_work: u64,
    /// Declarations of `:visited` rules resolved, and `var()` steps in them.
    history_resolutions: u64,
    history_var_steps: u64,
    /// Bytes of link URL hashed to remember what `is_visited` answered.
    history_url_bytes: u64,
}

/// What styling one element needs from the whole document: the context, the
/// author selectors that apply to this screen, and the work left to match them.
struct Cascade<'a> {
    context: &'a HtmlStyleContext,
    /// Indexed by [`pseudo_slot`], each in source order.
    selectors: [Vec<ActiveSelector<'a>>; 4],
    work: WorkBudget,
    /// What `is_visited` has answered, so that no link is asked about twice.
    visited: RefCell<LinkAnswers>,
    history_resolutions: Cell<u64>,
    history_var_steps: Cell<u64>,
}

/// The answers `is_visited` has given, found two ways.
///
/// A link element is looked up by identity, which costs the same however long
/// its `href` is. Only the first time is the URL itself read, so that two
/// elements with one URL ask one question. Hashing is therefore bounded by the
/// text of the document, not by selectors times elements (CWE-400, #23718).
#[derive(Default)]
struct LinkAnswers {
    /// By element. Every element is borrowed from the one render tree being
    /// converted, which outlives this map, so an address names one element.
    elements: HashMap<*const BrowserRenderNode, bool>,
    urls: HashMap<String, bool>,
    /// Bytes of URL hashed, counted for tests.
    url_bytes: u64,
}

struct ActiveSelector<'a> {
    selector: &'a Selector,
    declarations: &'a [Declaration],
    /// What applying the declarations to one element costs.
    cost: u64,
}

fn pseudo_slot(pseudo: Option<PseudoElement>) -> usize {
    match pseudo {
        None => 0,
        Some(PseudoElement::Before) => 1,
        Some(PseudoElement::After) => 2,
        Some(PseudoElement::Marker) => 3,
    }
}

impl<'a> Cascade<'a> {
    fn new(context: &'a HtmlStyleContext, work_limit: u64) -> Self {
        let mut selectors: [Vec<ActiveSelector<'a>>; 4] = Default::default();
        // Media queries are decided once, not once per element.
        for rule in author_stylesheets(context)
            .iter()
            .flat_map(|sheet| &sheet.rules)
            .filter(|rule| rule_media_applies(rule, context))
        {
            // A value is copied for every element it applies to, so long
            // values cost more than short ones.
            let cost = rule
                .declarations
                .iter()
                .map(|declaration| {
                    let bytes: usize = declaration.value.iter().map(String::len).sum();
                    (crate::budget::units(bytes) >> 6).saturating_add(1)
                })
                .fold(0, u64::saturating_add);
            for selector in &rule.selectors {
                if let Some(slot) = selectors.get_mut(pseudo_slot(selector.pseudo_element())) {
                    slot.push(ActiveSelector {
                        selector,
                        declarations: &rule.declarations,
                        cost,
                    });
                }
            }
        }
        Self {
            context,
            selectors,
            work: WorkBudget::new(work_limit),
            visited: RefCell::default(),
            history_resolutions: Cell::new(0),
            history_var_steps: Cell::new(0),
        }
    }

    /// Whether the link at `element` was visited, asking at most once per
    /// URL per conversion. The first question for a URL costs one unit. It is
    /// asked even when the budget is gone: the number of links bounds these
    /// questions, and the order they are first needed in is the same for every
    /// history.
    fn visited<F>(&self, element: &BrowserRenderNode, is_visited: &F) -> bool
    where
        F: Fn(&str) -> bool + ?Sized,
    {
        let key = std::ptr::from_ref(element);
        if let Some(answer) = self.visited.borrow().elements.get(&key) {
            return *answer;
        }
        let Some(url) = link_target(element) else {
            return false;
        };
        let known = {
            let mut answers = self.visited.borrow_mut();
            answers.url_bytes = answers.url_bytes.saturating_add(budget::units(url.len()));
            answers.urls.get(url).copied()
        };
        let answer = known.unwrap_or_else(|| {
            // Nothing is borrowed here: the callback may convert a page itself.
            self.work.charge(1);
            let answer = is_visited(url);
            self.visited.borrow_mut().urls.insert(url.to_string(), answer);
            answer
        });
        self.visited.borrow_mut().elements.insert(key, answer);
        answer
    }

    /// Record the declarations of every selector of one kind that matches.
    ///
    /// # History must not be observable (CWE-200)
    ///
    /// A page must not learn which links were visited, so the one thing an
    /// `is_visited` answer may change is a colour. That is more than dropping
    /// the other declarations: the work budget is shared by the whole document,
    /// and when it runs out later rules are not applied. If an answer changed
    /// what matching cost, it would change *where* the budget ran out, and a
    /// visited link could move an unrelated box.
    ///
    /// So matching never asks. It takes every link to be visited (`:visited`
    /// cannot be negated here, so nothing is missed by that), and notes which
    /// links the successful match stands on, as Chromium's link match mask
    /// does. Afterwards each of those links is asked about, all of them
    /// whatever the earlier answers, and the rule paints if all say yes. The
    /// rule is kept either way, and its values are resolved either way (see
    /// [`apply_cascade_winners`]), so the questions and the work are the same
    /// for every history.
    #[allow(clippy::too_many_arguments)]
    fn collect<F>(
        &self,
        pseudo: Option<PseudoElement>,
        node: &BrowserRenderNode,
        ancestors: &[&BrowserRenderNode],
        position: Option<NodePosition>,
        is_visited: &F,
        winners: &mut CascadeWinners<'a>,
        order: &mut usize,
    ) where
        F: Fn(&str) -> bool + ?Sized,
    {
        for active in self.selectors.get(pseudo_slot(pseudo)).into_iter().flatten() {
            if self.work.exhausted() {
                break;
            }
            let selector = active.selector;
            if !selector.uses_history() {
                if selector.matches(node, ancestors, position, &self.work, &mut |_, _| {})
                    && self.work.charge(active.cost)
                {
                    record_declarations(
                        &mut winners.plain,
                        active.declarations,
                        selector.specificity,
                        order,
                    );
                }
                continue;
            }
            // Charged whether or not the rule ends up painting anything.
            if !self.work.charge(active.cost) {
                break;
            }
            // At most one link per compound.
            // Compounds match distinct elements, so no element is here twice.
            let mut links = vec![None; selector.compound_count()];
            let mut note = |index: usize, element| {
                if let Some(link) = links.get_mut(index) {
                    *link = selector.history_link(index, element);
                }
            };
            if !selector.matches(node, ancestors, position, &self.work, &mut note) {
                continue;
            }
            // `&` and not `&&`: every link is asked about.
            let visited = links
                .into_iter()
                .flatten()
                .fold(true, |all, link| self.visited(link, is_visited) & all);
            winners.history.push(HistoryMatch {
                declarations: active.declarations,
                specificity: selector.specificity,
                order: *order,
                visited,
            });
            // Room for every longhand a declaration can expand to.
            *order = order.saturating_add(active.declarations.len().saturating_mul(16));
        }
    }
}

/// The cascade's winning declarations for one element.
#[derive(Default)]
struct CascadeWinners<'a> {
    /// Everything that does not depend on history. It alone decides the box.
    plain: Winners,
    /// Every `:visited` rule that matched structurally, visited or not.
    history: Vec<HistoryMatch<'a>>,
}

struct HistoryMatch<'a> {
    declarations: &'a [Declaration],
    specificity: Specificity,
    /// Source position of the first declaration, for the cascade.
    order: usize,
    visited: bool,
}

type Winners = HashMap<String, (CascadePriority, Vec<String>)>;

pub(crate) fn convert_tree<F>(
    render_tree: &BrowserRenderTree,
    context: &HtmlStyleContext,
    is_visited: &F,
    match_limit: u64,
) -> (LayoutNode, ConversionStats)
where
    F: Fn(&str) -> bool + ?Sized,
{
    // The fields are public, so what `with_viewport` and friends refuse can
    // still be written directly.
    let context = &*sanitized(context);
    let theme = &context.theme;
    let style = root_computed_style(context);
    let cascade = Cascade::new(context, match_limit);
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
        &cascade,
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
        .with_ext("html", root_html_ext(cascade.work.exhausted()));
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
    state.stats.match_work = cascade.work.spent();
    state.stats.history_resolutions = cascade.history_resolutions.get();
    state.stats.history_var_steps = cascade.history_var_steps.get();
    state.stats.history_url_bytes = cascade.visited.borrow().url_bytes;
    (root, state.stats)
}

/// `context` as the converter needs it: finite non-negative sizes throughout.
/// Borrowed when it is already so, which is the normal case.
fn sanitized(context: &HtmlStyleContext) -> Cow<'_, HtmlStyleContext> {
    let size = |value: f64| finite_non_negative(value).min(MAX_LENGTH);
    let font = |font: &FontSpec| FontSpec {
        size: finite_non_negative(font.size).min(MAX_FONT_SIZE),
        line_height: finite_non_negative(font.line_height).min(MAX_LINE_HEIGHT),
        ..font.clone()
    };
    let theme = &context.theme;
    let clean_theme = HtmlTheme {
        body_font: font(&theme.body_font),
        heading_fonts: theme.heading_fonts.each_ref().map(font),
        code_font: font(&theme.code_font),
        page_padding: size(theme.page_padding),
        block_spacing: size(theme.block_spacing),
        heading_spacing: size(theme.heading_spacing),
        ..theme.clone()
    };
    let usable = |(width, height): &(f64, f64)| {
        [*width, *height]
            .iter()
            .all(|side| *side > 0.0 && *side <= MAX_LENGTH)
    };
    // Bit equality: `NaN` must count as changed.
    let unchanged = |side: f64| size(side).to_bits() == side.to_bits();
    if clean_theme == context.theme
        && unchanged(context.viewport_width)
        && unchanged(context.viewport_height)
        && context.image_intrinsics.values().all(usable)
    {
        return Cow::Borrowed(context);
    }
    let mut clean = context.clone();
    clean.theme = clean_theme;
    clean.viewport_width = size(context.viewport_width);
    clean.viewport_height = size(context.viewport_height);
    clean.image_intrinsics.retain(|_, sides| usable(sides));
    Cow::Owned(clean)
}

#[derive(Default)]
struct ConversionState<'a> {
    counters: CounterContext,
    control_index: usize,
    image_index: usize,
    disclosure_index: usize,
    top_layer_index: usize,
    stats: ConversionStats,
    /// Set when the last element converted was not rendered at all.
    skipped_subtree: bool,
    /// Ordinals of each list's items, computed when first asked for.
    list_ordinals: HashMap<*const BrowserRenderNode, ListOrdinals>,
    image_area_records: usize,
    image_area_bytes: usize,
    image_areas_exhausted: bool,
    focus_index: usize,
    access_index: usize,
    top_layers: Vec<LayoutNode>,
    image_maps: Vec<ImageMapDefinition<'a>>,
}

struct ImageMapDefinition<'a> {
    name: &'a str,
    /// The areas that link somewhere, each with its index among all areas.
    areas: Vec<(usize, &'a BrowserRenderNode)>,
}

fn area_href(area: &BrowserRenderNode) -> Option<&str> {
    area.resolved_href
        .as_deref()
        .or(area.href.as_deref())
        .filter(|href| !href.is_empty())
}

/// The bytes of page text one area record copies.
fn area_record_bytes(area: &BrowserRenderNode, image_key: &str, map_name: &str) -> usize {
    [
        area_href(area),
        area.id.as_deref(),
        area.image_map_shape.as_deref(),
        area.image_map_coords.as_deref(),
        area.alt.as_deref(),
        area.target.as_deref(),
        area.effective_target.as_deref(),
        area.download.as_deref(),
        Some(image_key),
        Some(map_name),
    ]
    .into_iter()
    .flatten()
    .map(str::len)
    .chain(area.accesskey.iter().map(String::len))
    .sum()
}

/// Every node below `nodes` (and `nodes` themselves) in document order, without
/// recursion: the tree's depth is the page's choice.
fn descendants(nodes: &[BrowserRenderNode]) -> impl Iterator<Item = &BrowserRenderNode> {
    let mut stack = nodes.iter().rev().collect::<Vec<_>>();
    std::iter::from_fn(move || {
        let node = stack.pop()?;
        stack.extend(node.children.iter().rev());
        Some(node)
    })
}

fn collect_image_maps(nodes: &[BrowserRenderNode]) -> Vec<ImageMapDefinition<'_>> {
    descendants(nodes)
        .filter(|node| node.role == "image_map")
        .filter_map(|node| {
            let name = node.image_map_name.as_deref()?.trim();
            (!name.is_empty()).then(|| ImageMapDefinition {
                name,
                areas: node
                    .children
                    .iter()
                    .filter(|child| child.role == "image_map_area")
                    .enumerate()
                    .filter(|(_, area)| area_href(area).is_some())
                    .collect(),
            })
        })
        .collect()
}

fn convert_node<F>(
    node: &BrowserRenderNode,
    cascade: &Cascade<'_>,
    inherited: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    state: &mut ConversionState<'_>,
    is_visited: &F,
) -> Option<LayoutNode>
where
    F: Fn(&str) -> bool + ?Sized,
{
    // Boxed: the style is large and this frame is repeated per level.
    let style = Box::new(style_for_node(
        node, cascade, inherited, ancestors, position, is_visited,
    ));
    let display = style.display.as_deref().unwrap_or(&node.display);
    let disclosure_index = (node.disclosure_kind.as_deref() == Some("details")).then(|| {
        let index = state.disclosure_index;
        state.disclosure_index = state.disclosure_index.saturating_add(1);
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
        state.top_layer_index = state.top_layer_index.saturating_add(1);
        index
    });
    let image_index = (node.role == "image").then(|| {
        let index = state.image_index;
        state.image_index = state.image_index.saturating_add(1);
        index
    });
    if display == "none"
        || node.hidden
        || (top_layer_kind.is_some() && !node.open)
        || (node.role == "control" && node.control_type.as_deref() == Some("hidden"))
    {
        state.disclosure_index = state.disclosure_index.saturating_add(count_details_nodes(&node.children));
        state.top_layer_index = state.top_layer_index.saturating_add(count_top_layer_nodes(&node.children));
        state.skipped_subtree = true;
        return None;
    }

    let focus_order = sequential_focus_order(node).map(|_| {
        let index = state.focus_index;
        state.focus_index = state.focus_index.saturating_add(1);
        index
    });
    let access_order = access_key_eligible(node).then(|| {
        let index = state.access_index;
        state.access_index = state.access_index.saturating_add(1);
        index
    });

    let counter_scope = state
        .counters
        .enter(&style.counter_reset, &style.counter_set);
    state.counters.increment(&style.counter_increment);

    let supports_generated = node.name.is_some()
        && node.role != "control"
        && !matches!(display, "inline-text" | "line-break" | "inline-replaced");
    let generated = if supports_generated {
        leading_boxes(
            node,
            cascade,
            &style,
            display,
            ancestors,
            position,
            state,
            is_visited,
        )
    } else {
        Vec::new()
    };

    let mut next_ancestors = ancestors.to_vec();
    next_ancestors.push(node);
    let control_key = (node.role == "control").then(|| {
        let key = control_key(node, state.control_index);
        state.control_index = state.control_index.saturating_add(1);
        key
    });
    let mut layout = match display {
        "inline-text" => text_leaf(node.text.as_deref().unwrap_or_default(), &style),
        "line-break" => text_leaf("\n", &style),
        "inline-replaced" if node.role == "image" => image_leaf(node, &style, cascade.context),
        _ if node.role == "control" => {
            control_leaf(node, &style, control_key.as_deref().unwrap_or("control"))
        }
        _ => container_or_fallback(node, cascade, &style, &next_ancestors, state, is_visited),
    };

    if supports_generated {
        layout = surround(
            layout,
            generated,
            node,
            cascade,
            &style,
            display,
            ancestors,
            position,
            state,
            is_visited,
        );
    }

    decorate(&mut layout, node, cascade.context, &style, display);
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
    if let (Some(index), Some(kind)) = (top_layer_index, top_layer_kind) {
        let mut positioned = style.positioned;
        positioned.position = Position::Fixed;
        positioned.z_index = Some(TOP_LAYER_Z.saturating_add(int(index)));
        if positioned.insets.top.is_none() && positioned.insets.bottom.is_none() {
            positioned.insets.top = Some(cascade_offset(index));
        }
        if positioned.insets.left.is_none() && positioned.insets.right.is_none() {
            positioned.insets.left = Some(cascade_offset(index));
        }
        layout
            .ext
            .insert("positioned".into(), positioned_ext(positioned));
        if kind == "dialog" && node.aria_modal.as_deref() == Some("true") {
            state.top_layers.push(top_layer_backdrop(index));
        }
        state.top_layers.push(layout);
        state.counters.exit(counter_scope);
        return None;
    }
    state.counters.exit(counter_scope);
    Some(layout)
}

/// The `::marker` and `::before` boxes of one element.
///
/// Out of line for the same reason as [`decorate`].
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn leading_boxes<F>(
    node: &BrowserRenderNode,
    cascade: &Cascade<'_>,
    style: &HtmlComputedStyle,
    display: &str,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    state: &mut ConversionState<'_>,
    is_visited: &F,
) -> Vec<LayoutNode>
where
    F: Fn(&str) -> bool + ?Sized,
{
    let mut generated = Vec::new();
    if display == "list-item" {
        let ordinal = state.list_item_ordinal(node, ancestors);
        state.counters.set("list-item", ordinal);
        generated.extend(marker_box(
            node,
            cascade,
            style,
            ancestors,
            position,
            &state.counters,
            ordinal,
            is_visited,
        ));
    }
    generated.extend(pseudo_box(
        node,
        PseudoElement::Before,
        GeneratedKind::Before,
        cascade,
        style,
        ancestors,
        position,
        &state.counters,
        is_visited,
    ));
    generated
}

/// Put the generated boxes around the element's own content.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn surround<F>(
    mut layout: LayoutNode,
    mut generated: Vec<LayoutNode>,
    node: &BrowserRenderNode,
    cascade: &Cascade<'_>,
    style: &HtmlComputedStyle,
    display: &str,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    state: &mut ConversionState<'_>,
    is_visited: &F,
) -> LayoutNode
where
    F: Fn(&str) -> bool + ?Sized,
{
    if display == "list-item" {
        let ordinal = state.list_item_ordinal(node, ancestors);
        state.counters.set("list-item", ordinal);
    }
    let after = pseudo_box(
        node,
        PseudoElement::After,
        GeneratedKind::After,
        cascade,
        style,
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
        generated.extend(after);
        layout.children = generated;
    }
    layout
}

/// Attach everything the computed style says about one box: size, spacing,
/// paint, and the typed layout contracts.
///
/// Kept out of line on purpose. [`convert_node`] recurses once per element of
/// nesting, so every temporary in its frame is multiplied by the depth.
#[inline(never)]
fn decorate(
    layout: &mut LayoutNode,
    node: &BrowserRenderNode,
    context: &HtmlStyleContext,
    style: &HtmlComputedStyle,
    display: &str,
) {
    layout.id = node.id.clone().or(layout.id.take());
    apply_size_hints(layout, node, style, display);
    apply_spacing(layout, node, &context.theme, style);
    if let Some(padding) = style.padding {
        layout.padding = Some(padding);
    } else if display == "list-item" && style.list_style_position == MarkerPosition::Outside {
        layout.padding = Some(Edges {
            left: style.font.size * 1.75,
            ..Edges::default()
        });
    }
    if style.background.is_some() || style.border_width != Edges::default() {
        layout.ext.insert("paint".into(), box_paint_ext(style));
    }
    let effects = effect_style_for_layout(style, matches!(layout.content, Some(Content::Text(_))));
    if !effects.is_default() {
        layout.ext.insert("effects".into(), effects.to_ext());
    }
    let backgrounds = background_style_for_layout(style, layout.padding.unwrap_or_default());
    if !backgrounds.layers.is_empty()
        || backgrounds.corners != [CornerRadius::default(); 4]
        || backgrounds.border != layout_backgrounds::BoxEdges::default()
    {
        layout
            .ext
            .insert("backgrounds".into(), backgrounds.to_ext());
    }
    layout
        .ext
        .insert("block".into(), block_ext(node, display, style));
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
        table_ext(style.table_container, &table_item_for_node(node, style)),
    );
    layout
        .ext
        .insert("positioned".into(), positioned_ext(style.positioned));
}

fn count_details_nodes(nodes: &[BrowserRenderNode]) -> usize {
    descendants(nodes)
        .filter(|node| node.disclosure_kind.as_deref() == Some("details"))
        .count()
}

fn count_top_layer_nodes(nodes: &[BrowserRenderNode]) -> usize {
    descendants(nodes)
        .filter(|node| node.disclosure_kind.as_deref() == Some("dialog") || node.popover.is_some())
        .count()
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
                z_index: Some(BACKDROP_Z.saturating_add(int(index))),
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
            ("topLayerIndex".into(), ExtValue::Int(int(index))),
        ])),
    );
    backdrop
}

fn convert_children<F>(
    nodes: &[BrowserRenderNode],
    cascade: &Cascade<'_>,
    inherited: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    state: &mut ConversionState<'_>,
    is_visited: &F,
) -> Vec<LayoutNode>
where
    F: Fn(&str) -> bool + ?Sized,
{
    let element_count = nodes.iter().filter(|node| node.name.is_some()).count();
    let mut element_index = 0usize;
    nodes
        .iter()
        .filter_map(|node| {
            let position = node.name.as_ref().map(|_| {
                element_index = element_index.saturating_add(1);
                NodePosition {
                    index: element_index,
                    count: element_count,
                }
            });
            convert_node(
                node, cascade, inherited, ancestors, position, state, is_visited,
            )
        })
        .collect()
}

fn container_or_fallback<F>(
    node: &BrowserRenderNode,
    cascade: &Cascade<'_>,
    style: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    state: &mut ConversionState<'_>,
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
    // `ancestors` ends with `node`, so its length is the depth of `node`.
    let mut children = match ancestors.len().cmp(&MAX_TREE_DEPTH) {
        std::cmp::Ordering::Less => convert_children(
            visible_children,
            cascade,
            style,
            ancestors,
            state,
            is_visited,
        ),
        // The deepest level kept: everything below becomes its children.
        std::cmp::Ordering::Equal => flattened(
            visible_children,
            cascade,
            style,
            ancestors,
            state,
            is_visited,
        ),
        // A node that was itself flattened: its subtree is already listed.
        std::cmp::Ordering::Greater => Vec::new(),
    };

    if node.disclosure_kind.as_deref() == Some("details")
        && !node
            .children
            .iter()
            .any(|child| child.disclosure_kind.as_deref() == Some("summary"))
    {
        let focus_order = state.focus_index;
        state.focus_index = state.focus_index.saturating_add(1);
        let mut summary = text_leaf("Details", style);
        summary.ext.insert(
            "html".into(),
            ExtValue::Map(HashMap::from([
                ("role".into(), ExtValue::Str("disclosure_summary".into())),
                ("tag".into(), ExtValue::Str("summary".into())),
                ("disclosureKind".into(), ExtValue::Str("summary".into())),
                ("focusOrder".into(), ExtValue::Int(int(focus_order))),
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

/// Convert everything under `nodes` in document order as siblings, without
/// recursion. A subtree that turns out not to be rendered (hidden by
/// attribute, by CSS or by being closed) is left out.
fn flattened<F>(
    nodes: &[BrowserRenderNode],
    cascade: &Cascade<'_>,
    style: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    state: &mut ConversionState<'_>,
    is_visited: &F,
) -> Vec<LayoutNode>
where
    F: Fn(&str) -> bool + ?Sized,
{
    let mut pending = nodes.iter().rev().collect::<Vec<_>>();
    let mut boxes = Vec::new();
    while let Some(node) = pending.pop() {
        state.skipped_subtree = false;
        boxes.extend(convert_node(
            node, cascade, style, ancestors, None, state, is_visited,
        ));
        if state.skipped_subtree {
            continue;
        }
        if node.disclosure_kind.as_deref() == Some("details") && !node.open {
            pending.extend(
                node.children
                    .iter()
                    .find(|child| child.disclosure_kind.as_deref() == Some("summary")),
            );
        } else {
            pending.extend(node.children.iter().rev());
        }
    }
    boxes
}

fn text_leaf(value: &str, style: &HtmlComputedStyle) -> LayoutNode {
    LayoutNode::leaf_text(TextContent {
        value: value.to_string(),
        font: style.font.clone(),
        color: style.painted_color(),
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
    cascade: &Cascade<'_>,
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
        node, pseudo, inherited, ancestors, position, cascade, is_visited,
    );
    let content = style.generated_content.as_ref()?;
    if style.display.as_deref() == Some("none") {
        return None;
    }
    let value = evaluate_content(content, counters, |name| node_attribute(node, name));
    if value.is_empty() || value.len() > MAX_GENERATED_TEXT_BYTES {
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
    cascade: &Cascade<'_>,
    inherited: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    counters: &CounterContext,
    ordinal: i64,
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
        cascade,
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
        format_marker(ordinal, marker_style)
    };
    if value.is_empty() || value.len() > MAX_GENERATED_TEXT_BYTES {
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

/// The numbers of one list's items.
struct ListOrdinals {
    items: HashMap<*const BrowserRenderNode, i64>,
    /// What an item that is not a child of the list is numbered.
    after: i64,
}

fn number_list(list: &BrowserRenderNode, steps: &mut u64) -> ListOrdinals {
    let item_count = list
        .children
        .iter()
        .filter(|child| child.role == "list_item")
        .count();
    let item_count = int(item_count);
    let reversed = list.list_reversed;
    let mut value = list
        .list_start
        .as_deref()
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(if reversed { item_count } else { 1 });
    let step = if reversed { -1 } else { 1 };
    let mut items = HashMap::new();
    for child in &list.children {
        *steps = steps.saturating_add(1);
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
        items.insert(std::ptr::from_ref(child), value);
        value = value.saturating_add(step);
    }
    ListOrdinals {
        items,
        after: value,
    }
}

impl ConversionState<'_> {
    /// The ordinal of `node` in the nearest enclosing list. Each list is
    /// walked once however many items it has.
    fn list_item_ordinal(
        &mut self,
        node: &BrowserRenderNode,
        ancestors: &[&BrowserRenderNode],
    ) -> i64 {
        let Some(list) = ancestors
            .iter()
            .rev()
            .find(|ancestor| ancestor.role == "list")
        else {
            return 1;
        };
        let numbers = self
            .list_ordinals
            .entry(std::ptr::from_ref(*list))
            .or_insert_with(|| number_list(list, &mut self.stats.ordinal_steps));
        numbers
            .items
            .get(&std::ptr::from_ref(node))
            .copied()
            .unwrap_or(numbers.after)
    }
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
        style.set_color(rgb(112, 112, 112));
    }
    if node.control_focused {
        style.border_width = edges_all(2.0);
        style.border_color = [Some(rgb(0, 95, 204)); 4];
    }
    if node.disabled || node.aria_disabled.as_deref() == Some("true") {
        style.set_color(rgb(112, 112, 112));
        style.background = Some(rgb(235, 235, 235));
    }
}

fn style_for_node<F>(
    node: &BrowserRenderNode,
    cascade: &Cascade<'_>,
    inherited: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    is_visited: &F,
) -> HtmlComputedStyle
where
    F: Fn(&str) -> bool + ?Sized,
{
    let theme = &cascade.context.theme;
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
        if let Some(font) = theme.heading_fonts.get(usize::from(level.saturating_sub(1))) {
            style.font = font.clone();
        }
        style.set_color(theme.heading_color);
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
        style.set_color(theme.link_color);
        if cascade.visited(node, is_visited) {
            style.visited_color = Some(repaint(theme.link_color, theme.visited_link_color));
        }
        style.decoration = theme.link_decoration;
    }
    apply_author_cascade(&mut style, node, ancestors, position, cascade, is_visited);
    if node.role == "control" && style.appearance == ControlAppearance::Auto {
        // Native defaults sit below author declarations in the cascade. Reapply
        // the author layer after adding them so appearance:none can expose an
        // entirely author-painted control without erasing authored paint.
        apply_control_ua_defaults(&mut style, node);
        apply_author_cascade(&mut style, node, ancestors, position, cascade, is_visited);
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct CascadePriority {
    // The derived order compares these top to bottom, as the cascade does.
    important: bool,
    specificity: Specificity,
    order: usize,
}

fn root_computed_style(context: &HtmlStyleContext) -> HtmlComputedStyle {
    let mut style = HtmlComputedStyle {
        font: context.theme.body_font.clone(),
        color: context.theme.text_color,
        visited_color: None,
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
    for stylesheet in author_stylesheets(context) {
        for rule in &stylesheet.rules {
            if !rule_media_applies(rule, context) {
                continue;
            }
            for selector in &rule.selectors {
                if selector.matches_virtual_body() {
                    record_declarations(&mut winners, &rule.declarations, selector.specificity, &mut order);
                }
            }
        }
    }
    apply_declaration_winners(&mut style, winners, context);
    style
}

/// The sheets that take part in a cascade. The field is public, so the limit
/// is applied where it is read.
fn author_stylesheets(context: &HtmlStyleContext) -> &[HtmlAuthorStylesheet] {
    let sheets = &context.author_stylesheets;
    sheets.get(..MAX_AUTHOR_STYLESHEETS).unwrap_or(sheets)
}

fn apply_author_cascade<F>(
    style: &mut HtmlComputedStyle,
    node: &BrowserRenderNode,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    cascade: &Cascade<'_>,
    is_visited: &F,
) where
    F: Fn(&str) -> bool + ?Sized,
{
    let mut winners = CascadeWinners::default();
    let mut order = 0;
    cascade.collect(
        None, node, ancestors, position, is_visited, &mut winners, &mut order,
    );
    if let Some(inline_style) = node.style.as_deref() {
        if let Ok(declarations) = parse_inline_declarations(inline_style) {
            record_declarations(&mut winners.plain, &declarations, Specificity::INLINE, &mut order);
        }
    }
    apply_cascade_winners(style, winners, cascade);
}

fn style_for_pseudo<F>(
    node: &BrowserRenderNode,
    pseudo: PseudoElement,
    inherited: &HtmlComputedStyle,
    ancestors: &[&BrowserRenderNode],
    position: Option<NodePosition>,
    cascade: &Cascade<'_>,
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
    let mut winners = CascadeWinners::default();
    let mut order = 0;
    cascade.collect(
        Some(pseudo),
        node,
        ancestors,
        position,
        is_visited,
        &mut winners,
        &mut order,
    );
    apply_cascade_winners(&mut style, winners, cascade);
    style
}

fn record_declarations(
    winners: &mut Winners,
    declarations: &[Declaration],
    specificity: Specificity,
    order: &mut usize,
) {
    for declaration in declarations {
        for (property, value) in expand_declaration(declaration) {
            record(winners, property, value, declaration.important, specificity, order);
        }
    }
}

fn record(
    winners: &mut Winners,
    property: String,
    value: Vec<String>,
    important: bool,
    specificity: Specificity,
    order: &mut usize,
) {
    let priority = CascadePriority {
        important,
        specificity,
        order: *order,
    };
    *order = order.saturating_add(1);
    let should_replace = winners
        .get(&property)
        .is_none_or(|(current, _)| priority >= *current);
    if should_replace {
        winners.insert(property, (priority, value));
    }
}

/// The colour a `:visited` declaration asks for. In a `background` shorthand
/// it is the first colour that is not inside a function such as `url(`.
fn visited_colour(property: &str, value: &[String]) -> Option<Color> {
    if property != "background" {
        return parse_color(value);
    }
    let mut depth = 0usize;
    value.iter().find_map(|token| {
        if token.ends_with('(') {
            depth = depth.saturating_add(1);
        } else if token == ")" {
            depth = depth.saturating_sub(1);
        } else if depth == 0 {
            return parse_color(std::slice::from_ref(token));
        }
        None
    })
}

/// `visited` in the opacity of `unvisited`, as Chromium paints it: history
/// chooses a hue, never whether something is there to see.
fn repaint(unvisited: Color, visited: Color) -> Color {
    Color {
        a: unvisited.a,
        ..visited
    }
}

/// The properties a `:visited` rule can paint.
const PAINTED: [&str; 7] = [
    "color",
    "background",
    "background-color",
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
];

fn paints_history(property: &str) -> bool {
    PAINTED.contains(&property)
}

/// The winning visited colour for each of [`PAINTED`], in that order. A fixed
/// array, so that painting a visited link allocates nothing an unvisited one
/// does not (CWE-200, #23718).
type Paints = [Option<(CascadePriority, Color)>; PAINTED.len()];

/// Compute the style from what does not depend on history, then repaint it.
///
/// Every declaration of every matched `:visited` rule is expanded, resolved and
/// charged here, whether its link was visited or not. Only the last step
/// differs: the colour goes into the paint that is used, or into one that is
/// thrown away. So neither the time taken nor the budget left tells them apart.
fn apply_cascade_winners(
    style: &mut HtmlComputedStyle,
    winners: CascadeWinners<'_>,
    cascade: &Cascade<'_>,
) {
    let CascadeWinners { plain, history } = winners;
    // What a visited colour has to beat in the ordinary cascade.
    let rivals: HashMap<String, CascadePriority> = plain
        .iter()
        .filter(|(property, _)| paints_history(property))
        .map(|(property, (priority, _))| (property.clone(), *priority))
        .collect();
    apply_declaration_winners(style, plain, cascade.context);

    let (mut used, mut unused) = (Paints::default(), Paints::default());
    'matches: for matched in history {
        let mut order = matched.order;
        for (declaration, (property, value)) in matched
            .declarations
            .iter()
            .flat_map(|declaration| {
                let expanded = expand_declaration(declaration).into_iter();
                expanded.map(move |longhand| (declaration, longhand))
            })
        {
            order = order.saturating_add(1);
            let Some(slot) = PAINTED.iter().position(|painted| *painted == property) else {
                continue;
            };
            let resolution = resolve_css_value_counted(&value, &style.custom_properties);
            let bytes = value
                .iter()
                .fold(resolution.expanded, |total, token| total.saturating_add(token.len()));
            let steps = budget::units(resolution.substitutions);
            let cost = (budget::units(bytes) >> 6)
                .saturating_add(steps)
                .saturating_add(1);
            if !cascade.work.charge(cost) {
                break 'matches;
            }
            cascade
                .history_resolutions
                .set(cascade.history_resolutions.get().saturating_add(1));
            cascade
                .history_var_steps
                .set(cascade.history_var_steps.get().saturating_add(steps));
            let Some(colour) = resolution
                .value
                .and_then(|value| visited_colour(&property, &value))
            else {
                continue;
            };
            let priority = CascadePriority {
                important: declaration.important,
                specificity: matched.specificity,
                order,
            };
            // A visited colour must still win the ordinary cascade.
            let shorthand = (property == "background-color").then_some("background");
            let longhand = (property == "background").then_some("background-color");
            let wins = [Some(property.as_str()), shorthand, longhand]
                .into_iter()
                .flatten()
                .filter_map(|name| rivals.get(name))
                .all(|other| priority > *other);
            let paints = if matched.visited { &mut used } else { &mut unused };
            if let Some(paint) = paints.get_mut(slot) {
                if wins && paint.is_none_or(|(current, _)| priority >= current) {
                    *paint = Some((priority, colour));
                }
            }
        }
    }
    paint_history(style, used);
}

fn paint_history(style: &mut HtmlComputedStyle, paints: Paints) {
    // Weakest first, so `background` and `background-color` settle by priority.
    // The unstable sort never allocates.
    let mut paints: [(&str, Option<(CascadePriority, Color)>); PAINTED.len()] =
        std::array::from_fn(|slot| {
            let property = PAINTED.get(slot).copied().unwrap_or_default();
            (property, paints.get(slot).copied().flatten())
        });
    paints.sort_unstable_by_key(|(_, paint)| paint.map(|(priority, _)| priority));
    for (property, paint) in paints {
        let Some((_, colour)) = paint else {
            continue;
        };
        let side = match property {
            "color" => {
                style.visited_color = Some(repaint(style.color, colour));
                continue;
            }
            "background" | "background-color" => {
                style.background = style.background.map(|old| repaint(old, colour));
                continue;
            }
            "border-top-color" => EdgeSide::Top,
            "border-right-color" => EdgeSide::Right,
            "border-bottom-color" => EdgeSide::Bottom,
            "border-left-color" => EdgeSide::Left,
            _ => continue,
        };
        // An unset border colour is the text colour, opacity included.
        let old = side.of(&style.border_color).unwrap_or(style.painted_color());
        *side.of_mut(&mut style.border_color) = Some(repaint(old, colour));
    }
}

/// Every descendant's style holds a copy of these, so their total size is
/// limited. A property that does not fit is left unset.
fn set_custom_properties(
    properties: &mut HashMap<String, Vec<String>>,
    declared: Vec<(String, Vec<String>)>,
) {
    if declared.is_empty() {
        return;
    }
    let size = |name: &str, value: &[String]| {
        value.iter().fold(name.len(), |total, token| {
            total.saturating_add(token.len()).saturating_add(1)
        })
    };
    let mut total: usize = properties
        .iter()
        .map(|(name, value)| size(name, value))
        .fold(0, usize::saturating_add);
    for (name, value) in declared {
        if let Some(old) = properties.remove(&name) {
            total = total.saturating_sub(size(&name, &old));
        }
        let grown = total.saturating_add(size(&name, &value));
        if grown <= MAX_CUSTOM_PROPERTY_BYTES {
            total = grown;
            properties.insert(name, value);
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
    set_custom_properties(&mut style.custom_properties, custom_winners);
    if let Some((_, raw_value)) = winners.get("font-size") {
        if let Some(value) = resolve_css_value(raw_value, &style.custom_properties) {
            if let Some(size) = parse_css_length_in_context(
                &value,
                inherited_font_size,
                context.theme.body_font.size,
                inherited_font_size,
            ) {
                style.font.size = size.min(MAX_FONT_SIZE);
            }
        }
    }
    let mut resolved_winners = winners.into_iter().collect::<Vec<_>>();
    resolved_winners.sort_by(|left, right| left.0.cmp(&right.0));
    for (property, (_, raw_value)) in resolved_winners {
        if property.starts_with("--") {
            continue;
        }
        let Some(value) = resolve_css_value(&raw_value, &style.custom_properties) else {
            continue;
        };
        match property.as_str() {
            "color" => {
                if let Some(color) = parse_color(&value) {
                    style.set_color(color);
                }
            }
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
                if let Some(opacity) = value.first().and_then(|value| number(value)) {
                    style.effects.opacity = opacity.clamp(0.0, 1.0);
                }
            }
            "transform" => {
                // A product of large but finite factors can still overflow.
                if let Some(transform) = parse_transform(&value, style, context)
                    .filter(|transform| transform.iter().all(|cell| cell.is_finite()))
                {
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
            "font-size" => {}
            "font-weight" => {
                if value.first().is_some_and(|value| value == "bold") {
                    style.font = font_bold(style.font.clone());
                } else if let Some(weight) = value
                    .first()
                    .and_then(|value| value.parse().ok())
                    // CSS Fonts 4: a weight outside 1..=1000 is invalid.
                    .filter(|weight| (1..=1000).contains(weight))
                {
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
            "line-height" => {
                if let Some(line_height) = value.first().and_then(|value| number(value)) {
                    if line_height > 0.0 {
                        style.font.line_height = line_height.min(MAX_LINE_HEIGHT);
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
                    .and_then(|value| value.parse::<i64>().ok())
                    // Browsers keep z-index in 32 bits.
                    .map(|index| index.clamp(i64::from(i32::MIN), i64::from(i32::MAX)))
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
            "border-top-width" => apply_border_width(style, EdgeSide::Top, &value, context),
            "border-right-width" => apply_border_width(style, EdgeSide::Right, &value, context),
            "border-bottom-width" => apply_border_width(style, EdgeSide::Bottom, &value, context),
            "border-left-width" => apply_border_width(style, EdgeSide::Left, &value, context),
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
    clamp_placement(&mut style.grid_item);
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
        layer.position_x = parse_background_position(parts.first().copied(), true, style);
        layer.position_y = parse_background_position(parts.get(1).copied(), false, style);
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
            let last = layers.len().saturating_sub(1);
            values
                .iter()
                .cycle()
                .nth(last)
                .map_or(BackgroundBox::Border, |value| {
                    parse_background_box(value, BackgroundBox::Border)
                })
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
    for (layer, value) in layers.iter_mut().zip(values.iter().cycle()) {
        apply(layer, value);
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
            .and_then(number)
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
    let bounded = |value: f64| value.clamp(-MAX_LENGTH, MAX_LENGTH);
    if let Some(percent) = value.strip_suffix('%') {
        return number(percent).map(|value| LengthPercent::percent(bounded(value) / 100.0));
    }
    let length = if let Some(value) = value.strip_suffix("px") {
        number(value)
    } else if let Some(value) = value.strip_suffix("em") {
        number(value).map(|value| value * style.font.size)
    } else {
        number(value)
    };
    length.map(|value| LengthPercent::length(bounded(value)))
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
    let [a, b, c, d] = horizontal;
    let [e, f, g, h] = vertical;
    [(a, e), (b, f), (c, g), (d, h)].map(|(x, y)| CornerRadius { x, y })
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
            '(' => depth = depth.saturating_add(1),
            ')' => depth = depth.saturating_sub(1),
            character if character == separator && depth == 0 => {
                out.push(between(source, start, index).trim().to_string());
                start = index.saturating_add(character.len_utf8());
            }
            _ => {}
        }
    }
    out.push(between(source, start, source.len()).trim().to_string());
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
                .map(|value| number(value))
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
                let x = number(args.first()?)?;
                let y = args
                    .get(1)
                    .and_then(|value| number(value))
                    .unwrap_or(x);
                scale(x, y)
            }
            "scalex" => scale(number(args.first()?)?, 1.0),
            "scaley" => scale(1.0, number(args.first()?)?),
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
        (value, _) if value.ends_with('%') => number(value
            .trim_end_matches('%'))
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
        return number(percent).map(|value| value / 100.0);
    }
    number(value)
}

fn parse_angle(value: &str) -> Option<f64> {
    let angle = if let Some(value) = value.strip_suffix("deg") {
        number(value)
    } else if let Some(value) = value.strip_suffix("rad") {
        number(value).map(f64::to_degrees)
    } else if let Some(value) = value.strip_suffix("turn") {
        number(value).map(|value| value * 360.0)
    } else {
        number(value)
    };
    angle.filter(|angle| angle.is_finite())
}

fn function_calls(tokens: &[String]) -> Option<Vec<(String, String)>> {
    let source = css_component_text(tokens);
    let bytes = source.as_bytes();
    let mut index = 0;
    let mut calls = Vec::new();
    while index < bytes.len() {
        index = skip_while(bytes, index, |byte| byte.is_ascii_whitespace());
        let name_start = index;
        index = skip_while(bytes, index, |byte| {
            byte.is_ascii_alphanumeric() || byte == b'-'
        });
        if name_start == index || bytes.get(index) != Some(&b'(') {
            return None;
        }
        let name = between(&source, name_start, index).to_ascii_lowercase();
        index = index.saturating_add(1);
        let argument_start = index;
        let mut depth = 1usize;
        index = skip_while(bytes, index, |byte| {
            let open = depth > 0;
            match byte {
                b'(' if open => depth = depth.saturating_add(1),
                b')' if open => depth = depth.saturating_sub(1),
                _ => {}
            }
            open
        });
        if depth != 0 {
            return None;
        }
        let argument = between(&source, argument_start, index.saturating_sub(1));
        calls.push((name, argument.to_string()));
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
    while let Some(&name) = tokens.get(index) {
        if name.parse::<i64>().is_ok() {
            index = index.saturating_add(1);
            continue;
        }
        // Browsers keep counters in 32 bits.
        let authored = tokens
            .get(index.saturating_add(1))
            .and_then(|token| token.parse::<i64>().ok())
            .map(|value| value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)));
        changes.push(CounterChange {
            name: name.to_string(),
            value: authored.unwrap_or(default_value),
        });
        index = index.saturating_add(usize::from(authored.is_some()).saturating_add(1));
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
    while let Some(&first) = bytes.get(index) {
        if first.is_ascii_whitespace() || first == b',' {
            index = index.saturating_add(1);
            continue;
        }
        if matches!(first, b'\'' | b'"') {
            let start = index;
            let mut escaped = false;
            index = skip_while(bytes, index.saturating_add(1), |byte| {
                let inside = escaped || byte != first;
                escaped = !escaped && byte == b'\\';
                inside
            });
            // Both ends are ASCII quotes (or the end), so this cuts between
            // characters.
            index = index.saturating_add(usize::from(index < bytes.len()));
            let text = between(&source, start, index);
            parts.push(ContentPart::Text(unquote_css_string(text)));
            continue;
        }
        let start = index;
        index = skip_while(bytes, index, |byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
        });
        if start == index {
            index = index.saturating_add(1);
            continue;
        }
        let name = between(&source, start, index).to_ascii_lowercase();
        index = skip_while(bytes, index, |byte| byte.is_ascii_whitespace());
        if bytes.get(index) != Some(&b'(') {
            continue;
        }
        index = index.saturating_add(1);
        let arguments_start = index;
        let mut depth = 1usize;
        let mut quote = None;
        let mut previous = b'(';
        index = skip_while(bytes, index, |byte| {
            if depth == 0 {
                return false;
            }
            if let Some(active) = quote {
                if byte == active && previous != b'\\' {
                    quote = None;
                }
            } else if matches!(byte, b'\'' | b'"') {
                quote = Some(byte);
            } else if byte == b'(' {
                depth = depth.saturating_add(1);
            } else if byte == b')' {
                depth = depth.saturating_sub(1);
            }
            previous = byte;
            true
        });
        // The byte before `index` is normally the closing parenthesis. A string
        // that ends in a backslash can leave the scan inside a quote, and then
        // that byte may be the middle of a multi-byte character: back up.
        let mut arguments_end = index.saturating_sub(1).max(arguments_start);
        while !source.is_char_boundary(arguments_end) {
            arguments_end = arguments_end.saturating_sub(1);
        }
        let arguments = split_css_arguments(between(&source, arguments_start, arguments_end));
        match name.as_str() {
            "attr" => {
                if let Some(attribute) = arguments.first().filter(|name| !name.trim().is_empty()) {
                    parts.push(ContentPart::Attribute(
                        attribute.trim().to_ascii_lowercase(),
                    ));
                }
            }
            "counter" => {
                if let Some(counter) = arguments.first().filter(|name| !name.trim().is_empty()) {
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
                if let Some(counter) = arguments.first().filter(|name| !name.trim().is_empty()) {
                    parts.push(ContentPart::Counters {
                        name: counter.trim().to_string(),
                        separator: arguments
                            .get(1)
                            .map(|separator| unquote_css_string(separator))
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
    (!parts.is_empty() && parts.len() <= MAX_CONTENT_PARTS).then_some(parts)
}

fn split_css_arguments(value: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut start = 0;
    let mut quote = None;
    let mut escaped = false;
    for (index, character) in value.char_indices() {
        if let Some(active) = quote {
            if !escaped && character == active {
                quote = None;
            }
            escaped = !escaped && character == '\\';
        } else if matches!(character, '\'' | '"') {
            quote = Some(character);
        } else if character == ',' {
            values.push(between(value, start, index).trim().to_string());
            start = index.saturating_add(1);
        }
    }
    values.push(between(value, start, value.len()).trim().to_string());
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
    style.grid_container.align_items = parse_grid_alignment(value.get(..1).unwrap_or_default());
    style.grid_container.justify_items = value
        .get(1..2)
        .map(parse_grid_alignment)
        .unwrap_or(style.grid_container.align_items);
}

fn apply_place_self(style: &mut HtmlComputedStyle, value: &[String]) {
    if value.is_empty() {
        return;
    }
    style.grid_item.align_self = parse_grid_self_alignment(value.get(..1).unwrap_or_default());
    style.grid_item.justify_self = value
        .get(1..2)
        .map(parse_grid_self_alignment)
        .unwrap_or(style.grid_item.align_self);
}

fn apply_place_content(style: &mut HtmlComputedStyle, value: &[String]) {
    if value.is_empty() {
        return;
    }
    style.grid_container.align_content = parse_grid_content_alignment(value.get(..1).unwrap_or_default());
    style.grid_container.justify_content = value
        .get(1..2)
        .map(parse_grid_content_alignment)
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
    grid::parse_track_list(&source)
}

fn parse_grid_track(
    value: &[String],
    style: &HtmlComputedStyle,
    context: &HtmlStyleContext,
) -> Option<GridTrack> {
    let source = normalized_grid_track_source(value, style, context);
    grid::parse_track(&source)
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
                .take(MAX_GRID_TRACKS)
                .collect()
        })
        .take(MAX_GRID_TRACKS)
        .collect()
}

fn apply_grid_template(
    style: &mut HtmlComputedStyle,
    value: &[String],
    context: &HtmlStyleContext,
) {
    let mut halves = value.splitn(2, |token| token == "/");
    let (Some(before), Some(after)) = (halves.next(), halves.next()) else {
        return;
    };
    if let Some(rows) = parse_grid_track_list(before, style, context) {
        style.grid_container.template_rows = rows;
    }
    if let Some(columns) = parse_grid_track_list(after, style, context) {
        style.grid_container.template_columns = columns;
    }
}

fn apply_grid_axis_shorthand(item: &mut GridItemStyle, column: bool, value: &[String]) {
    let mut halves = value.splitn(2, |token| token == "/");
    let start = halves.next().unwrap_or_default();
    let end = halves.next().unwrap_or_default();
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
    // row-start / column-start / row-end / column-end
    let sides = [(false, true), (true, true), (false, false), (true, false)];
    for ((column, start), part) in sides.into_iter().zip(value.split(|token| token == "/")) {
        apply_grid_line(item, column, start, part);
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
    number(value.first()?)
        .filter(|value| *value >= 0.0)
        .map(|value| value.min(MAX_LENGTH))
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
            .and_then(number)
            .map(|value| FlexBasis::Percent(value.clamp(0.0, MAX_LENGTH) / 100.0))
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
    let mut numbers = value
        .iter()
        .filter_map(|token| number(token))
        .filter(|value| *value >= 0.0)
        .map(|value| value.min(MAX_LENGTH));
    if let Some(grow) = numbers.next() {
        style.flex_item.grow = grow;
        style.flex_item.shrink = numbers.next().unwrap_or(1.0);
        style.flex_item.basis = value
            .iter()
            .find(|token| number(token).is_none())
            .map(|token| parse_flex_basis(std::slice::from_ref(token), style, context))
            .unwrap_or(FlexBasis::Percent(0.0));
    }
}

fn collect_style_rules(
    node: &GrammarASTNode,
    media: &[Vec<String>],
    rules: &mut Vec<StyleRule>,
) {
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
    let token = tokens.get(href_index)?;
    let (href, consumed) = if token == "url" || token == "url(" {
        let value = tokens.get(href_index.saturating_add(1))?;
        (trim_css_string(value), 2)
    } else if let Some(value) = token.strip_prefix("url(") {
        (trim_css_string(value.trim_end_matches(')')), 1)
    } else {
        (trim_css_string(token), 1)
    };
    if href.is_empty() {
        return None;
    }
    let media = tokens
        .iter()
        .skip(href_index.saturating_add(consumed))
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
    if source.len() > MAX_INLINE_STYLE_BYTES {
        return Err(limit_error("style attribute bytes", MAX_INLINE_STYLE_BYTES));
    }
    let list = inline_declaration_list(source);
    if list.is_empty() {
        return Ok(Vec::new());
    }
    let stylesheet = HtmlAuthorStylesheet::parse(&format!("* {{{list}}}"))?;
    Ok(stylesheet
        .rules
        .into_iter()
        .next()
        .map(|rule| rule.declarations)
        .unwrap_or_default())
}

/// The property a declaration names: `col\6F r` is `color`.
///
/// Custom properties stay as written, because `var()` looks them up by the
/// undecoded value token.
fn property_name(written: &str) -> String {
    if written.starts_with("--") {
        written.to_ascii_lowercase()
    } else {
        decode_css_escapes(written).to_ascii_lowercase()
    }
}

fn collect_direct_declarations(node: &GrammarASTNode, declarations: &mut Vec<Declaration>) {
    if node.rule_name == "qualified_rule" || node.rule_name == "at_rule" {
        return;
    }
    if node.rule_name == "declaration" {
        let property = descendant_named_node(node, "property")
            .and_then(|property| descendant_tokens(property).first().map(|name| property_name(name)));
        // Only a custom property may be declared empty, and empty is a value:
        // `var(--x)` then stands for nothing instead of taking its fallback.
        let value = descendant_named_node(node, "value_list")
            .map(descendant_css_value_tokens)
            .or_else(|| {
                property
                    .as_deref()
                    .is_some_and(|property| property.starts_with("--"))
                    .then(Vec::new)
            });
        let value = value.filter(|value| value.len() <= MAX_VALUE_TOKENS);
        if let (Some(property), Some(value)) = (property, value) {
            declarations.push(Declaration {
                property,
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
                tokens.push(quote_css_string(&decode_css_escapes(&token.value)));
            }
            ASTNodeOrToken::Token(token) => tokens.push(token.value.clone()),
        }
    }
}

/// A string value as a quoted token, its escapes already decoded. The only
/// escapes it then holds are the two [`unquote_css_string`] removes.
fn quote_css_string(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len().saturating_add(2));
    quoted.push('"');
    for character in text.chars() {
        if matches!(character, '"' | '\\') {
            quoted.push('\\');
        }
        quoted.push(character);
    }
    quoted.push('"');
    quoted
}

/// The text of a quoted string: the surrounding quotes and one level of
/// backslashes removed. Anything unquoted is returned as written.
fn unquote_css_string(value: &str) -> String {
    let Some(quote) = value.chars().next().filter(|c| matches!(c, '\'' | '"')) else {
        return value.to_string();
    };
    let mut text = String::new();
    let mut characters = value.chars();
    characters.next();
    while let Some(character) = characters.next() {
        match character {
            '\\' => text.push(characters.next().unwrap_or('\\')),
            _ if character == quote => break,
            _ => text.push(character),
        }
    }
    text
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

fn expand_declaration(declaration: &Declaration) -> Vec<(String, Vec<String>)> {
    // `border` is the three side shorthands at once, so that it competes with
    // the side longhands by priority and order like any other declaration.
    if declaration.property == "border" {
        return ["top", "right", "bottom", "left"]
            .into_iter()
            .flat_map(|side| {
                expand_declaration(&Declaration {
                    property: format!("border-{side}"),
                    ..declaration.clone()
                })
            })
            .collect();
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

#[derive(Clone, Copy)]
enum EdgeSide {
    Top,
    Right,
    Bottom,
    Left,
}

impl EdgeSide {
    /// This side's entry of a `[top, right, bottom, left]` array.
    fn of<T>(self, sides: &[T; 4]) -> &T {
        let [top, right, bottom, left] = sides;
        match self {
            Self::Top => top,
            Self::Right => right,
            Self::Bottom => bottom,
            Self::Left => left,
        }
    }

    fn of_mut<T>(self, sides: &mut [T; 4]) -> &mut T {
        let [top, right, bottom, left] = sides;
        match self {
            Self::Top => top,
            Self::Right => right,
            Self::Bottom => bottom,
            Self::Left => left,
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
    number(value.strip_suffix("px")?)
        .filter(|value| *value >= 0.0)
        .map(|value| value.min(MAX_LENGTH))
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
    // `number * scale` may exceed every finite length: clamp, as CSS does.
    crate::number(number)
        .map(|number| number * scale)
        .filter(|value| *value >= 0.0)
        .map(|value| value.min(MAX_LENGTH))
}

fn parse_percentage(value: &[String]) -> Option<f64> {
    number(value.first()?.trim().strip_suffix('%')?)
        .filter(|value| *value >= 0.0)
        .map(|value| value.min(MAX_LENGTH) / 100.0)
}

fn parse_aspect_ratio(value: &[String]) -> Option<f64> {
    let authored = value
        .iter()
        .filter(|token| token.as_str() != "auto")
        .cloned()
        .collect::<String>();
    let (numerator, denominator) = authored.split_once('/').unwrap_or((authored.as_str(), "1"));
    let numerator = number(numerator)?;
    let denominator = number(denominator)?;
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
        *side.of_mut(&mut style.margin_auto) = true;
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
    *side.of_mut(&mut style.border_color) = parse_color(value);
}

fn apply_border_style(style: &mut HtmlComputedStyle, side: EdgeSide, value: &[String]) {
    if let Some(value) = value.first().filter(|value| is_border_style(value)) {
        *side.of_mut(&mut style.border_style) = value.clone();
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
    // The slices below index bytes, and `#é1` is three of them.
    if !hex.is_ascii() {
        return None;
    }
    let pair = |from: usize, to: usize| u8::from_str_radix(hex.get(from..to)?, 16).ok();
    match hex.len() {
        // A short colour doubles each digit: `f` is `ff`.
        3 => Some(rgb(
            pair(0, 1)?.saturating_mul(17),
            pair(1, 2)?.saturating_mul(17),
            pair(2, 3)?.saturating_mul(17),
        )),
        6 => Some(rgb(pair(0, 2)?, pair(2, 4)?, pair(4, 6)?)),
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
    number(value?.trim().trim_end_matches("px"))
        .filter(|value| *value >= 0.0)
        .map(|value| value.min(MAX_LENGTH))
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
        values.insert("focusOrder".into(), ExtValue::Int(int(order)));
        values.insert(
            "tabIndex".into(),
            ExtValue::Int(i64::from(sequential_focus_order(node).unwrap_or_default())),
        );
    }
    if let Some(order) = access_order {
        values.insert("accessOrder".into(), ExtValue::Int(int(order)));
    }
    if let Some(index) = disclosure_index {
        values.insert("disclosureIndex".into(), ExtValue::Int(int(index)));
    }
    if let (Some(index), Some(kind)) = (top_layer_index, top_layer_kind) {
        values.insert("topLayerIndex".into(), ExtValue::Int(int(index)));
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

fn sequential_focus_order(node: &BrowserRenderNode) -> Option<i32> {
    if node.disabled
        || node.hidden
        || node.inert
        || node.aria_hidden
        || node.aria_disabled.as_deref() == Some("true")
    {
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
    !node.accesskey.is_empty()
        && !node.disabled
        && !node.hidden
        && !node.inert
        && !node.aria_hidden
        && node.aria_disabled.as_deref() != Some("true")
}

fn image_map_ext(
    node: &BrowserRenderNode,
    state: &mut ConversionState<'_>,
    image_index: Option<usize>,
) -> Option<ExtValue> {
    if node.role != "image" {
        return None;
    }
    let name = node.usemap.as_deref()?.trim().strip_prefix('#')?.trim();
    if name.is_empty() {
        return None;
    }
    let map = state.image_maps.iter().find(|map| map.name == name)?;
    let image_index = image_index?;
    let image_key = node
        .id
        .as_deref()
        .filter(|id| !id.is_empty())
        .map(|id| format!("id:{id}"))
        .unwrap_or_else(|| format!("index:{image_index}"));
    let mut areas = Vec::new();
    let mut omitted = false;
    for &(index, area) in &map.areas {
        if !state.image_areas_exhausted {
            let records = state.image_area_records.saturating_add(1);
            let bytes = state
                .image_area_bytes
                .saturating_add(area_record_bytes(area, &image_key, name));
            if records > MAX_IMAGE_MAP_AREAS || bytes > MAX_IMAGE_MAP_BYTES {
                state.image_areas_exhausted = true;
            } else {
                (state.image_area_records, state.image_area_bytes) = (records, bytes);
            }
        }
        if state.image_areas_exhausted {
            omitted = true;
            break;
        }
        state.stats.area_steps = state.stats.area_steps.saturating_add(1);
        let href = area_href(area).unwrap_or_default();
        areas.push({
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
            values.insert("areaIndex".into(), ExtValue::Int(int(index)));
            if !area.accesskey.is_empty() {
                values.insert(
                    "accessKeys".into(),
                    ExtValue::List(area.accesskey.iter().cloned().map(ExtValue::Str).collect()),
                );
                if access_key_eligible(area) {
                    values.insert(
                        "accessOrder".into(),
                        ExtValue::Int(int(state.access_index)),
                    );
                    state.access_index = state.access_index.saturating_add(1);
                }
            }
            if let Some(tab_index) = sequential_focus_order(area) {
                let order = state.focus_index;
                state.focus_index = state.focus_index.saturating_add(1);
                values.insert("focusOrder".into(), ExtValue::Int(int(order)));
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
            ExtValue::Map(values)
        });
    }
    let mut values = HashMap::from([
        ("name".into(), ExtValue::Str(map.name.into())),
        ("imageIndex".into(), ExtValue::Int(int(image_index))),
        ("areas".into(), ExtValue::List(areas)),
    ]);
    if let Some(width) = parse_dimension(node.width.as_deref()).filter(|width| *width > 0.0) {
        values.insert("coordinateWidth".into(), ExtValue::Float(width));
    }
    if let Some(height) = parse_dimension(node.height.as_deref()).filter(|height| *height > 0.0) {
        values.insert("coordinateHeight".into(), ExtValue::Float(height));
    }
    if omitted {
        values.insert("areasOmitted".into(), ExtValue::Bool(true));
    }
    Some(ExtValue::Map(values))
}

fn root_html_ext(style_budget_exhausted: bool) -> ExtValue {
    let mut values = HashMap::from([(
        "role".into(),
        ExtValue::Str("document".into()),
    )]);
    if style_budget_exhausted {
        values.insert("styleBudgetExhausted".into(), ExtValue::Bool(true));
    }
    ExtValue::Map(values)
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
        ExtValue::Bool(*EdgeSide::Left.of(&style.margin_auto)),
    );
    values.insert(
        "marginRightAuto".into(),
        ExtValue::Bool(*EdgeSide::Right.of(&style.margin_auto)),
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
                color_ext(side.of(&style.border_color).unwrap_or(style.painted_color())),
            );
            values.insert(
                format!("border{name}Style"),
                ExtValue::Str(side.of(&style.border_style).clone()),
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
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::get_unwrap
)]
mod tests {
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);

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
        let render =
            parse_browser_render_tree("<a href='https://example.test/seen'>Seen</a>").unwrap();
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
        assert_eq!(first_text(&layout).unwrap().color, rgb(0, 128, 0));
        // An empty value costs that declaration, not the sheet.
        let empty = HtmlAuthorStylesheet::parse("p { color: ; }").expect("recovered");
        assert_eq!(empty.dropped(), 1);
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let render = parse_browser_render_tree(
            "<div id='effect'>Layered <a href='next.html'>link</a></div>",
        )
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let render =
            parse_browser_render_tree("<img id='hero' src='hero.gif' alt='hero'>").unwrap();
        let context = HtmlStyleContext::with_author_stylesheets(
            mosaic_html_theme(),
            ["#hero { width: 80px; height: auto; aspect-ratio: 4 / 3; object-fit: cover; }"],
        )
        .unwrap()
        .with_image_intrinsics([("hero.gif".into(), 40.0, 80.0)]);
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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
        let closed = parse_browser_render_tree(
            "<details><summary>More</summary><p>Hidden body</p></details>",
        )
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
            vec![
                "Mosaic lives",
                "The browser pipeline is",
                " connected",
                ".",
            ]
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
        let layout =
            html_render_tree_to_layout_with_style_context(&render, &context, &never_visited);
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

    fn collect_layout_controls(
        node: &LayoutNode,
    ) -> Vec<(layout_controls::ControlState, &LayoutNode)> {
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

    fn find_positioned_text<'a>(
        node: &'a PositionedNode,
        value: &str,
    ) -> Option<&'a PositionedNode> {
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
}
