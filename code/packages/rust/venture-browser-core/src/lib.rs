//! Host-neutral navigation and page-loading orchestration for Venture.
//!
//! The platform shell owns windows, events, font implementations, and the
//! final paint backend. This crate composes the shared network, HTML, layout,
//! paint, and asynchronous image-resource lifecycle.

mod contenteditable;

pub use contenteditable::{
    ContentEditableAccessibilityState, ContentEditableDiagnostic, ContentEditableEffect,
    ContentEditableMode, ContentEditableModel, ContentEditableSnapshot,
    ContentEditableSnapshotEntry,
};

use browser_bookmarks::transact as transact_bookmarks;
pub use browser_bookmarks::{
    Bookmark, BookmarkCatalog, BookmarkChange, BookmarkRepository, BookmarkRepositoryError,
    BookmarkUrl, MemoryBookmarkRepository,
};
pub use browser_form_controls::{
    format_typed_value, normalize_color, parse_typed_step, parse_typed_value, step_typed_value,
    text_editor_presentation, typed_constraints, BrowserControlModel, ControlAccessibilityAction,
    ControlAutofillDescriptor, ControlAutofillOutcome, ControlAutofillTransaction,
    ControlAutofillValue, ControlChoiceOptionState, ControlChoiceState, ControlClipboardPayload,
    ControlDefaultState, ControlEditorPresentation, ControlEditorState, ControlEffect,
    ControlFileItemState, ControlFilePickerRequest, ControlFileState, ControlKey,
    ControlMutationEvent, ControlMutationEventKind, ControlMutationSource, ControlNavigationUnit,
    ControlRect, ControlRestorationEntry, ControlSelection, ControlStateDiagnostic,
    ControlStatePrivacy, ControlStateSnapshot, ControlSuggestionDiagnostic,
    ControlSuggestionOption, ControlSuggestionPickerAction, ControlSuggestionState,
    ControlTextDirection, ControlTextMetrics, ControlValueDiagnostic, ControlValueState,
    CustomElementAccessibilityAction, CustomElementAccessibilityProjection,
    CustomElementAccessibilityState, CustomElementAccessibilityValue, CustomElementDiagnostic,
    CustomElementFormAssociation, CustomElementFormEntry, CustomElementFormEntryValue,
    CustomElementFormValue, CustomElementInternalsError, CustomElementLifecycleEvent,
    CustomElementRestorationEntry, CustomElementStateRestoreMode, CustomElementSubmissionGroup,
    CustomElementValidity, FileAcceptFilter, FormAssociatedCustomElementState, HostFileSelection,
    LiveValueKind, LiveValueState, MeterValueRegion, OutputDependencyValue, TypedValue,
    TypedValueConstraints, MAX_DATALIST_OPTIONS, MAX_SUGGESTION_QUERY_BYTES,
    MAX_SUGGESTION_RESULTS,
};
pub use browser_form_submission::{
    check_form_validity, dispatch_activation_with_image_coordinates, dispatch_form_reset,
    dispatch_implicit_submission, dispatch_request_submit, report_form_validity, FormActivation,
    FormDataEntry, FormDataValue, FormDiagnostic, FormDispatchOutcome, FormEntry, FormFileEntry,
    FormLifecycleEvent, FormMethod, FormNavigation, FormPlanningError, FormValidationMode,
    FormValidationReport, ImageSubmitCoordinates,
};
use browser_form_submission::{
    check_form_validity as check_planned_form_validity,
    report_form_validity as report_planned_form_validity,
};
pub use browser_navigation::{NavigationEntryId, NavigationHistory, VisitedLinks, VisitedUrl};
use coding_adventures_html_parser::BrowserRenderNode;
use coding_adventures_html_parser::{parse_html, BrowserDocument, BrowserRenderTree};
use html_to_layout::{html_media_query_applies, HtmlAuthorStylesheet, HtmlStyleContext, HtmlTheme};
use html_to_paint::{
    decode_image_resource, hit_test_control, hit_test_disclosure, hit_test_link,
    hit_test_top_layer, html_render_tree_to_paint_with_style_context,
    resolve_scene_image_resources_incrementally, scene_image_resource_uris, ControlRegion,
    DisclosureRegion, FetchedImage, HtmlImageResolver, HtmlImageResource, HtmlImageResourceError,
    HtmlPaintOutput, HtmlPaintViewport, LinkRegion, TopLayerRegion,
};
use http1_client::HttpClient;
use layout_ir::{ExtValue, PositionedNode, TextMeasurer};
use paint_instructions::{
    PaintBase, PaintGroup, PaintInstruction, PaintRect, PaintScene, PixelContainer,
};
use std::fmt;
use text_interfaces::{FontMetrics, FontResolver, TextShaper};
use url_parser::{percent_decode, Url};

pub const VERSION: &str = "0.8.0";

const CONTROL_TEXT_METRICS: ControlTextMetrics = ControlTextMetrics {
    advance: 8.0,
    line_height: 18.0,
    inset_x: 8.0,
    inset_y: 5.0,
    caret_width: 1.5,
};
const EDITOR_OVERLAY_PREFIX: &str = "venture-editor:";
const PAGE_FOCUS_OVERLAY_PREFIX: &str = "venture-page-focus:";
const FIND_OVERLAY_PREFIX: &str = "venture-find:";
const SESSION_HISTORY_STATE_LIMIT: usize = 64;
pub const MAX_FIND_MATCHES: usize = 256;

fn apply_details_open_states(
    nodes: &mut [BrowserRenderNode],
    states: &[(usize, bool)],
    details_index: &mut usize,
) {
    for node in nodes {
        if node.disclosure_kind.as_deref() == Some("details") {
            if let Some((_, open)) = states.iter().find(|(index, _)| *index == *details_index) {
                node.open = *open;
            }
            *details_index += 1;
        }
        apply_details_open_states(&mut node.children, states, details_index);
    }
}

#[derive(Clone, Debug)]
struct TopLayerSnapshot {
    key: String,
    id: Option<String>,
    name: String,
    kind: String,
    mode: String,
    open: bool,
    modal: bool,
    light_dismiss: bool,
    escape_dismiss: bool,
}

fn top_layer_snapshots(tree: &BrowserRenderTree) -> Vec<TopLayerSnapshot> {
    fn collect(nodes: &[BrowserRenderNode], index: &mut usize, out: &mut Vec<TopLayerSnapshot>) {
        for node in nodes {
            let kind = if node.disclosure_kind.as_deref() == Some("dialog") {
                Some("dialog")
            } else if node.popover.is_some() {
                Some("popover")
            } else {
                None
            };
            if let Some(kind) = kind {
                let current = *index;
                *index += 1;
                let key = node
                    .id
                    .as_deref()
                    .filter(|id| !id.is_empty())
                    .map(|id| format!("top-layer:id:{id}"))
                    .unwrap_or_else(|| format!("top-layer:{current}"));
                let mode = if kind == "popover" {
                    node.popover
                        .clone()
                        .filter(|mode| !mode.is_empty())
                        .unwrap_or_else(|| "auto".into())
                } else if node.aria_modal.as_deref() == Some("true") {
                    "modal".into()
                } else {
                    "nonmodal".into()
                };
                let default_closedby = if mode == "modal" {
                    "closerequest"
                } else {
                    "none"
                };
                out.push(TopLayerSnapshot {
                    key,
                    id: node.id.clone(),
                    name: node
                        .accessible_name
                        .clone()
                        .or_else(|| node.text.clone())
                        .or_else(|| node.id.clone())
                        .unwrap_or_else(|| {
                            if kind == "dialog" {
                                "Dialog"
                            } else {
                                "Popover"
                            }
                            .into()
                        }),
                    kind: kind.into(),
                    mode: mode.clone(),
                    open: node.open,
                    modal: mode == "modal",
                    light_dismiss: kind == "popover" && mode != "manual"
                        || kind == "dialog" && default_closedby == "any",
                    escape_dismiss: kind == "popover"
                        || kind == "dialog" && default_closedby != "none",
                });
            }
            collect(&node.children, index, out);
        }
    }
    let mut result = Vec::new();
    collect(&tree.children, &mut 0, &mut result);
    result
}

fn set_top_layer_node_state(
    nodes: &mut [BrowserRenderNode],
    target_id: &str,
    open: bool,
    modal: bool,
) -> bool {
    for node in nodes {
        let is_surface =
            node.disclosure_kind.as_deref() == Some("dialog") || node.popover.is_some();
        if is_surface && node.id.as_deref() == Some(target_id) {
            node.open = open;
            if node.disclosure_kind.as_deref() == Some("dialog") {
                node.aria_modal = modal.then(|| "true".into());
            }
            return true;
        }
        if set_top_layer_node_state(&mut node.children, target_id, open, modal) {
            return true;
        }
    }
    false
}

fn control_top_layer_command(tree: &BrowserRenderTree, key: &str) -> Option<(String, String)> {
    fn find(
        nodes: &[BrowserRenderNode],
        key: &str,
        control_index: &mut usize,
    ) -> Option<(String, String)> {
        for node in nodes {
            if node.role == "control"
                && node.control_type.as_deref() != Some("hidden")
                && !node.hidden
            {
                let candidate = browser_form_controls::control_key(node, *control_index);
                *control_index += 1;
                if candidate == key {
                    let target = node
                        .command_for
                        .clone()
                        .or_else(|| node.popover_target.clone())?;
                    let action = node.command.clone().unwrap_or_else(|| {
                        format!(
                            "popover-{}",
                            node.popover_target_action.as_deref().unwrap_or("toggle")
                        )
                    });
                    return Some((action, target));
                }
            }
            if let Some(command) = find(&node.children, key, control_index) {
                return Some(command);
            }
        }
        None
    }
    find(&tree.children, key, &mut 0)
}

fn top_layer_action_from_command(command: &str) -> Option<TopLayerAccessibilityAction> {
    Some(match command {
        "show" => TopLayerAccessibilityAction::Show,
        "show-modal" => TopLayerAccessibilityAction::ShowModal,
        "close" | "request-close" => TopLayerAccessibilityAction::Close,
        "toggle-popover" | "popover-toggle" => TopLayerAccessibilityAction::TogglePopover,
        "show-popover" | "popover-show" => TopLayerAccessibilityAction::ShowPopover,
        "hide-popover" | "popover-hide" => TopLayerAccessibilityAction::HidePopover,
        _ => return None,
    })
}

fn controls_inside_top_layer(tree: &BrowserRenderTree, target_id: &str) -> Vec<String> {
    fn collect(
        nodes: &[BrowserRenderNode],
        target_id: &str,
        inside: bool,
        control_index: &mut usize,
        out: &mut Vec<String>,
    ) {
        for node in nodes {
            let inside = inside || node.id.as_deref() == Some(target_id);
            if node.role == "control"
                && node.control_type.as_deref() != Some("hidden")
                && !node.hidden
            {
                let key = browser_form_controls::control_key(node, *control_index);
                *control_index += 1;
                if inside && !node.disabled {
                    out.push(key);
                }
            }
            collect(&node.children, target_id, inside, control_index, out);
        }
    }
    let mut result = Vec::new();
    collect(&tree.children, target_id, false, &mut 0, &mut result);
    result
}

fn same_document_fragment(current: &str, requested: &str) -> Option<Option<String>> {
    let mut current = Url::parse(current).ok()?.canonicalize().ok()?;
    let mut requested = Url::parse(requested).ok()?.canonicalize().ok()?;
    let has_fragment_transition = current.fragment.is_some() || requested.fragment.is_some();
    let fragment = requested.fragment.take();
    current.fragment = None;
    (has_fragment_transition && current.to_url_string() == requested.to_url_string())
        .then_some(fragment)
}

fn fragmentless_request(url: &str) -> (String, Option<String>) {
    let Ok(mut parsed) = Url::parse(url) else {
        return (url.to_string(), None);
    };
    let fragment = parsed.fragment.take();
    (parsed.to_url_string(), fragment)
}

fn navigation_target_offset(node: &PositionedNode, target: &str) -> Option<f64> {
    fn html_string<'a>(node: &'a PositionedNode, key: &str) -> Option<&'a str> {
        let ExtValue::Map(values) = node.ext.get("html")? else {
            return None;
        };
        let ExtValue::Str(value) = values.get(key)? else {
            return None;
        };
        Some(value)
    }

    fn find(node: &PositionedNode, parent_y: f64, target: &str) -> Option<f64> {
        let y = parent_y + node.y;
        if node.id.as_deref() == Some(target) || html_string(node, "name") == Some(target) {
            return Some(y);
        }
        node.children
            .iter()
            .find_map(|child| find(child, y, target))
    }

    find(node, 0.0, target)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserFindState {
    pub open: bool,
    pub query: String,
    pub match_count: usize,
    pub active_match: Option<usize>,
    pub wrapped: bool,
    pub truncated: bool,
}

impl BrowserFindState {
    pub fn result_label(&self) -> String {
        match (self.active_match, self.match_count) {
            (_, 0) if self.query.is_empty() => String::new(),
            (_, 0) => "No matches".into(),
            (Some(active), count) => {
                let suffix = if self.truncated { "+" } else { "" };
                format!("{} of {count}{suffix}", active + 1)
            }
            _ => String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserFindDiagnostic {
    pub code: &'static str,
    pub message: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
struct BrowserFindFragment {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    fixed: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct BrowserFindMatch {
    fragments: Vec<BrowserFindFragment>,
    fixed: bool,
}

#[derive(Clone, Debug)]
struct BrowserFindTextRun {
    folded_start: usize,
    folded_end: usize,
    scalar_positions: Vec<(usize, usize)>,
    scalar_count: usize,
    fragment: BrowserFindFragment,
}

#[derive(Default)]
struct BrowserFindTextStream {
    folded: String,
    runs: Vec<BrowserFindTextRun>,
}

impl BrowserFindTextStream {
    fn separate(&mut self) {
        if !self.folded.is_empty() && !self.folded.ends_with('\0') {
            self.folded.push('\0');
        }
    }

    fn push_text(&mut self, value: &str, fragment: BrowserFindFragment) {
        let (folded, scalar_positions) = fold_find_text(value);
        if folded.is_empty() {
            return;
        }
        if self
            .runs
            .last()
            .is_some_and(|previous| previous.fragment.fixed != fragment.fixed)
        {
            self.separate();
        }
        let folded_start = self.folded.len();
        self.folded.push_str(&folded);
        self.runs.push(BrowserFindTextRun {
            folded_start,
            folded_end: self.folded.len(),
            scalar_count: value.chars().count().max(1),
            scalar_positions,
            fragment,
        });
    }
}

fn collect_find_text(
    node: &PositionedNode,
    parent_x: f64,
    parent_y: f64,
    inherited_fixed: bool,
    stream: &mut BrowserFindTextStream,
) {
    let x = parent_x + node.x;
    let y = parent_y + node.y;
    let fixed = inherited_fixed || positioned_node_is_fixed(node);
    let block_boundary = positioned_node_breaks_find_text(node);
    if block_boundary {
        stream.separate();
    }
    if let Some(layout_ir::Content::Text(text)) = &node.content {
        stream.push_text(
            &text.value,
            BrowserFindFragment {
                x,
                y,
                width: node.width,
                height: node.height.max(1.0),
                fixed,
            },
        );
    }
    for child in &node.children {
        collect_find_text(child, x, y, fixed, stream);
    }
    if block_boundary {
        stream.separate();
    }
}

fn find_matches_in_stream(
    stream: &BrowserFindTextStream,
    folded_query: &str,
) -> (Vec<BrowserFindMatch>, bool) {
    let mut matches = Vec::new();
    let mut search_start = 0;
    let mut truncated = false;
    while let Some(relative) = stream.folded[search_start..].find(folded_query) {
        if matches.len() == MAX_FIND_MATCHES {
            truncated = true;
            break;
        }
        let start = search_start + relative;
        let end = start + folded_query.len();
        let fragments = stream
            .runs
            .iter()
            .filter_map(|run| find_fragment_for_overlap(run, start, end))
            .collect::<Vec<_>>();
        if let Some(first) = fragments.first() {
            matches.push(BrowserFindMatch {
                fixed: first.fixed,
                fragments,
            });
        }
        search_start = end;
        if search_start >= stream.folded.len() {
            break;
        }
    }
    (matches, truncated)
}

fn find_fragment_for_overlap(
    run: &BrowserFindTextRun,
    match_start: usize,
    match_end: usize,
) -> Option<BrowserFindFragment> {
    let start = match_start.max(run.folded_start);
    let end = match_end.min(run.folded_end);
    if start >= end {
        return None;
    }
    let relative_start = start - run.folded_start;
    let relative_end = end - run.folded_start;
    let start_scalar = run
        .scalar_positions
        .iter()
        .find(|(byte, _)| *byte == relative_start)
        .map_or(0, |(_, scalar)| *scalar);
    let end_scalar = run
        .scalar_positions
        .iter()
        .find(|(byte, _)| *byte == relative_end)
        .map_or(run.scalar_count, |(_, scalar)| *scalar)
        .max(start_scalar + 1)
        .min(run.scalar_count);
    Some(BrowserFindFragment {
        x: run.fragment.x + run.fragment.width * start_scalar as f64 / run.scalar_count as f64,
        y: run.fragment.y,
        width: (run.fragment.width * (end_scalar - start_scalar) as f64 / run.scalar_count as f64)
            .max(1.0),
        height: run.fragment.height,
        fixed: run.fragment.fixed,
    })
}

fn fold_find_text(value: &str) -> (String, Vec<(usize, usize)>) {
    let mut folded = String::new();
    let mut positions = Vec::new();
    let mut scalar_count = 0;
    for (scalar, character) in value.chars().enumerate() {
        scalar_count = scalar + 1;
        for lowercase in character.to_lowercase() {
            positions.push((folded.len(), scalar));
            folded.push(lowercase);
        }
    }
    positions.push((folded.len(), scalar_count));
    (folded, positions)
}

fn positioned_node_is_fixed(node: &PositionedNode) -> bool {
    let Some(ExtValue::Map(values)) = node.ext.get("positioned") else {
        return false;
    };
    matches!(values.get("position"), Some(ExtValue::Str(value)) if value == "fixed")
}

fn positioned_node_breaks_find_text(node: &PositionedNode) -> bool {
    let Some(ExtValue::Map(values)) = node.ext.get("block") else {
        return false;
    };
    let Some(ExtValue::Str(display)) = values.get("display") else {
        return false;
    };
    !display.starts_with("inline") && display != "line-break"
}

/// Mosaic `VentureChrome` slot names, in interface declaration order.
pub const VENTURE_CHROME_SLOT_NAMES: [&str; 52] = [
    "address",
    "page-title",
    "status-text",
    "back-disabled",
    "forward-disabled",
    "stop-disabled",
    "bookmark-label",
    "bookmark-disabled",
    "bookmarks-label",
    "bookmarks-disabled",
    "bookmarks-open",
    "bookmarks-position",
    "bookmarks-title",
    "bookmarks-address",
    "bookmarks-previous-disabled",
    "bookmarks-next-disabled",
    "bookmarks-navigate-disabled",
    "history-label",
    "history-disabled",
    "history-open",
    "history-position",
    "history-title",
    "history-address",
    "history-previous-disabled",
    "history-next-disabled",
    "history-navigate-disabled",
    "copy-address-disabled",
    "open-page-disabled",
    "save-page-disabled",
    "print-page-disabled",
    "share-page-disabled",
    "page-info-disabled",
    "page-info-open",
    "page-info-title",
    "page-info-address",
    "page-info-requested-address",
    "page-info-status",
    "page-info-resources",
    "zoom-label",
    "zoom-out-disabled",
    "zoom-reset-disabled",
    "zoom-in-disabled",
    "view-source-disabled",
    "view-source-open",
    "view-source-title",
    "view-source-address",
    "view-source-content",
    "find-open",
    "find-query",
    "find-result-label",
    "find-disabled",
    "navigation-disabled",
];

/// Host-owned Mosaic node slot that mounts the native page renderer.
pub const VENTURE_CHROME_HOST_SURFACE_SLOT_NAME: &str = "content-surface";

/// Mosaic `VentureChrome` event names, in interface declaration order.
pub const VENTURE_CHROME_EVENT_NAMES: [&str; 36] = [
    "onBack",
    "onForward",
    "onHome",
    "onReload",
    "onStop",
    "onToggleBookmark",
    "onBookmarksOpen",
    "onBookmarksPrevious",
    "onBookmarksNext",
    "onBookmarksNavigate",
    "onBookmarksClose",
    "onHistoryOpen",
    "onHistoryPrevious",
    "onHistoryNext",
    "onHistoryNavigate",
    "onHistoryClose",
    "onCopyAddress",
    "onOpenPageInNewWindow",
    "onSavePage",
    "onPrintPage",
    "onSharePage",
    "onPageInfo",
    "onPageInfoClose",
    "onZoomOut",
    "onZoomReset",
    "onZoomIn",
    "onViewSource",
    "onViewSourceCopy",
    "onViewSourceClose",
    "onFindOpen",
    "onFindChange",
    "onFindNext",
    "onFindPrevious",
    "onFindClose",
    "onAddressChange",
    "onNavigate",
];

/// Host-neutral keyboard-scroll commands accepted by Venture's native page
/// surfaces. Platform adapters translate native key codes to these names; the
/// shared session owns their exact scrolling behavior.
pub const VENTURE_SCROLL_COMMAND_NAMES: [&str; 6] = [
    "line-up",
    "line-down",
    "page-up",
    "page-down",
    "document-start",
    "document-end",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserScrollCommand {
    LineUp,
    LineDown,
    PageUp,
    PageDown,
    DocumentStart,
    DocumentEnd,
}

impl BrowserScrollCommand {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "line-up" => Some(Self::LineUp),
            "line-down" => Some(Self::LineDown),
            "page-up" => Some(Self::PageUp),
            "page-down" => Some(Self::PageDown),
            "document-start" => Some(Self::DocumentStart),
            "document-end" => Some(Self::DocumentEnd),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::LineUp => "line-up",
            Self::LineDown => "line-down",
            Self::PageUp => "page-up",
            Self::PageDown => "page-down",
            Self::DocumentStart => "document-start",
            Self::DocumentEnd => "document-end",
        }
    }
}

/// Vertical document scroll state in logical content coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollState {
    offset_y: f64,
    viewport_height: f64,
    content_height: f64,
}

/// Target-neutral scroll geometry projected into native host surfaces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrowserScrollMetrics {
    pub offset_y: f64,
    pub viewport_height: f64,
    pub content_height: f64,
    pub max_offset_y: f64,
}

impl From<&ScrollState> for BrowserScrollMetrics {
    fn from(scroll: &ScrollState) -> Self {
        Self {
            offset_y: scroll.offset_y(),
            viewport_height: scroll.viewport_height(),
            content_height: scroll.content_height(),
            max_offset_y: scroll.max_offset_y(),
        }
    }
}

impl ScrollState {
    pub fn new(viewport_height: f64, content_height: f64) -> Self {
        Self {
            offset_y: 0.0,
            viewport_height: finite_non_negative(viewport_height),
            content_height: finite_non_negative(content_height),
        }
    }

    pub fn offset_y(&self) -> f64 {
        self.offset_y
    }

    pub fn viewport_height(&self) -> f64 {
        self.viewport_height
    }

    pub fn content_height(&self) -> f64 {
        self.content_height
    }

    pub fn max_offset_y(&self) -> f64 {
        (self.content_height - self.viewport_height).max(0.0)
    }

    pub fn set_offset_y(&mut self, offset_y: f64) -> f64 {
        self.offset_y = finite_non_negative(offset_y).min(self.max_offset_y());
        self.offset_y
    }

    pub fn scroll_by(&mut self, delta_y: f64) -> f64 {
        let delta_y = if delta_y.is_finite() { delta_y } else { 0.0 };
        self.set_offset_y(self.offset_y + delta_y)
    }

    /// Apply one semantic keyboard-scroll command.
    pub fn apply_command(&mut self, command: BrowserScrollCommand) -> f64 {
        match command {
            BrowserScrollCommand::LineUp => self.scroll_by(-40.0),
            BrowserScrollCommand::LineDown => self.scroll_by(40.0),
            BrowserScrollCommand::PageUp => self.scroll_by(-self.viewport_height * 0.9),
            BrowserScrollCommand::PageDown => self.scroll_by(self.viewport_height * 0.9),
            BrowserScrollCommand::DocumentStart => self.set_offset_y(0.0),
            BrowserScrollCommand::DocumentEnd => self.set_offset_y(self.max_offset_y()),
        }
    }

    /// Update page or viewport geometry and re-clamp the current offset.
    pub fn set_dimensions(&mut self, viewport_height: f64, content_height: f64) -> f64 {
        self.viewport_height = finite_non_negative(viewport_height);
        self.content_height = finite_non_negative(content_height);
        self.set_offset_y(self.offset_y)
    }

    pub fn hit_test<'a>(
        &self,
        links: &'a [LinkRegion],
        viewport_x: f64,
        viewport_y: f64,
    ) -> Option<&'a LinkRegion> {
        hit_test_link(links, viewport_x, viewport_y, self.offset_y)
    }
}

/// Build the viewport scene a paint backend should render at the current scroll.
///
/// The document instructions remain unchanged beneath a translated group. The
/// viewport-sized output surface provides the clip boundary at the backend.
pub fn scrolled_viewport_scene(scene: &PaintScene, scroll: &ScrollState) -> PaintScene {
    let mut fixed = Vec::new();
    let mut document = extract_fixed_instructions(scene.instructions.clone(), &mut fixed);
    for instruction in &mut document {
        apply_sticky_offset(instruction, scroll.offset_y);
    }
    let mut instructions = vec![PaintInstruction::Group(PaintGroup {
        base: PaintBase::default(),
        children: document,
        transform: Some([1.0, 0.0, 0.0, 1.0, 0.0, -scroll.offset_y]),
        opacity: None,
    })];
    instructions.extend(fixed);
    PaintScene {
        width: scene.width,
        height: scroll.viewport_height,
        background: scene.background.clone(),
        instructions,
        id: scene.id.clone(),
        metadata: scene.metadata.clone(),
    }
}

fn extract_fixed_instructions(
    instructions: Vec<PaintInstruction>,
    fixed: &mut Vec<PaintInstruction>,
) -> Vec<PaintInstruction> {
    let mut document = Vec::new();
    for mut instruction in instructions {
        if is_fixed_instruction(&instruction) {
            fixed.push(instruction);
            continue;
        }
        match &mut instruction {
            PaintInstruction::Group(group) => {
                group.children =
                    extract_fixed_instructions(std::mem::take(&mut group.children), fixed);
            }
            PaintInstruction::Clip(clip) => {
                clip.children =
                    extract_fixed_instructions(std::mem::take(&mut clip.children), fixed);
            }
            PaintInstruction::Layer(layer) => {
                layer.children =
                    extract_fixed_instructions(std::mem::take(&mut layer.children), fixed);
            }
            _ => {}
        }
        document.push(instruction);
    }
    document
}

fn apply_sticky_offset(instruction: &mut PaintInstruction, scroll_y: f64) {
    match instruction {
        PaintInstruction::Group(group) => {
            if let Some(metadata) = &group.base.metadata {
                if metadata
                    .get("layout.position")
                    .is_some_and(|value| value == "sticky")
                {
                    let top = metadata
                        .get("layout.sticky.top")
                        .and_then(|value| value.parse::<f64>().ok())
                        .unwrap_or(0.0);
                    let original_y = metadata
                        .get("layout.sticky.y")
                        .and_then(|value| value.parse::<f64>().ok())
                        .unwrap_or(0.0);
                    let offset = (scroll_y + top - original_y).max(0.0);
                    group.transform = Some([1.0, 0.0, 0.0, 1.0, 0.0, offset]);
                }
            }
            for child in &mut group.children {
                apply_sticky_offset(child, scroll_y);
            }
        }
        PaintInstruction::Clip(clip) => {
            for child in &mut clip.children {
                apply_sticky_offset(child, scroll_y);
            }
        }
        PaintInstruction::Layer(layer) => {
            for child in &mut layer.children {
                apply_sticky_offset(child, scroll_y);
            }
        }
        _ => {}
    }
}

fn is_fixed_instruction(instruction: &PaintInstruction) -> bool {
    let PaintInstruction::Group(group) = instruction else {
        return false;
    };
    group
        .base
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.get("layout.position"))
        .is_some_and(|position| position == "fixed")
}

/// One resource returned by a browser-owned transport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserFetchResponse {
    pub final_url: String,
    pub status: u16,
    pub media_type: Option<String>,
    pub body: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserFetchMethod {
    Get,
    Post,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserFetchRequest {
    pub method: BrowserFetchMethod,
    pub url: String,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

impl BrowserFetchRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: BrowserFetchMethod::Get,
            url: url.into(),
            content_type: None,
            body: Vec::new(),
        }
    }
}

impl BrowserFetchResponse {
    pub fn new(
        final_url: impl Into<String>,
        status: u16,
        media_type: Option<String>,
        body: Vec<u8>,
    ) -> Self {
        Self {
            final_url: final_url.into(),
            status,
            media_type,
            body,
        }
    }
}

/// Replaceable transport boundary for page and inline-image bytes.
pub trait BrowserResourceFetcher {
    fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String>;

    fn fetch_request(&self, request: &BrowserFetchRequest) -> Result<BrowserFetchResponse, String> {
        match request.method {
            BrowserFetchMethod::Get => self.fetch(&request.url),
            BrowserFetchMethod::Post => Err("browser fetcher does not support POST".to_string()),
        }
    }
}

impl<F> BrowserResourceFetcher for F
where
    F: Fn(&str) -> Result<BrowserFetchResponse, String>,
{
    fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String> {
        self(url)
    }
}

/// Concrete HTTP/1.0 transport adapter for a Venture host.
#[derive(Clone, Debug, Default)]
pub struct HttpBrowserFetcher {
    pub client: HttpClient,
}

impl HttpBrowserFetcher {
    pub fn new(client: HttpClient) -> Self {
        Self { client }
    }
}

impl BrowserResourceFetcher for HttpBrowserFetcher {
    fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String> {
        let response = self.client.get(url).map_err(|error| error.to_string())?;
        let media_type = response.head.header("Content-Type").map(ToOwned::to_owned);
        Ok(BrowserFetchResponse::new(
            response.final_url,
            response.head.status,
            media_type,
            response.body,
        ))
    }

    fn fetch_request(&self, request: &BrowserFetchRequest) -> Result<BrowserFetchResponse, String> {
        let response = match request.method {
            BrowserFetchMethod::Get => self.client.get(&request.url),
            BrowserFetchMethod::Post => self.client.post_form(&request.url, &request.body),
        }
        .map_err(|error| error.to_string())?;
        let media_type = response.head.header("Content-Type").map(ToOwned::to_owned);
        Ok(BrowserFetchResponse::new(
            response.final_url,
            response.head.status,
            media_type,
            response.body,
        ))
    }
}

/// A loaded HTML document ready for a platform paint backend.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserPage {
    pub requested_url: String,
    pub final_url: String,
    pub status: u16,
    pub source: String,
    pub document: BrowserDocument,
    pub render_tree: BrowserRenderTree,
    pub paint: HtmlPaintOutput,
    pub image_failures: Vec<HtmlImageResourceError>,
    pub image_resources: Vec<BrowserImageResource>,
    pub stylesheet_failures: Vec<BrowserStylesheetError>,
    pub stylesheet_resources: Vec<BrowserStylesheetResource>,
}

/// A keyboard/accessibility target projected from a rendered image-map area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageMapAccessibilityState {
    pub key: String,
    pub name: String,
    pub url: String,
}

/// Host-neutral accessibility projection for one visible details summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisclosureAccessibilityState {
    pub key: String,
    pub name: String,
    pub open: bool,
    pub group_name: Option<String>,
}

/// One target in the document's shared sequential-focus navigation order.
#[derive(Clone, Debug, PartialEq)]
pub struct PageFocusAccessibilityState {
    pub key: String,
    pub role: String,
    pub name: String,
    pub access_keys: Vec<String>,
    pub tab_index: i32,
    pub focused: bool,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One normalized access-key candidate in retained document order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessKeyCandidateState {
    pub access_key: String,
    pub key: String,
    pub role: String,
    pub name: String,
    pub access_order: usize,
    pub conflict: bool,
    pub focused: bool,
}

/// A deterministic diagnostic produced while normalizing access-key tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessKeyDiagnostic {
    pub code: String,
    pub access_key: String,
    pub winner: Option<String>,
    pub ignored: Option<String>,
}

/// Platform chord already recognized by a thin host event adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessKeyModifier {
    Alt,
    ControlOption,
}

/// One host-neutral access-key command delivered to shared browser policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessKeyCommand {
    pub modifier: AccessKeyModifier,
    pub character: String,
}

pub const MAX_ACCESS_KEY_TARGETS: usize = 1_024;
pub const MAX_ACCESS_KEYS_PER_TARGET: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
enum PageFocusTarget {
    Link(String),
    Control(String),
    Disclosure(String),
    Generic(String),
}

#[derive(Clone, Debug)]
struct PageFocusItem {
    target: PageFocusTarget,
    state: PageFocusAccessibilityState,
    order: usize,
    fixed: bool,
}

#[derive(Clone, Debug)]
struct AccessKeyItem {
    target: PageFocusTarget,
    key: String,
    role: String,
    name: String,
    access_keys: Vec<String>,
    access_order: usize,
    top_layer_index: Option<usize>,
}

fn normalize_access_key(value: &str) -> Option<String> {
    let value = value.trim();
    let mut characters = value.chars();
    let character = characters.next()?;
    if character.is_control() || characters.next().is_some() {
        return None;
    }
    Some(character.to_lowercase().collect())
}

/// Shared accessibility and host projection for an open dialog or popover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopLayerAccessibilityState {
    pub key: String,
    pub id: Option<String>,
    pub name: String,
    pub kind: String,
    pub mode: String,
    pub open: bool,
    pub modal: bool,
    pub light_dismiss: bool,
    pub escape_dismiss: bool,
    pub topmost: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopLayerAccessibilityAction {
    Show,
    ShowModal,
    Close,
    TogglePopover,
    ShowPopover,
    HidePopover,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopLayerDiagnostic {
    pub code: &'static str,
    pub target: Option<String>,
    pub message: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisclosureAccessibilityAction {
    Toggle,
    Open,
    Close,
}

impl BrowserPage {
    pub fn pending_image_urls(&self) -> impl Iterator<Item = &str> {
        self.image_resources.iter().filter_map(|resource| {
            matches!(resource.state, BrowserImageResourceState::Pending)
                .then_some(resource.url.as_str())
        })
    }
}

/// Retained state for one deduplicated inline image, in DOM paint order.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserImageResource {
    pub url: String,
    pub state: BrowserImageResourceState,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserImageResourceState {
    Pending,
    Ready(PixelContainer),
    Failed(HtmlImageResourceError),
}

/// Retained author stylesheet in parser-defined document order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserStylesheetResource {
    pub url: Option<String>,
    pub base_url: String,
    pub media: Option<String>,
    pub render_blocking: bool,
    pub imported_by: Option<usize>,
    pub imports: Vec<usize>,
    pub state: BrowserStylesheetResourceState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserStylesheetResourceState {
    Ready(String),
    Pending,
    Failed(BrowserStylesheetError),
    Inactive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserStylesheetError {
    Fetch {
        url: String,
        message: String,
    },
    HttpStatus {
        url: String,
        status: u16,
    },
    UnsupportedMediaType {
        url: String,
        media_type: String,
    },
    Parse {
        url: Option<String>,
        message: String,
    },
    ImportCycle {
        url: String,
    },
}

impl fmt::Display for BrowserStylesheetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch { url, message } => {
                write!(formatter, "failed to fetch stylesheet {url}: {message}")
            }
            Self::HttpStatus { url, status } => {
                write!(formatter, "stylesheet {url} returned HTTP {status}")
            }
            Self::UnsupportedMediaType { url, media_type } => {
                write!(
                    formatter,
                    "stylesheet {url} used unsupported media type {media_type}"
                )
            }
            Self::Parse { url, message } => match url {
                Some(url) => write!(formatter, "failed to parse stylesheet {url}: {message}"),
                None => write!(formatter, "failed to parse inline stylesheet: {message}"),
            },
            Self::ImportCycle { url } => {
                write!(formatter, "stylesheet import cycle stopped at {url}")
            }
        }
    }
}

impl std::error::Error for BrowserStylesheetError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserSubresourceKind {
    Stylesheet,
    Image,
}

/// One scheduler request belonging to a particular committed navigation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserSubresourceRequest {
    pub navigation_id: u64,
    pub kind: BrowserSubresourceKind,
    pub ordinal: usize,
    pub url: String,
}

/// Host-delivered result for an earlier subresource request.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserSubresourceCompletion {
    pub request: BrowserSubresourceRequest,
    pub result: Result<BrowserSubresourcePayload, BrowserSubresourceError>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserSubresourcePayload {
    Stylesheet(String),
    Image(PixelContainer),
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserSubresourceError {
    Stylesheet(BrowserStylesheetError),
    Image(HtmlImageResourceError),
}

impl BrowserSubresourceRequest {
    /// Execute fetch and decode work on the host scheduler, before delivery.
    pub fn resolve<F>(&self, fetcher: &F) -> BrowserSubresourceCompletion
    where
        F: BrowserResourceFetcher,
    {
        BrowserSubresourceCompletion {
            request: self.clone(),
            result: match self.kind {
                BrowserSubresourceKind::Stylesheet => fetch_browser_stylesheet(&self.url, fetcher)
                    .map(BrowserSubresourcePayload::Stylesheet)
                    .map_err(BrowserSubresourceError::Stylesheet),
                BrowserSubresourceKind::Image => fetch_and_decode_browser_image(&self.url, fetcher)
                    .map(BrowserSubresourcePayload::Image)
                    .map_err(BrowserSubresourceError::Image),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserSubresourceDisposition {
    Applied,
    IgnoredDuplicate,
    IgnoredStaleNavigation,
}

/// Incremental repaint decision returned after a host completion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserSubresourceUpdate {
    pub disposition: BrowserSubresourceDisposition,
    pub repaint_required: bool,
    pub pending_count: usize,
    /// Newly discovered effects, such as a validated stylesheet's imports.
    pub requests: Vec<BrowserSubresourceRequest>,
}

/// Effects produced when a navigation commits its document before images.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserNavigationUpdate {
    pub viewport_changed: bool,
    pub requests: Vec<BrowserSubresourceRequest>,
    pub cancelled: Vec<BrowserSubresourceRequest>,
}

/// Result of resolving one URL fragment against the retained shared layout.
#[derive(Clone, Debug, PartialEq)]
pub struct FragmentNavigationState {
    pub url: String,
    pub fragment: Option<String>,
    pub target_found: bool,
    pub scroll_offset_y: f64,
}

/// Diagnostic projection of the latest Back/Forward state restoration.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserHistoryRestorationState {
    pub entry_id: NavigationEntryId,
    pub restored_form_state: bool,
    pub restored_editing_state: bool,
    pub restored_scroll: bool,
    pub scroll_offset_y: f64,
}

#[derive(Clone, Debug, PartialEq)]
struct BrowserHistoryEntryState {
    title: String,
    controls: ControlStateSnapshot,
    contenteditables: ContentEditableSnapshot,
    scroll_offset_y: f64,
}

/// Reusable host scheduling seam for navigation-owned subresource work.
///
/// Implementations may use threads, an async runtime, browser fetch, or a
/// deterministic test queue. Core always delivers cancellations before new
/// requests, and completion generation checks remain the final safety net.
pub trait BrowserSubresourceScheduler {
    fn cancel(&mut self, request: &BrowserSubresourceRequest);
    fn request(&mut self, request: BrowserSubresourceRequest);
}

impl BrowserNavigationUpdate {
    pub fn dispatch_to(&self, scheduler: &mut dyn BrowserSubresourceScheduler) {
        for request in &self.cancelled {
            scheduler.cancel(request);
        }
        for request in &self.requests {
            scheduler.request(request.clone());
        }
    }
}

/// A synthetic browser document that a host presents outside the primary
/// navigation session.
///
/// The core owns the document bytes and escaping policy. Platform shells only
/// decide how to present the requested auxiliary window, so no toolkit needs
/// to parse or reconstruct source text independently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserAuxiliaryDocument {
    pub kind: BrowserAuxiliaryDocumentKind,
    pub address: String,
    pub title: String,
    pub html: String,
}

/// Exact retained response text projected into Venture's shared source panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserSourceSnapshot {
    pub address: String,
    pub title: String,
    pub source: String,
}

impl BrowserSourceSnapshot {
    pub fn view_source(page: &BrowserPage) -> Self {
        Self {
            address: page.final_url.clone(),
            title: format!("Source: {}", page.final_url),
            source: page.source.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserAuxiliaryDocumentKind {
    ViewSource,
}

impl BrowserAuxiliaryDocumentKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::ViewSource => "view-source",
        }
    }
}

impl BrowserAuxiliaryDocument {
    /// Build a preformatted source document from an already-loaded page.
    ///
    /// This is deliberately pure: it never invokes the resource fetcher and
    /// therefore reflects the exact response text used by the current page.
    pub fn view_source(page: &BrowserPage) -> Self {
        Self::from_source_snapshot(&BrowserSourceSnapshot::view_source(page))
    }

    fn from_source_snapshot(snapshot: &BrowserSourceSnapshot) -> Self {
        let html = format!(
            "<!doctype html><html><head><title>{}</title></head><body><pre>{}</pre></body></html>",
            escape_html_text(&snapshot.title),
            escape_html_text(&snapshot.source),
        );
        Self {
            kind: BrowserAuxiliaryDocumentKind::ViewSource,
            address: format!("view-source:{}", snapshot.address),
            title: snapshot.title.clone(),
            html,
        }
    }
}

/// An operation the platform shell owns after shared browser state reduction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserHostEffect {
    OpenAuxiliaryDocument(BrowserAuxiliaryDocument),
    OpenBrowsingContext(BrowserBrowsingContextRequest),
    Download(BrowserDownloadRequest),
    Print(BrowserPrintRequest),
    Share(BrowserShareRequest),
    PageInfo(BrowserPageInfoRequest),
    WriteClipboard(String),
    CancelSubresources(Vec<BrowserSubresourceRequest>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserBrowsingContextTarget {
    Self_,
    Blank,
    Parent,
    Top,
    Named(String),
}

impl BrowserBrowsingContextTarget {
    pub fn from_effective_target(target: Option<&str>) -> Self {
        let target = target.unwrap_or_default().trim();
        match target.to_ascii_lowercase().as_str() {
            "" | "_self" => Self::Self_,
            "_blank" => Self::Blank,
            "_parent" => Self::Parent,
            "_top" => Self::Top,
            _ => Self::Named(target.to_string()),
        }
    }

    pub const fn routes_current_context(&self) -> bool {
        matches!(self, Self::Self_ | Self::Parent | Self::Top)
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Self_ => "_self",
            Self::Blank => "_blank",
            Self::Parent => "_parent",
            Self::Top => "_top",
            Self::Named(name) => name,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserBrowsingContextRequest {
    pub target: BrowserBrowsingContextTarget,
    pub request: BrowserFetchRequest,
    pub noopener: bool,
    pub noreferrer: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserDownloadRequest {
    pub request: BrowserFetchRequest,
    pub suggested_filename: Option<String>,
}

/// Stable page identity handed to the platform's print presenter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserPrintRequest {
    pub address: String,
    pub title: String,
}

/// Stable page identity handed to the platform's share presenter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserShareRequest {
    pub address: String,
    pub title: String,
}

/// Retained page identity and diagnostics handed to a platform presenter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserPageInfoRequest {
    pub requested_address: String,
    pub address: String,
    pub title: String,
    pub status: u16,
    pub image_resource_count: usize,
    pub image_failure_count: usize,
    pub stylesheet_resource_count: usize,
    pub stylesheet_failure_count: usize,
}

enum BrowserLinkActivation {
    Navigate(String),
    HostEffect(BrowserHostEffect),
}

fn plan_link_activation(link: LinkRegion) -> BrowserLinkActivation {
    if let Some(suggested_filename) = link.download {
        return BrowserLinkActivation::HostEffect(BrowserHostEffect::Download(
            BrowserDownloadRequest {
                request: BrowserFetchRequest::get(link.url),
                suggested_filename: (!suggested_filename.is_empty()).then_some(suggested_filename),
            },
        ));
    }
    let target = BrowserBrowsingContextTarget::from_effective_target(
        link.effective_target.as_deref().or(link.target.as_deref()),
    );
    if target.routes_current_context() {
        BrowserLinkActivation::Navigate(link.url)
    } else {
        BrowserLinkActivation::HostEffect(BrowserHostEffect::OpenBrowsingContext(
            BrowserBrowsingContextRequest {
                noopener: link.rel_noopener
                    || link.rel_noreferrer
                    || (target == BrowserBrowsingContextTarget::Blank && !link.rel_opener),
                noreferrer: link.rel_noreferrer,
                target,
                request: BrowserFetchRequest::get(link.url),
            },
        ))
    }
}

/// Complete result of dispatching one shared chrome event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserHostEventOutcome {
    pub changed: bool,
    pub page_reflow_required: bool,
    pub effect: Option<BrowserHostEffect>,
}

impl BrowserHostEventOutcome {
    pub const fn changed(changed: bool) -> Self {
        Self {
            changed,
            page_reflow_required: false,
            effect: None,
        }
    }

    pub const fn page_reflow(changed: bool) -> Self {
        Self {
            changed,
            page_reflow_required: changed,
            effect: None,
        }
    }

    pub fn effect(effect: BrowserHostEffect) -> Self {
        Self {
            changed: false,
            page_reflow_required: false,
            effect: Some(effect),
        }
    }

    pub fn changed_effect(effect: BrowserHostEffect) -> Self {
        Self {
            changed: true,
            page_reflow_required: false,
            effect: Some(effect),
        }
    }

    pub fn page_reflow_effect(effect: BrowserHostEffect) -> Self {
        Self {
            changed: true,
            page_reflow_required: true,
            effect: Some(effect),
        }
    }
}

/// The current loaded page and its viewport interaction state.
///
/// This is the value a native content-area host keeps between input and paint
/// events. Replacing the page preserves viewport height while resetting scroll
/// to the top of the new document.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserViewport {
    page: BrowserPage,
    scroll: ScrollState,
}

impl BrowserViewport {
    pub fn new(page: BrowserPage, viewport_height: f64) -> Self {
        let scroll = ScrollState::new(viewport_height, page.paint.scene.height);
        Self { page, scroll }
    }

    pub fn page(&self) -> &BrowserPage {
        &self.page
    }

    pub fn scroll_state(&self) -> &ScrollState {
        &self.scroll
    }

    pub fn set_scroll_offset_y(&mut self, offset_y: f64) -> f64 {
        self.scroll.set_offset_y(offset_y)
    }

    pub fn scroll_by(&mut self, delta_y: f64) -> f64 {
        self.scroll.scroll_by(delta_y)
    }

    pub fn scroll_command(&mut self, command: BrowserScrollCommand) -> f64 {
        self.scroll.apply_command(command)
    }

    pub fn resize(&mut self, viewport_height: f64) -> f64 {
        self.scroll
            .set_dimensions(viewport_height, self.page.paint.scene.height)
    }

    pub fn replace_page(&mut self, page: BrowserPage) {
        self.scroll = ScrollState::new(self.scroll.viewport_height, page.paint.scene.height);
        self.page = page;
    }

    fn navigate_to_fragment(
        &mut self,
        url: String,
        fragment: Option<String>,
    ) -> FragmentNavigationState {
        self.page.requested_url = url.clone();
        self.page.final_url = url.clone();
        let decoded = fragment
            .as_deref()
            .and_then(|value| percent_decode(value).ok())
            .or_else(|| fragment.clone());
        let target = decoded.as_deref().filter(|value| !value.is_empty());
        let target_offset =
            target.and_then(|target| navigation_target_offset(&self.page.paint.positioned, target));
        let target_found = target.is_none() || target_offset.is_some();
        let scroll_offset_y = match (target, target_offset) {
            (None, _) => self.scroll.set_offset_y(0.0),
            (Some(_), Some(offset)) => self.scroll.set_offset_y(offset),
            (Some(_), None) => self.scroll.offset_y(),
        };
        FragmentNavigationState {
            url,
            fragment: decoded,
            target_found,
            scroll_offset_y,
        }
    }

    /// Replace the current page after viewport reflow while preserving the
    /// current logical scroll position, clamped to the new document geometry.
    pub fn reflow_page(&mut self, page: BrowserPage, viewport_height: f64) -> f64 {
        self.page = page;
        self.scroll
            .set_dimensions(viewport_height, self.page.paint.scene.height)
    }

    pub fn hit_test_link(&self, viewport_x: f64, viewport_y: f64) -> Option<&LinkRegion> {
        self.scroll
            .hit_test(&self.page.paint.links, viewport_x, viewport_y)
    }

    pub fn hit_test_control(&self, viewport_x: f64, viewport_y: f64) -> Option<&ControlRegion> {
        hit_test_control(
            &self.page.paint.controls,
            viewport_x,
            viewport_y,
            self.scroll.offset_y(),
        )
    }

    pub fn hit_test_disclosure(
        &self,
        viewport_x: f64,
        viewport_y: f64,
    ) -> Option<&DisclosureRegion> {
        hit_test_disclosure(
            &self.page.paint.disclosures,
            viewport_x,
            viewport_y,
            self.scroll.offset_y(),
        )
    }

    pub fn hit_test_top_layer(&self, viewport_x: f64, viewport_y: f64) -> Option<&TopLayerRegion> {
        hit_test_top_layer(
            &self.page.paint.top_layers,
            viewport_x,
            viewport_y,
            self.scroll.offset_y(),
        )
    }

    fn control_local_point(
        &self,
        viewport_x: f64,
        viewport_y: f64,
    ) -> Option<(ControlRegion, f64, f64)> {
        let region = self.hit_test_control(viewport_x, viewport_y)?.clone();
        let content_y = if region.fixed {
            viewport_y
        } else {
            viewport_y + self.scroll.offset_y()
        };
        Some((region.clone(), viewport_x - region.x, content_y - region.y))
    }

    fn focus_local_point(
        &self,
        viewport_x: f64,
        viewport_y: f64,
    ) -> Option<(html_to_paint::FocusRegion, f64, f64)> {
        self.page
            .paint
            .focus_regions
            .iter()
            .rev()
            .find_map(|region| {
                let content_y = if region.fixed {
                    viewport_y
                } else {
                    viewport_y + self.scroll.offset_y()
                };
                region
                    .contains(viewport_x, content_y)
                    .then(|| (region.clone(), viewport_x - region.x, content_y - region.y))
            })
    }

    pub fn viewport_scene(&self) -> PaintScene {
        scrolled_viewport_scene(&self.page.paint.scene, &self.scroll)
    }

    pub fn into_page(self) -> BrowserPage {
        self.page
    }
}

/// A browser navigation command emitted by native controls or content input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserNavigation {
    Navigate(String),
    Back,
    Forward,
    HistoryEntry(NavigationEntryId),
    Home,
    Reload,
}

/// A host-neutral command emitted by Venture's shared browser chrome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserChromeAction {
    Navigate(BrowserNavigation),
    StopLoading,
    ToggleCurrentBookmark,
    OpenBookmarkCatalog,
    BrowseBookmarkCatalog,
    CloseBookmarkCatalog,
    OpenHistoryCatalog,
    BrowseHistoryCatalog,
    CloseHistoryCatalog,
    CopyPageAddress,
    OpenPageInNewWindow,
    SavePage,
    PrintPage,
    SharePage,
    PageInfo,
    ClosePageInfo,
    ZoomOut,
    ZoomReset,
    ZoomIn,
    ViewSource,
    CopyViewSource,
    CloseViewSource,
    OpenFind,
    FindQuery(String),
    FindNext,
    FindPrevious,
    CloseFind,
}

/// An event emitted by the shared Mosaic `VentureChrome` component.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserChromeEvent {
    Back,
    Forward,
    Home,
    Reload,
    Stop,
    ToggleBookmark,
    BookmarksOpen,
    BookmarksPrevious,
    BookmarksNext,
    BookmarksNavigate,
    BookmarksClose,
    HistoryOpen,
    HistoryPrevious,
    HistoryNext,
    HistoryNavigate,
    HistoryClose,
    CopyAddress,
    OpenPageInNewWindow,
    SavePage,
    PrintPage,
    SharePage,
    PageInfo,
    PageInfoClose,
    ZoomOut,
    ZoomReset,
    ZoomIn,
    ViewSource,
    ViewSourceCopy,
    ViewSourceClose,
    FindOpen,
    FindChange(String),
    FindNext,
    FindPrevious,
    FindClose,
    AddressChange(String),
    Navigate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserBridgeEventError {
    MissingValue,
    UnknownEvent,
}

impl BrowserChromeEvent {
    pub const fn mosaic_name(&self) -> &'static str {
        match self {
            Self::Back => "onBack",
            Self::Forward => "onForward",
            Self::Home => "onHome",
            Self::Reload => "onReload",
            Self::Stop => "onStop",
            Self::ToggleBookmark => "onToggleBookmark",
            Self::BookmarksOpen => "onBookmarksOpen",
            Self::BookmarksPrevious => "onBookmarksPrevious",
            Self::BookmarksNext => "onBookmarksNext",
            Self::BookmarksNavigate => "onBookmarksNavigate",
            Self::BookmarksClose => "onBookmarksClose",
            Self::HistoryOpen => "onHistoryOpen",
            Self::HistoryPrevious => "onHistoryPrevious",
            Self::HistoryNext => "onHistoryNext",
            Self::HistoryNavigate => "onHistoryNavigate",
            Self::HistoryClose => "onHistoryClose",
            Self::CopyAddress => "onCopyAddress",
            Self::OpenPageInNewWindow => "onOpenPageInNewWindow",
            Self::SavePage => "onSavePage",
            Self::PrintPage => "onPrintPage",
            Self::SharePage => "onSharePage",
            Self::PageInfo => "onPageInfo",
            Self::PageInfoClose => "onPageInfoClose",
            Self::ZoomOut => "onZoomOut",
            Self::ZoomReset => "onZoomReset",
            Self::ZoomIn => "onZoomIn",
            Self::ViewSource => "onViewSource",
            Self::ViewSourceCopy => "onViewSourceCopy",
            Self::ViewSourceClose => "onViewSourceClose",
            Self::FindOpen => "onFindOpen",
            Self::FindChange(_) => "onFindChange",
            Self::FindNext => "onFindNext",
            Self::FindPrevious => "onFindPrevious",
            Self::FindClose => "onFindClose",
            Self::AddressChange(_) => "onAddressChange",
            Self::Navigate => "onNavigate",
        }
    }

    /// Decode one generated-host event without letting platform bridges own
    /// the shared Mosaic event vocabulary or value requirements.
    pub fn from_mosaic_event(
        name: &str,
        value: Option<&str>,
    ) -> Result<Self, BrowserBridgeEventError> {
        Ok(match name {
            "onBack" => Self::Back,
            "onForward" => Self::Forward,
            "onHome" => Self::Home,
            "onReload" => Self::Reload,
            "onStop" => Self::Stop,
            "onToggleBookmark" => Self::ToggleBookmark,
            "onBookmarksOpen" => Self::BookmarksOpen,
            "onBookmarksPrevious" => Self::BookmarksPrevious,
            "onBookmarksNext" => Self::BookmarksNext,
            "onBookmarksNavigate" => Self::BookmarksNavigate,
            "onBookmarksClose" => Self::BookmarksClose,
            "onHistoryOpen" => Self::HistoryOpen,
            "onHistoryPrevious" => Self::HistoryPrevious,
            "onHistoryNext" => Self::HistoryNext,
            "onHistoryNavigate" => Self::HistoryNavigate,
            "onHistoryClose" => Self::HistoryClose,
            "onCopyAddress" => Self::CopyAddress,
            "onOpenPageInNewWindow" => Self::OpenPageInNewWindow,
            "onSavePage" => Self::SavePage,
            "onPrintPage" => Self::PrintPage,
            "onSharePage" => Self::SharePage,
            "onPageInfo" => Self::PageInfo,
            "onPageInfoClose" => Self::PageInfoClose,
            "onZoomOut" => Self::ZoomOut,
            "onZoomReset" => Self::ZoomReset,
            "onZoomIn" => Self::ZoomIn,
            "onViewSource" => Self::ViewSource,
            "onViewSourceCopy" => Self::ViewSourceCopy,
            "onViewSourceClose" => Self::ViewSourceClose,
            "onFindOpen" => Self::FindOpen,
            "onFindChange" => Self::FindChange(
                value
                    .ok_or(BrowserBridgeEventError::MissingValue)?
                    .to_string(),
            ),
            "onFindNext" => Self::FindNext,
            "onFindPrevious" => Self::FindPrevious,
            "onFindClose" => Self::FindClose,
            "onAddressChange" => Self::AddressChange(
                value
                    .ok_or(BrowserBridgeEventError::MissingValue)?
                    .to_string(),
            ),
            "onNavigate" => Self::Navigate,
            _ => return Err(BrowserBridgeEventError::UnknownEvent),
        })
    }
}

/// Values projected into the shared Mosaic `VentureChrome` slots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserChromeProps {
    pub address: String,
    pub page_title: String,
    pub status_text: String,
    pub back_disabled: bool,
    pub forward_disabled: bool,
    pub stop_disabled: bool,
    pub bookmark_label: String,
    pub bookmark_disabled: bool,
    pub bookmarks_label: String,
    pub bookmarks_disabled: bool,
    pub bookmarks_open: bool,
    pub bookmarks_position: String,
    pub bookmarks_title: String,
    pub bookmarks_address: String,
    pub bookmarks_previous_disabled: bool,
    pub bookmarks_next_disabled: bool,
    pub bookmarks_navigate_disabled: bool,
    pub history_label: String,
    pub history_disabled: bool,
    pub history_open: bool,
    pub history_position: String,
    pub history_title: String,
    pub history_address: String,
    pub history_previous_disabled: bool,
    pub history_next_disabled: bool,
    pub history_navigate_disabled: bool,
    pub copy_address_disabled: bool,
    pub open_page_disabled: bool,
    pub save_page_disabled: bool,
    pub print_page_disabled: bool,
    pub share_page_disabled: bool,
    pub page_info_disabled: bool,
    pub page_info_open: bool,
    pub page_info_title: String,
    pub page_info_address: String,
    pub page_info_requested_address: String,
    pub page_info_status: String,
    pub page_info_resources: String,
    pub zoom_label: String,
    pub zoom_out_disabled: bool,
    pub zoom_reset_disabled: bool,
    pub zoom_in_disabled: bool,
    pub view_source_disabled: bool,
    pub view_source_open: bool,
    pub view_source_title: String,
    pub view_source_address: String,
    pub view_source_content: String,
    pub find_open: bool,
    pub find_query: String,
    pub find_result_label: String,
    pub find_disabled: bool,
    pub navigation_disabled: bool,
}

impl BrowserHostEffect {
    /// Serialize the stable effect envelope consumed by every native host.
    pub fn to_bridge_json(&self) -> String {
        match self {
            Self::OpenAuxiliaryDocument(document) => format!(
                "{{\"type\":\"open-auxiliary-document\",\"document\":{{\"kind\":{},\"address\":{},\"title\":{},\"html\":{}}}}}",
                bridge_json_string(document.kind.name()),
                bridge_json_string(&document.address),
                bridge_json_string(&document.title),
                bridge_json_string(&document.html),
            ),
            Self::OpenBrowsingContext(context) => format!(
                "{{\"type\":\"open-browsing-context\",\"target\":{},\"request\":{{\"url\":{},\"method\":{},\"contentType\":{},\"body\":{}}},\"noopener\":{},\"noreferrer\":{}}}",
                bridge_json_string(context.target.name()),
                bridge_json_string(&context.request.url),
                bridge_json_string(match context.request.method {
                    BrowserFetchMethod::Get => "GET",
                    BrowserFetchMethod::Post => "POST",
                }),
                context
                    .request
                    .content_type
                    .as_deref()
                    .map(bridge_json_string)
                    .unwrap_or_else(|| "null".into()),
                bridge_json_bytes(&context.request.body),
                context.noopener,
                context.noreferrer,
            ),
            Self::Download(download) => format!(
                "{{\"type\":\"download\",\"request\":{{\"url\":{},\"method\":\"GET\",\"contentType\":null,\"body\":[]}},\"suggestedFilename\":{}}}",
                bridge_json_string(&download.request.url),
                download
                    .suggested_filename
                    .as_deref()
                    .map(bridge_json_string)
                    .unwrap_or_else(|| "null".into()),
            ),
            Self::Print(request) => format!(
                "{{\"type\":\"print\",\"address\":{},\"title\":{}}}",
                bridge_json_string(&request.address),
                bridge_json_string(&request.title),
            ),
            Self::Share(request) => format!(
                "{{\"type\":\"share\",\"address\":{},\"title\":{}}}",
                bridge_json_string(&request.address),
                bridge_json_string(&request.title),
            ),
            Self::PageInfo(request) => format!(
                "{{\"type\":\"page-info\",\"requestedAddress\":{},\"address\":{},\"title\":{},\"status\":{},\"imageResourceCount\":{},\"imageFailureCount\":{},\"stylesheetResourceCount\":{},\"stylesheetFailureCount\":{}}}",
                bridge_json_string(&request.requested_address),
                bridge_json_string(&request.address),
                bridge_json_string(&request.title),
                request.status,
                request.image_resource_count,
                request.image_failure_count,
                request.stylesheet_resource_count,
                request.stylesheet_failure_count,
            ),
            Self::WriteClipboard(text) => format!(
                "{{\"type\":\"write-clipboard\",\"text\":{}}}",
                bridge_json_string(text),
            ),
            Self::CancelSubresources(requests) => format!(
                "{{\"type\":\"cancel-subresources\",\"requests\":[{}]}}",
                requests
                    .iter()
                    .map(|request| format!(
                        "{{\"navigationId\":{},\"kind\":{},\"ordinal\":{},\"url\":{}}}",
                        request.navigation_id,
                        bridge_json_string(match request.kind {
                            BrowserSubresourceKind::Stylesheet => "stylesheet",
                            BrowserSubresourceKind::Image => "image",
                        }),
                        request.ordinal,
                        bridge_json_string(&request.url),
                    ))
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        }
    }
}

impl BrowserChromeProps {
    /// Serialize all shared chrome slots using their authored MIL names.
    pub fn to_bridge_json(&self) -> String {
        format!(
            "{{\"address\":{},\"page-title\":{},\"status-text\":{},\"back-disabled\":{},\"forward-disabled\":{},\"stop-disabled\":{},\"bookmark-label\":{},\"bookmark-disabled\":{},\"bookmarks-label\":{},\"bookmarks-disabled\":{},\"bookmarks-open\":{},\"bookmarks-position\":{},\"bookmarks-title\":{},\"bookmarks-address\":{},\"bookmarks-previous-disabled\":{},\"bookmarks-next-disabled\":{},\"bookmarks-navigate-disabled\":{},\"history-label\":{},\"history-disabled\":{},\"history-open\":{},\"history-position\":{},\"history-title\":{},\"history-address\":{},\"history-previous-disabled\":{},\"history-next-disabled\":{},\"history-navigate-disabled\":{},\"copy-address-disabled\":{},\"open-page-disabled\":{},\"save-page-disabled\":{},\"print-page-disabled\":{},\"share-page-disabled\":{},\"page-info-disabled\":{},\"page-info-open\":{},\"page-info-title\":{},\"page-info-address\":{},\"page-info-requested-address\":{},\"page-info-status\":{},\"page-info-resources\":{},\"zoom-label\":{},\"zoom-out-disabled\":{},\"zoom-reset-disabled\":{},\"zoom-in-disabled\":{},\"view-source-disabled\":{},\"view-source-open\":{},\"view-source-title\":{},\"view-source-address\":{},\"view-source-content\":{},\"find-open\":{},\"find-query\":{},\"find-result-label\":{},\"find-disabled\":{},\"navigation-disabled\":{}}}",
            bridge_json_string(&self.address),
            bridge_json_string(&self.page_title),
            bridge_json_string(&self.status_text),
            self.back_disabled,
            self.forward_disabled,
            self.stop_disabled,
            bridge_json_string(&self.bookmark_label),
            self.bookmark_disabled,
            bridge_json_string(&self.bookmarks_label),
            self.bookmarks_disabled,
            self.bookmarks_open,
            bridge_json_string(&self.bookmarks_position),
            bridge_json_string(&self.bookmarks_title),
            bridge_json_string(&self.bookmarks_address),
            self.bookmarks_previous_disabled,
            self.bookmarks_next_disabled,
            self.bookmarks_navigate_disabled,
            bridge_json_string(&self.history_label),
            self.history_disabled,
            self.history_open,
            bridge_json_string(&self.history_position),
            bridge_json_string(&self.history_title),
            bridge_json_string(&self.history_address),
            self.history_previous_disabled,
            self.history_next_disabled,
            self.history_navigate_disabled,
            self.copy_address_disabled,
            self.open_page_disabled,
            self.save_page_disabled,
            self.print_page_disabled,
            self.share_page_disabled,
            self.page_info_disabled,
            self.page_info_open,
            bridge_json_string(&self.page_info_title),
            bridge_json_string(&self.page_info_address),
            bridge_json_string(&self.page_info_requested_address),
            bridge_json_string(&self.page_info_status),
            bridge_json_string(&self.page_info_resources),
            bridge_json_string(&self.zoom_label),
            self.zoom_out_disabled,
            self.zoom_reset_disabled,
            self.zoom_in_disabled,
            self.view_source_disabled,
            self.view_source_open,
            bridge_json_string(&self.view_source_title),
            bridge_json_string(&self.view_source_address),
            bridge_json_string(&self.view_source_content),
            self.find_open,
            bridge_json_string(&self.find_query),
            bridge_json_string(&self.find_result_label),
            self.find_disabled,
            self.navigation_disabled,
        )
    }
}

/// Encode the complete response returned by every native Mosaic bridge.
pub fn browser_bridge_response_json(
    props: &BrowserChromeProps,
    effect: Option<&BrowserHostEffect>,
    error: Option<&str>,
) -> String {
    let effect = effect
        .map(|effect| format!(",\"effect\":{}", effect.to_bridge_json()))
        .unwrap_or_default();
    let error = error
        .map(|message| format!(",\"error\":{}", bridge_json_string(message)))
        .unwrap_or_default();
    format!("{{\"props\":{}{effect}{error}}}", props.to_bridge_json())
}

fn bridge_json_bytes(bytes: &[u8]) -> String {
    format!(
        "[{}]",
        bytes
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn bridge_json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Host-neutral reducer for Venture's Mosaic-authored browser chrome.
///
/// Address edits remain a draft until the host successfully executes the
/// returned navigation command and calls [`Self::synchronize`]. This keeps a
/// failed load from replacing the user's input or the session's current URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserChromeController {
    address_draft: String,
    bookmark_catalog_open: bool,
    bookmark_selection: usize,
    history_catalog_open: bool,
    history_selection: usize,
    page_info: Option<BrowserPageInfoRequest>,
    source_view: Option<BrowserSourceSnapshot>,
}

impl BrowserChromeController {
    pub fn new(session: &BrowserSession) -> Self {
        Self {
            address_draft: session
                .history()
                .current_url()
                .unwrap_or_else(|| session.history().home_url())
                .to_string(),
            bookmark_catalog_open: false,
            bookmark_selection: 0,
            history_catalog_open: false,
            history_selection: 0,
            page_info: None,
            source_view: None,
        }
    }

    pub fn address_draft(&self) -> &str {
        &self.address_draft
    }

    pub fn page_info(&self) -> Option<&BrowserPageInfoRequest> {
        self.page_info.as_ref()
    }

    pub fn bookmark_catalog_open(&self) -> bool {
        self.bookmark_catalog_open
    }

    pub fn history_catalog_open(&self) -> bool {
        self.history_catalog_open
    }

    fn selected_bookmark<'a>(&self, session: &'a BrowserSession) -> Option<&'a Bookmark> {
        session.bookmarks().entries().get(self.bookmark_selection)
    }

    fn open_bookmark_catalog(&mut self, session: &BrowserSession) {
        let entries = session.bookmarks().entries();
        self.bookmark_selection = session
            .history()
            .current_url()
            .and_then(|current| BookmarkUrl::parse(current).ok())
            .and_then(|current| {
                entries
                    .iter()
                    .position(|bookmark| bookmark.url() == &current)
            })
            .unwrap_or(0);
        self.bookmark_catalog_open = !entries.is_empty();
        self.history_catalog_open = false;
        self.page_info = None;
        self.source_view = None;
    }

    fn selected_history_entry<'a>(
        &self,
        session: &'a BrowserSession,
    ) -> Option<(NavigationEntryId, &'a str)> {
        session
            .history()
            .entries()
            .get(self.history_selection)
            .copied()
    }

    fn open_history_catalog(&mut self, session: &BrowserSession) {
        self.history_selection = session.history().current_index().unwrap_or(0);
        self.history_catalog_open = session.history().current_url().is_some();
        self.bookmark_catalog_open = false;
        self.page_info = None;
        self.source_view = None;
    }

    fn reconcile_bookmarks(&mut self, session: &BrowserSession) {
        let len = session.bookmarks().entries().len();
        if len == 0 {
            self.bookmark_catalog_open = false;
            self.bookmark_selection = 0;
        } else {
            self.bookmark_selection = self.bookmark_selection.min(len - 1);
        }
    }

    pub fn show_page_info(&mut self, page_info: BrowserPageInfoRequest) {
        self.bookmark_catalog_open = false;
        self.history_catalog_open = false;
        self.page_info = Some(page_info);
        self.source_view = None;
    }

    pub fn source_view(&self) -> Option<&BrowserSourceSnapshot> {
        self.source_view.as_ref()
    }

    pub fn show_source_view(&mut self, source_view: BrowserSourceSnapshot) {
        self.bookmark_catalog_open = false;
        self.history_catalog_open = false;
        self.source_view = Some(source_view);
        self.page_info = None;
    }

    /// Synchronize the address slot after a successful page load or redirect.
    pub fn synchronize(&mut self, session: &BrowserSession) {
        if let Some(current_url) = session.history().current_url() {
            self.address_draft = current_url.to_string();
        }
        self.history_selection = session.history().current_index().unwrap_or(0);
        self.bookmark_catalog_open = false;
        self.history_catalog_open = false;
        self.page_info = None;
        self.source_view = None;
    }

    /// Reduce a Mosaic event to a Venture navigation command when appropriate.
    pub fn handle_event(
        &mut self,
        event: BrowserChromeEvent,
        session: &BrowserSession,
        navigation_disabled: bool,
    ) -> Option<BrowserChromeAction> {
        if event == BrowserChromeEvent::PageInfoClose {
            let changed = self.page_info.take().is_some();
            return changed.then_some(BrowserChromeAction::ClosePageInfo);
        }
        if event == BrowserChromeEvent::ViewSourceClose {
            let changed = self.source_view.take().is_some();
            return changed.then_some(BrowserChromeAction::CloseViewSource);
        }
        if event == BrowserChromeEvent::ViewSourceCopy {
            return self
                .source_view
                .is_some()
                .then_some(BrowserChromeAction::CopyViewSource);
        }
        if event == BrowserChromeEvent::BookmarksClose {
            let changed = self.bookmark_catalog_open;
            self.bookmark_catalog_open = false;
            return changed.then_some(BrowserChromeAction::CloseBookmarkCatalog);
        }
        if event == BrowserChromeEvent::HistoryClose {
            let changed = self.history_catalog_open;
            self.history_catalog_open = false;
            return changed.then_some(BrowserChromeAction::CloseHistoryCatalog);
        }
        if event == BrowserChromeEvent::Stop {
            return (!session.pending_subresource_requests().is_empty())
                .then_some(BrowserChromeAction::StopLoading);
        }
        if navigation_disabled {
            return None;
        }

        match event {
            BrowserChromeEvent::AddressChange(value) => {
                self.address_draft = value;
                None
            }
            BrowserChromeEvent::Navigate => {
                let address = self.address_draft.trim();
                (!address.is_empty()).then(|| {
                    BrowserChromeAction::Navigate(BrowserNavigation::Navigate(address.to_string()))
                })
            }
            BrowserChromeEvent::Back if session.history().can_go_back() => {
                Some(BrowserChromeAction::Navigate(BrowserNavigation::Back))
            }
            BrowserChromeEvent::Forward if session.history().can_go_forward() => {
                Some(BrowserChromeAction::Navigate(BrowserNavigation::Forward))
            }
            BrowserChromeEvent::Home => {
                Some(BrowserChromeAction::Navigate(BrowserNavigation::Home))
            }
            BrowserChromeEvent::Reload if session.history().current_url().is_some() => {
                Some(BrowserChromeAction::Navigate(BrowserNavigation::Reload))
            }
            BrowserChromeEvent::ToggleBookmark if session.history().current_url().is_some() => {
                Some(BrowserChromeAction::ToggleCurrentBookmark)
            }
            BrowserChromeEvent::BookmarksOpen if !session.bookmarks().entries().is_empty() => {
                self.open_bookmark_catalog(session);
                Some(BrowserChromeAction::OpenBookmarkCatalog)
            }
            BrowserChromeEvent::BookmarksPrevious
                if self.bookmark_catalog_open && session.bookmarks().entries().len() > 1 =>
            {
                let len = session.bookmarks().entries().len();
                self.bookmark_selection = (self.bookmark_selection + len - 1) % len;
                Some(BrowserChromeAction::BrowseBookmarkCatalog)
            }
            BrowserChromeEvent::BookmarksNext
                if self.bookmark_catalog_open && session.bookmarks().entries().len() > 1 =>
            {
                self.bookmark_selection =
                    (self.bookmark_selection + 1) % session.bookmarks().entries().len();
                Some(BrowserChromeAction::BrowseBookmarkCatalog)
            }
            BrowserChromeEvent::BookmarksNavigate if self.bookmark_catalog_open => {
                self.selected_bookmark(session).map(|bookmark| {
                    BrowserChromeAction::Navigate(BrowserNavigation::Navigate(
                        bookmark.url().as_str().to_string(),
                    ))
                })
            }
            BrowserChromeEvent::HistoryOpen if session.history().current_url().is_some() => {
                self.open_history_catalog(session);
                Some(BrowserChromeAction::OpenHistoryCatalog)
            }
            BrowserChromeEvent::HistoryPrevious
                if self.history_catalog_open && session.history().entries().len() > 1 =>
            {
                let len = session.history().entries().len();
                self.history_selection = (self.history_selection + len - 1) % len;
                Some(BrowserChromeAction::BrowseHistoryCatalog)
            }
            BrowserChromeEvent::HistoryNext
                if self.history_catalog_open && session.history().entries().len() > 1 =>
            {
                self.history_selection =
                    (self.history_selection + 1) % session.history().entries().len();
                Some(BrowserChromeAction::BrowseHistoryCatalog)
            }
            BrowserChromeEvent::HistoryNavigate if self.history_catalog_open => self
                .selected_history_entry(session)
                .filter(|(entry_id, _)| Some(*entry_id) != session.history().current_entry_id())
                .map(|(entry_id, _)| {
                    BrowserChromeAction::Navigate(BrowserNavigation::HistoryEntry(entry_id))
                }),
            BrowserChromeEvent::CopyAddress if session.history().current_url().is_some() => {
                Some(BrowserChromeAction::CopyPageAddress)
            }
            BrowserChromeEvent::OpenPageInNewWindow
                if session.history().current_url().is_some() =>
            {
                Some(BrowserChromeAction::OpenPageInNewWindow)
            }
            BrowserChromeEvent::SavePage if session.viewport().is_some() => {
                Some(BrowserChromeAction::SavePage)
            }
            BrowserChromeEvent::PrintPage if session.viewport().is_some() => {
                Some(BrowserChromeAction::PrintPage)
            }
            BrowserChromeEvent::SharePage if session.viewport().is_some() => {
                Some(BrowserChromeAction::SharePage)
            }
            BrowserChromeEvent::PageInfo if session.viewport().is_some() => {
                Some(BrowserChromeAction::PageInfo)
            }
            BrowserChromeEvent::ZoomOut
                if session.viewport().is_some() && session.can_zoom_out() =>
            {
                Some(BrowserChromeAction::ZoomOut)
            }
            BrowserChromeEvent::ZoomReset
                if session.viewport().is_some() && session.zoom_percent() != 100 =>
            {
                Some(BrowserChromeAction::ZoomReset)
            }
            BrowserChromeEvent::ZoomIn if session.viewport().is_some() && session.can_zoom_in() => {
                Some(BrowserChromeAction::ZoomIn)
            }
            BrowserChromeEvent::ViewSource if session.viewport().is_some() => {
                Some(BrowserChromeAction::ViewSource)
            }
            BrowserChromeEvent::FindOpen if session.viewport().is_some() => {
                Some(BrowserChromeAction::OpenFind)
            }
            BrowserChromeEvent::FindChange(query) if session.viewport().is_some() => {
                Some(BrowserChromeAction::FindQuery(query))
            }
            BrowserChromeEvent::FindNext if session.find_state().match_count > 0 => {
                Some(BrowserChromeAction::FindNext)
            }
            BrowserChromeEvent::FindPrevious if session.find_state().match_count > 0 => {
                Some(BrowserChromeAction::FindPrevious)
            }
            BrowserChromeEvent::FindClose => Some(BrowserChromeAction::CloseFind),
            BrowserChromeEvent::Back
            | BrowserChromeEvent::Forward
            | BrowserChromeEvent::Reload
            | BrowserChromeEvent::Stop => None,
            BrowserChromeEvent::ToggleBookmark
            | BrowserChromeEvent::BookmarksOpen
            | BrowserChromeEvent::BookmarksPrevious
            | BrowserChromeEvent::BookmarksNext
            | BrowserChromeEvent::BookmarksNavigate
            | BrowserChromeEvent::BookmarksClose
            | BrowserChromeEvent::HistoryOpen
            | BrowserChromeEvent::HistoryPrevious
            | BrowserChromeEvent::HistoryNext
            | BrowserChromeEvent::HistoryNavigate
            | BrowserChromeEvent::HistoryClose
            | BrowserChromeEvent::CopyAddress
            | BrowserChromeEvent::OpenPageInNewWindow
            | BrowserChromeEvent::SavePage
            | BrowserChromeEvent::PrintPage
            | BrowserChromeEvent::SharePage
            | BrowserChromeEvent::PageInfo
            | BrowserChromeEvent::PageInfoClose
            | BrowserChromeEvent::ZoomOut
            | BrowserChromeEvent::ZoomReset
            | BrowserChromeEvent::ZoomIn
            | BrowserChromeEvent::ViewSource
            | BrowserChromeEvent::ViewSourceCopy
            | BrowserChromeEvent::ViewSourceClose
            | BrowserChromeEvent::FindOpen
            | BrowserChromeEvent::FindChange(_)
            | BrowserChromeEvent::FindNext
            | BrowserChromeEvent::FindPrevious => None,
        }
    }

    /// Project one coherent snapshot for the shared Mosaic chrome slots.
    pub fn props(
        &self,
        session: &BrowserSession,
        status_text: impl Into<String>,
        navigation_disabled: bool,
    ) -> BrowserChromeProps {
        let page_title = session
            .viewport()
            .and_then(|viewport| viewport.page().document.title.as_deref())
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .unwrap_or("")
            .to_string();
        let page_info = self.page_info.as_ref();
        let source_view = self.source_view.as_ref();
        let bookmarks = session.bookmarks().entries();
        let bookmark_selection = self
            .bookmark_selection
            .min(bookmarks.len().saturating_sub(1));
        let selected_bookmark = bookmarks.get(bookmark_selection);
        let history = session.history().entries();
        let history_selection = self.history_selection.min(history.len().saturating_sub(1));
        let selected_history = history.get(history_selection).copied();

        BrowserChromeProps {
            address: self.address_draft.clone(),
            page_title,
            status_text: status_text.into(),
            back_disabled: navigation_disabled || !session.history().can_go_back(),
            forward_disabled: navigation_disabled || !session.history().can_go_forward(),
            stop_disabled: session.pending_subresource_requests().is_empty(),
            bookmark_label: if session.current_is_bookmarked() {
                "Remove Bookmark"
            } else {
                "Bookmark"
            }
            .to_string(),
            bookmark_disabled: navigation_disabled || session.history().current_url().is_none(),
            bookmarks_label: format!("Bookmarks ({})", bookmarks.len()),
            bookmarks_disabled: navigation_disabled || bookmarks.is_empty(),
            bookmarks_open: self.bookmark_catalog_open && !bookmarks.is_empty(),
            bookmarks_position: selected_bookmark
                .map(|_| format!("{} of {}", bookmark_selection + 1, bookmarks.len()))
                .unwrap_or_default(),
            bookmarks_title: selected_bookmark
                .map(|bookmark| bookmark.title().to_string())
                .unwrap_or_default(),
            bookmarks_address: selected_bookmark
                .map(|bookmark| bookmark.url().as_str().to_string())
                .unwrap_or_default(),
            bookmarks_previous_disabled: navigation_disabled || bookmarks.len() < 2,
            bookmarks_next_disabled: navigation_disabled || bookmarks.len() < 2,
            bookmarks_navigate_disabled: navigation_disabled || selected_bookmark.is_none(),
            history_label: format!("History ({})", history.len()),
            history_disabled: navigation_disabled || history.is_empty(),
            history_open: self.history_catalog_open && !history.is_empty(),
            history_position: selected_history
                .map(|_| format!("{} of {}", history_selection + 1, history.len()))
                .unwrap_or_default(),
            history_title: selected_history
                .and_then(|(entry_id, _)| session.history_entry_title(entry_id))
                .unwrap_or_default()
                .to_string(),
            history_address: selected_history
                .map(|(_, address)| address.to_string())
                .unwrap_or_default(),
            history_previous_disabled: navigation_disabled || history.len() < 2,
            history_next_disabled: navigation_disabled || history.len() < 2,
            history_navigate_disabled: navigation_disabled
                || selected_history.is_none_or(|(entry_id, _)| {
                    Some(entry_id) == session.history().current_entry_id()
                }),
            copy_address_disabled: navigation_disabled || session.history().current_url().is_none(),
            open_page_disabled: navigation_disabled || session.history().current_url().is_none(),
            save_page_disabled: navigation_disabled || session.viewport().is_none(),
            print_page_disabled: navigation_disabled || session.viewport().is_none(),
            share_page_disabled: navigation_disabled || session.viewport().is_none(),
            page_info_disabled: navigation_disabled || session.viewport().is_none(),
            page_info_open: page_info.is_some(),
            page_info_title: page_info.map(|info| info.title.clone()).unwrap_or_default(),
            page_info_address: page_info
                .map(|info| info.address.clone())
                .unwrap_or_default(),
            page_info_requested_address: page_info
                .map(|info| info.requested_address.clone())
                .unwrap_or_default(),
            page_info_status: page_info
                .map(|info| format!("HTTP {}", info.status))
                .unwrap_or_default(),
            page_info_resources: page_info
                .map(|info| {
                    format!(
                        "Images: {} ({} failed)  Stylesheets: {} ({} failed)",
                        info.image_resource_count,
                        info.image_failure_count,
                        info.stylesheet_resource_count,
                        info.stylesheet_failure_count,
                    )
                })
                .unwrap_or_default(),
            zoom_label: format!("{}%", session.zoom_percent()),
            zoom_out_disabled: navigation_disabled
                || session.viewport().is_none()
                || !session.can_zoom_out(),
            zoom_reset_disabled: navigation_disabled
                || session.viewport().is_none()
                || session.zoom_percent() == 100,
            zoom_in_disabled: navigation_disabled
                || session.viewport().is_none()
                || !session.can_zoom_in(),
            view_source_disabled: navigation_disabled || session.viewport().is_none(),
            view_source_open: source_view.is_some(),
            view_source_title: source_view
                .map(|source| source.title.clone())
                .unwrap_or_default(),
            view_source_address: source_view
                .map(|source| source.address.clone())
                .unwrap_or_default(),
            view_source_content: source_view
                .map(|source| source.source.clone())
                .unwrap_or_default(),
            find_open: session.find_state().open,
            find_query: session.find_state().query.clone(),
            find_result_label: session.find_state().result_label(),
            find_disabled: navigation_disabled || session.viewport().is_none(),
            navigation_disabled,
        }
    }
}

/// Shared host state behind Venture's native Mosaic adapters.
///
/// Platform crates remain responsible for constructing their native text and
/// paint pipeline. This controller owns the behavior that must not drift
/// between those adapters: Mosaic event reduction, transactional status and
/// chrome synchronization, scrolling, absolute scrollbar projection, link
/// activation, and hover status.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserHostController {
    session: BrowserSession,
    chrome: BrowserChromeController,
    status_text: String,
    hovered_link_url: Option<String>,
}

impl BrowserHostController {
    pub fn new(session: BrowserSession) -> Self {
        let chrome = BrowserChromeController::new(&session);
        Self {
            session,
            chrome,
            status_text: "Ready".to_string(),
            hovered_link_url: None,
        }
    }

    pub fn session(&self) -> &BrowserSession {
        &self.session
    }

    /// Mutable session access for the platform-owned reflow and paint seam.
    pub fn session_mut(&mut self) -> &mut BrowserSession {
        &mut self.session
    }

    /// Refresh chrome after a platform-owned session action such as form
    /// activation, which may have completed a navigation internally.
    pub fn synchronize_session_state(&mut self) {
        self.hovered_link_url = None;
        self.chrome.synchronize(&self.session);
        self.status_text = "Ready".to_string();
    }

    pub fn take_host_effect(&mut self) -> Option<BrowserHostEffect> {
        self.session.take_host_effect()
    }

    pub fn props(&self) -> BrowserChromeProps {
        self.chrome.props(
            &self.session,
            self.hovered_link_url
                .clone()
                .unwrap_or_else(|| self.status_text.clone()),
            false,
        )
    }

    /// Reduce a Mosaic event and execute any resulting navigation through the
    /// platform's native page-composition pipeline.
    pub fn handle_event<F>(
        &mut self,
        event: BrowserChromeEvent,
        bookmarks: &mut dyn BookmarkRepository,
        execute: F,
    ) -> Result<bool, BrowserCommandError>
    where
        F: FnOnce(&mut BrowserSession, BrowserNavigation) -> Result<bool, BrowserLoadError>,
    {
        Ok(self
            .handle_event_with_effect(event, bookmarks, execute)?
            .changed)
    }

    /// Dispatch an event while preserving any platform-owned presentation
    /// effect produced by the shared state machine.
    pub fn handle_event_with_effect<F>(
        &mut self,
        event: BrowserChromeEvent,
        bookmarks: &mut dyn BookmarkRepository,
        execute: F,
    ) -> Result<BrowserHostEventOutcome, BrowserCommandError>
    where
        F: FnOnce(&mut BrowserSession, BrowserNavigation) -> Result<bool, BrowserLoadError>,
    {
        self.hovered_link_url = None;
        self.session.pending_host_effect = None;
        let Some(action) = self.chrome.handle_event(event, &self.session, false) else {
            return Ok(BrowserHostEventOutcome::default());
        };
        match action {
            BrowserChromeAction::Navigate(navigation) => self
                .execute_navigation(navigation, execute)
                .map(BrowserHostEventOutcome::changed)
                .map_err(BrowserCommandError::Load),
            BrowserChromeAction::StopLoading => {
                let cancelled = self.session.stop_loading();
                self.status_text = "Loading stopped".to_string();
                Ok(BrowserHostEventOutcome::page_reflow_effect(
                    BrowserHostEffect::CancelSubresources(cancelled),
                ))
            }
            BrowserChromeAction::ToggleCurrentBookmark => {
                self.status_text = "Saving bookmark".to_string();
                match self.session.toggle_current_bookmark(bookmarks) {
                    Ok(change) => {
                        self.chrome.reconcile_bookmarks(&self.session);
                        self.status_text = "Ready".to_string();
                        Ok(BrowserHostEventOutcome::changed(change.changed()))
                    }
                    Err(error) => {
                        self.status_text = format!("Bookmark failed: {error}");
                        Err(BrowserCommandError::Bookmark(error))
                    }
                }
            }
            BrowserChromeAction::OpenBookmarkCatalog => {
                self.status_text = "Bookmarks shown".to_string();
                Ok(BrowserHostEventOutcome::changed(true))
            }
            BrowserChromeAction::BrowseBookmarkCatalog => {
                self.status_text = self.props().bookmarks_position;
                Ok(BrowserHostEventOutcome::changed(true))
            }
            BrowserChromeAction::CloseBookmarkCatalog => {
                self.status_text = "Ready".to_string();
                Ok(BrowserHostEventOutcome::changed(true))
            }
            BrowserChromeAction::OpenHistoryCatalog => {
                self.status_text = "History shown".to_string();
                Ok(BrowserHostEventOutcome::changed(true))
            }
            BrowserChromeAction::BrowseHistoryCatalog => {
                self.status_text = self.props().history_position;
                Ok(BrowserHostEventOutcome::changed(true))
            }
            BrowserChromeAction::CloseHistoryCatalog => {
                self.status_text = "Ready".to_string();
                Ok(BrowserHostEventOutcome::changed(true))
            }
            BrowserChromeAction::CopyPageAddress => {
                let address = self
                    .session
                    .history()
                    .current_url()
                    .expect("copy-address action requires a committed history entry")
                    .to_string();
                self.status_text = "Page address copied".to_string();
                Ok(BrowserHostEventOutcome::effect(
                    BrowserHostEffect::WriteClipboard(address),
                ))
            }
            BrowserChromeAction::OpenPageInNewWindow => {
                let address = self
                    .session
                    .history()
                    .current_url()
                    .expect("open-page action requires a committed history entry")
                    .to_string();
                self.status_text = "New window requested".to_string();
                Ok(BrowserHostEventOutcome::effect(
                    BrowserHostEffect::OpenBrowsingContext(BrowserBrowsingContextRequest {
                        target: BrowserBrowsingContextTarget::Blank,
                        request: BrowserFetchRequest::get(address),
                        noopener: true,
                        noreferrer: false,
                    }),
                ))
            }
            BrowserChromeAction::SavePage => {
                let address = self
                    .session
                    .history()
                    .current_url()
                    .expect("save-page action requires a committed page")
                    .to_string();
                self.status_text = "Page download requested".to_string();
                Ok(BrowserHostEventOutcome::effect(
                    BrowserHostEffect::Download(BrowserDownloadRequest {
                        request: BrowserFetchRequest::get(address),
                        suggested_filename: None,
                    }),
                ))
            }
            BrowserChromeAction::PrintPage => {
                let page = self
                    .session
                    .viewport()
                    .expect("print-page action requires a retained viewport")
                    .page();
                let title = page
                    .document
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|title| !title.is_empty())
                    .unwrap_or(&page.final_url)
                    .to_string();
                self.status_text = "Print dialog requested".to_string();
                Ok(BrowserHostEventOutcome::effect(BrowserHostEffect::Print(
                    BrowserPrintRequest {
                        address: page.final_url.clone(),
                        title,
                    },
                )))
            }
            BrowserChromeAction::SharePage => {
                let page = self
                    .session
                    .viewport()
                    .expect("share-page action requires a retained viewport")
                    .page();
                let title = page
                    .document
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|title| !title.is_empty())
                    .unwrap_or(&page.final_url)
                    .to_string();
                self.status_text = "Share sheet requested".to_string();
                Ok(BrowserHostEventOutcome::effect(BrowserHostEffect::Share(
                    BrowserShareRequest {
                        address: page.final_url.clone(),
                        title,
                    },
                )))
            }
            BrowserChromeAction::PageInfo => {
                let page_info = {
                    let page = self
                        .session
                        .viewport()
                        .expect("page-info action requires a retained viewport")
                        .page();
                    let title = page
                        .document
                        .title
                        .as_deref()
                        .map(str::trim)
                        .filter(|title| !title.is_empty())
                        .unwrap_or(&page.final_url)
                        .to_string();
                    BrowserPageInfoRequest {
                        requested_address: page.requested_url.clone(),
                        address: page.final_url.clone(),
                        title,
                        status: page.status,
                        image_resource_count: page.image_resources.len(),
                        image_failure_count: page.image_failures.len(),
                        stylesheet_resource_count: page.stylesheet_resources.len(),
                        stylesheet_failure_count: page.stylesheet_failures.len(),
                    }
                };
                self.chrome.show_page_info(page_info.clone());
                self.status_text = "Page information shown".to_string();
                Ok(BrowserHostEventOutcome::changed_effect(
                    BrowserHostEffect::PageInfo(page_info),
                ))
            }
            BrowserChromeAction::ClosePageInfo => {
                self.status_text = "Ready".to_string();
                Ok(BrowserHostEventOutcome::changed(true))
            }
            BrowserChromeAction::ZoomOut => {
                let changed = self.session.zoom_out();
                self.status_text = format!("Zoom: {}%", self.session.zoom_percent());
                Ok(BrowserHostEventOutcome::page_reflow(changed))
            }
            BrowserChromeAction::ZoomReset => {
                let changed = self.session.reset_zoom();
                self.status_text = format!("Zoom: {}%", self.session.zoom_percent());
                Ok(BrowserHostEventOutcome::page_reflow(changed))
            }
            BrowserChromeAction::ZoomIn => {
                let changed = self.session.zoom_in();
                self.status_text = format!("Zoom: {}%", self.session.zoom_percent());
                Ok(BrowserHostEventOutcome::page_reflow(changed))
            }
            BrowserChromeAction::ViewSource => {
                let source_view = BrowserSourceSnapshot::view_source(
                    self.session
                        .viewport()
                        .expect("view-source action requires a retained viewport")
                        .page(),
                );
                let auxiliary = BrowserAuxiliaryDocument::from_source_snapshot(&source_view);
                self.chrome.show_source_view(source_view);
                self.status_text = "Page source shown".to_string();
                Ok(BrowserHostEventOutcome::changed_effect(
                    BrowserHostEffect::OpenAuxiliaryDocument(auxiliary),
                ))
            }
            BrowserChromeAction::CopyViewSource => {
                let source = self
                    .chrome
                    .source_view()
                    .expect("copy-source action requires an open source snapshot")
                    .source
                    .clone();
                self.status_text = "Page source copied".to_string();
                Ok(BrowserHostEventOutcome::effect(
                    BrowserHostEffect::WriteClipboard(source),
                ))
            }
            BrowserChromeAction::CloseViewSource => {
                self.status_text = "Ready".to_string();
                Ok(BrowserHostEventOutcome::changed(true))
            }
            BrowserChromeAction::OpenFind => {
                Ok(BrowserHostEventOutcome::changed(self.session.open_find()))
            }
            BrowserChromeAction::FindQuery(query) => Ok(BrowserHostEventOutcome::changed(
                self.session.find_in_page(&query),
            )),
            BrowserChromeAction::FindNext => {
                Ok(BrowserHostEventOutcome::changed(self.session.find_next()))
            }
            BrowserChromeAction::FindPrevious => Ok(BrowserHostEventOutcome::changed(
                self.session.find_previous(),
            )),
            BrowserChromeAction::CloseFind => {
                Ok(BrowserHostEventOutcome::changed(self.session.close_find()))
            }
        }
    }

    pub fn scroll_by(&mut self, delta_y: f64) -> bool {
        self.hovered_link_url = None;
        let Some(viewport) = self.session.viewport_mut() else {
            return false;
        };
        let before = viewport.scroll_state().offset_y();
        viewport.scroll_by(delta_y);
        viewport.scroll_state().offset_y() != before
    }

    pub fn scroll_command(&mut self, command: BrowserScrollCommand) -> bool {
        self.hovered_link_url = None;
        let Some(viewport) = self.session.viewport_mut() else {
            return false;
        };
        let before = viewport.scroll_state().offset_y();
        viewport.scroll_command(command);
        viewport.scroll_state().offset_y() != before
    }

    pub fn scroll_metrics(&self) -> Option<BrowserScrollMetrics> {
        self.session.scroll_metrics()
    }

    pub fn scroll_to(&mut self, offset_y: f64) -> bool {
        self.hovered_link_url = None;
        let before = self
            .session
            .scroll_metrics()
            .map(|metrics| metrics.offset_y);
        let after = self.session.set_scroll_offset_y(offset_y);
        before
            .zip(after)
            .is_some_and(|(before, after)| before != after)
    }

    /// Activate the shared-session link under a native surface coordinate and
    /// execute it through the same platform navigation closure as chrome.
    pub fn activate_link<F>(
        &mut self,
        viewport_x: f64,
        viewport_y: f64,
        execute: F,
    ) -> Result<bool, BrowserLoadError>
    where
        F: FnOnce(&mut BrowserSession, BrowserNavigation) -> Result<bool, BrowserLoadError>,
    {
        self.hovered_link_url = None;
        self.session.pending_host_effect = None;
        let Some(link) = self
            .session
            .viewport()
            .and_then(|viewport| viewport.hit_test_link(viewport_x, viewport_y))
            .cloned()
        else {
            return Ok(false);
        };
        match plan_link_activation(link) {
            BrowserLinkActivation::Navigate(url) => {
                self.execute_navigation(BrowserNavigation::Navigate(url), execute)
            }
            BrowserLinkActivation::HostEffect(effect) => {
                self.session.pending_host_effect = Some(effect);
                Ok(true)
            }
        }
    }

    /// Activate an image-map area by its stable shared accessibility key.
    pub fn activate_image_map_area<F>(
        &mut self,
        key: &str,
        execute: F,
    ) -> Result<bool, BrowserLoadError>
    where
        F: FnOnce(&mut BrowserSession, BrowserNavigation) -> Result<bool, BrowserLoadError>,
    {
        self.hovered_link_url = None;
        self.session.pending_host_effect = None;
        let Some(link) = self
            .session
            .viewport()
            .and_then(|viewport| {
                viewport
                    .page()
                    .paint
                    .links
                    .iter()
                    .find(|link| link.key.as_deref() == Some(key))
            })
            .cloned()
        else {
            return Ok(false);
        };
        match plan_link_activation(link) {
            BrowserLinkActivation::Navigate(url) => {
                self.execute_navigation(BrowserNavigation::Navigate(url), execute)
            }
            BrowserLinkActivation::HostEffect(effect) => {
                self.session.pending_host_effect = Some(effect);
                Ok(true)
            }
        }
    }

    pub fn update_hover(&mut self, viewport_x: f64, viewport_y: f64) -> bool {
        self.hovered_link_url = if viewport_x.is_finite() && viewport_y.is_finite() {
            self.session
                .hovered_link_url(viewport_x, viewport_y)
                .map(str::to_owned)
        } else {
            None
        };
        self.hovered_link_url.is_some()
    }

    /// Clear transient hover projection before a platform-owned resize.
    pub fn clear_hover(&mut self) {
        self.hovered_link_url = None;
    }

    fn execute_navigation<F>(
        &mut self,
        navigation: BrowserNavigation,
        execute: F,
    ) -> Result<bool, BrowserLoadError>
    where
        F: FnOnce(&mut BrowserSession, BrowserNavigation) -> Result<bool, BrowserLoadError>,
    {
        self.status_text = "Loading".to_string();
        match execute(&mut self.session, navigation) {
            Ok(changed) => {
                if changed {
                    self.chrome.synchronize(&self.session);
                }
                self.status_text = "Ready".to_string();
                Ok(changed)
            }
            Err(error) => {
                self.status_text = format!("Load failed: {error}");
                Err(error)
            }
        }
    }
}

/// Host-neutral browser state spanning navigation, loading, and the viewport.
///
/// Navigation is transactional: a failed page load leaves both history and the
/// current viewport untouched. Successful redirects replace the current
/// history entry with the final fetched URL.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserSession {
    history: NavigationHistory,
    visited_links: VisitedLinks,
    bookmarks: BookmarkCatalog,
    viewport: Option<BrowserViewport>,
    controls: BrowserControlModel,
    contenteditables: ContentEditableModel,
    focused_link: Option<String>,
    focused_disclosure: Option<String>,
    focused_generic: Option<String>,
    top_layer_stack: Vec<String>,
    top_layer_invokers: Vec<(String, String)>,
    top_layer_diagnostics: Vec<TopLayerDiagnostic>,
    form_diagnostics: Vec<FormDiagnostic>,
    form_lifecycle_events: Vec<FormLifecycleEvent>,
    control_mutation_events: Vec<ControlMutationEvent>,
    history_states: Vec<(NavigationEntryId, BrowserHistoryEntryState)>,
    history_restoration: Option<BrowserHistoryRestorationState>,
    fragment_navigation: Option<FragmentNavigationState>,
    find_state: BrowserFindState,
    find_matches: Vec<BrowserFindMatch>,
    find_diagnostics: Vec<BrowserFindDiagnostic>,
    viewport_height: f64,
    zoom_percent: u16,
    navigation_id: u64,
    pending_host_effect: Option<BrowserHostEffect>,
}

impl BrowserSession {
    pub fn new(home_url: impl Into<String>, viewport_height: f64) -> Self {
        Self {
            history: NavigationHistory::new(home_url),
            visited_links: VisitedLinks::new(),
            bookmarks: BookmarkCatalog::new(),
            viewport: None,
            controls: BrowserControlModel::default(),
            contenteditables: ContentEditableModel::default(),
            focused_link: None,
            focused_disclosure: None,
            focused_generic: None,
            top_layer_stack: Vec::new(),
            top_layer_invokers: Vec::new(),
            top_layer_diagnostics: Vec::new(),
            form_diagnostics: Vec::new(),
            form_lifecycle_events: Vec::new(),
            control_mutation_events: Vec::new(),
            history_states: Vec::new(),
            history_restoration: None,
            fragment_navigation: None,
            find_state: BrowserFindState::default(),
            find_matches: Vec::new(),
            find_diagnostics: Vec::new(),
            viewport_height: finite_non_negative(viewport_height),
            zoom_percent: 100,
            navigation_id: 0,
            pending_host_effect: None,
        }
    }

    pub fn take_host_effect(&mut self) -> Option<BrowserHostEffect> {
        self.pending_host_effect.take()
    }

    pub const fn zoom_percent(&self) -> u16 {
        self.zoom_percent
    }

    pub const fn can_zoom_out(&self) -> bool {
        self.zoom_percent > 50
    }

    pub const fn can_zoom_in(&self) -> bool {
        self.zoom_percent < 200
    }

    pub fn zoom_out(&mut self) -> bool {
        let next = self.zoom_percent.saturating_sub(25).max(50);
        let changed = next != self.zoom_percent;
        self.zoom_percent = next;
        changed
    }

    pub fn reset_zoom(&mut self) -> bool {
        let changed = self.zoom_percent != 100;
        self.zoom_percent = 100;
        changed
    }

    pub fn zoom_in(&mut self) -> bool {
        let next = self.zoom_percent.saturating_add(25).min(200);
        let changed = next != self.zoom_percent;
        self.zoom_percent = next;
        changed
    }

    /// Map one physical host surface to shared CSS layout and paint scale.
    pub fn paint_viewport(&self, width: f64, height: f64) -> HtmlPaintViewport {
        let scale = f64::from(self.zoom_percent) / 100.0;
        HtmlPaintViewport::new(width / scale, height / scale, scale)
    }

    pub fn history(&self) -> &NavigationHistory {
        &self.history
    }

    /// Return the normalized title retained for one stable history entry.
    ///
    /// Untitled documents use their committed address so every catalog row
    /// remains distinguishable without refetching or reparsing old pages.
    pub fn history_entry_title(&self, entry_id: NavigationEntryId) -> Option<&str> {
        if self.history.current_entry_id() == Some(entry_id) {
            return self
                .viewport
                .as_ref()
                .and_then(|viewport| viewport.page().document.title.as_deref())
                .map(str::trim)
                .filter(|title| !title.is_empty())
                .or_else(|| self.history.current_url());
        }
        self.history_states
            .iter()
            .rev()
            .find(|(candidate, _)| *candidate == entry_id)
            .map(|(_, state)| state.title.as_str())
    }

    pub fn visited_links(&self) -> &VisitedLinks {
        &self.visited_links
    }

    pub fn bookmarks(&self) -> &BookmarkCatalog {
        &self.bookmarks
    }

    pub fn replace_bookmarks(&mut self, bookmarks: BookmarkCatalog) {
        self.bookmarks = bookmarks;
    }

    pub fn current_is_bookmarked(&self) -> bool {
        self.history
            .current_url()
            .is_some_and(|url| self.bookmarks.contains(url))
    }

    /// Toggle the current final URL and commit memory only after persistence.
    pub fn toggle_current_bookmark(
        &mut self,
        repository: &mut dyn BookmarkRepository,
    ) -> Result<BookmarkChange, BookmarkRepositoryError> {
        let Some(url) = self.history.current_url().map(str::to_owned) else {
            return Ok(BookmarkChange::Unchanged);
        };
        let title = self
            .viewport
            .as_ref()
            .and_then(|viewport| viewport.page().document.title.as_deref())
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .unwrap_or(&url)
            .to_string();
        transact_bookmarks(&mut self.bookmarks, repository, |candidate| {
            candidate.toggle(&url, title)
        })
    }

    pub fn viewport(&self) -> Option<&BrowserViewport> {
        self.viewport.as_ref()
    }

    pub fn viewport_mut(&mut self) -> Option<&mut BrowserViewport> {
        self.viewport.as_mut()
    }

    pub fn find_state(&self) -> &BrowserFindState {
        &self.find_state
    }

    pub fn find_diagnostics(&self) -> &[BrowserFindDiagnostic] {
        &self.find_diagnostics
    }

    pub fn open_find(&mut self) -> bool {
        let changed = !self.find_state.open;
        self.find_state.open = true;
        changed
    }

    pub fn find_in_page(&mut self, query: &str) -> bool {
        let query = query.trim().to_string();
        let previous = self.find_state.clone();
        self.find_matches.clear();
        self.find_diagnostics.clear();
        let mut truncated = false;
        if !query.is_empty() {
            let folded_query = query.to_lowercase();
            if let Some(positioned) = self
                .viewport
                .as_ref()
                .map(|viewport| &viewport.page().paint.positioned)
            {
                let mut stream = BrowserFindTextStream::default();
                collect_find_text(positioned, 0.0, 0.0, false, &mut stream);
                (self.find_matches, truncated) = find_matches_in_stream(&stream, &folded_query);
            }
        }
        if truncated {
            self.find_diagnostics.push(BrowserFindDiagnostic {
                code: "find-match-limit",
                message: "find results were truncated at the shared match limit",
            });
        }
        self.find_state = BrowserFindState {
            open: true,
            query,
            match_count: self.find_matches.len(),
            active_match: (!self.find_matches.is_empty()).then_some(0),
            wrapped: false,
            truncated,
        };
        self.reveal_active_find_match();
        self.refresh_find_presentation();
        self.find_state != previous
    }

    pub fn find_next(&mut self) -> bool {
        self.advance_find(false)
    }

    pub fn find_previous(&mut self) -> bool {
        self.advance_find(true)
    }

    pub fn close_find(&mut self) -> bool {
        let changed = self.find_state.open
            || !self.find_state.query.is_empty()
            || !self.find_matches.is_empty();
        self.find_state = BrowserFindState::default();
        self.find_matches.clear();
        self.find_diagnostics.clear();
        self.refresh_find_presentation();
        changed
    }

    fn advance_find(&mut self, reverse: bool) -> bool {
        let count = self.find_matches.len();
        if count == 0 {
            return false;
        }
        let current = self.find_state.active_match.unwrap_or(0);
        let (next, wrapped) = if reverse {
            if current == 0 {
                (count - 1, true)
            } else {
                (current - 1, false)
            }
        } else if current + 1 == count {
            (0, true)
        } else {
            (current + 1, false)
        };
        self.find_state.active_match = Some(next);
        self.find_state.wrapped = wrapped;
        self.reveal_active_find_match();
        self.refresh_find_presentation();
        true
    }

    fn reveal_active_find_match(&mut self) {
        let Some(active) = self
            .find_state
            .active_match
            .and_then(|index| self.find_matches.get(index))
        else {
            return;
        };
        let Some(active) = active.fragments.iter().find(|fragment| !fragment.fixed) else {
            return;
        };
        let Some(viewport) = self.viewport.as_mut() else {
            return;
        };
        let top = viewport.scroll_state().offset_y();
        let bottom = top + viewport.scroll_state().viewport_height;
        if active.y < top || active.y + active.height > bottom {
            viewport.set_scroll_offset_y((active.y - 12.0).max(0.0));
        }
    }

    fn refresh_find_presentation(&mut self) {
        let active = self.find_state.active_match;
        let overlays = self
            .find_matches
            .iter()
            .enumerate()
            .map(|(index, result)| {
                let mut metadata = std::collections::HashMap::new();
                if result.fixed {
                    metadata.insert("layout.position".into(), "fixed".into());
                }
                PaintInstruction::Group(PaintGroup {
                    base: PaintBase {
                        id: Some(format!("{FIND_OVERLAY_PREFIX}{index}")),
                        metadata: (!metadata.is_empty()).then_some(metadata),
                    },
                    children: result
                        .fragments
                        .iter()
                        .map(|fragment| {
                            PaintInstruction::Rect(PaintRect::filled(
                                fragment.x,
                                fragment.y,
                                fragment.width,
                                fragment.height,
                                if active == Some(index) {
                                    "rgba(245, 158, 11, 0.62)"
                                } else {
                                    "rgba(250, 204, 21, 0.38)"
                                },
                            ))
                        })
                        .collect(),
                    transform: None,
                    opacity: None,
                })
            })
            .collect::<Vec<_>>();
        if let Some(viewport) = self.viewport.as_mut() {
            viewport.page.paint.scene.instructions.retain(|instruction| {
                !matches!(instruction,
                    PaintInstruction::Group(group)
                        if group.base.id.as_deref().is_some_and(|id| id.starts_with(FIND_OVERLAY_PREFIX)))
            });
            viewport.page.paint.scene.instructions.extend(overlays);
        }
    }

    fn refresh_find_after_reflow(&mut self) {
        let query = self.find_state.query.clone();
        if !query.is_empty() {
            self.find_in_page(&query);
        }
    }

    pub const fn navigation_id(&self) -> u64 {
        self.navigation_id
    }

    /// Pending requests for the current document in deterministic paint order.
    pub fn pending_subresource_requests(&self) -> Vec<BrowserSubresourceRequest> {
        let Some(viewport) = &self.viewport else {
            return Vec::new();
        };
        let page = viewport.page();
        let mut requests = pending_stylesheet_ordinals(&page.stylesheet_resources)
            .into_iter()
            .map(|ordinal| BrowserSubresourceRequest {
                navigation_id: self.navigation_id,
                kind: BrowserSubresourceKind::Stylesheet,
                ordinal,
                url: page.stylesheet_resources[ordinal]
                    .url
                    .clone()
                    .expect("pending stylesheet must have a URL"),
            })
            .collect::<Vec<_>>();
        requests.extend(
            page.image_resources
                .iter()
                .enumerate()
                .filter(|(_, resource)| {
                    matches!(resource.state, BrowserImageResourceState::Pending)
                })
                .map(|(ordinal, resource)| BrowserSubresourceRequest {
                    navigation_id: self.navigation_id,
                    kind: BrowserSubresourceKind::Image,
                    ordinal,
                    url: resource.url.clone(),
                }),
        );
        requests
    }

    /// Cancel and settle every outstanding resource for the committed page.
    ///
    /// The returned requests are the scheduler work that is currently in
    /// flight. Advancing the generation makes late completions harmless, while
    /// settling all retained pending states lets the caller reflow stylesheet
    /// fallback and failed-image presentation without changing history.
    pub fn stop_loading(&mut self) -> Vec<BrowserSubresourceRequest> {
        let cancelled = self.pending_subresource_requests();
        if cancelled.is_empty() {
            return cancelled;
        }
        let Some(viewport) = self.viewport.as_mut() else {
            return Vec::new();
        };
        let page = &mut viewport.page;
        for resource in &mut page.stylesheet_resources {
            if matches!(resource.state, BrowserStylesheetResourceState::Pending) {
                let url = resource
                    .url
                    .clone()
                    .unwrap_or_else(|| resource.base_url.clone());
                resource.state =
                    BrowserStylesheetResourceState::Failed(BrowserStylesheetError::Fetch {
                        url,
                        message: "cancelled by user".into(),
                    });
            }
        }
        for resource in &mut page.image_resources {
            if matches!(resource.state, BrowserImageResourceState::Pending) {
                resource.state = BrowserImageResourceState::Failed(HtmlImageResourceError::Fetch {
                    uri: resource.url.clone(),
                    message: "cancelled by user".into(),
                });
            }
        }
        self.navigation_id = self.navigation_id.wrapping_add(1).max(1);
        cancelled
    }

    pub fn resize(&mut self, viewport_height: f64) -> f64 {
        self.viewport_height = finite_non_negative(viewport_height);
        self.viewport
            .as_mut()
            .map_or(0.0, |viewport| viewport.resize(self.viewport_height))
    }

    pub fn scroll_metrics(&self) -> Option<BrowserScrollMetrics> {
        self.viewport
            .as_ref()
            .map(|viewport| BrowserScrollMetrics::from(viewport.scroll_state()))
    }

    pub fn set_scroll_offset_y(&mut self, offset_y: f64) -> Option<f64> {
        self.viewport
            .as_mut()
            .map(|viewport| viewport.set_scroll_offset_y(offset_y))
    }

    /// Resolve the link under a viewport coordinate without mutating browser
    /// state. Native hosts use this for hover status and cursor selection.
    pub fn hovered_link_url(&self, viewport_x: f64, viewport_y: f64) -> Option<&str> {
        self.viewport
            .as_ref()?
            .hit_test_link(viewport_x, viewport_y)
            .map(|link| link.url.as_str())
    }

    pub fn image_map_accessibility_states(&self) -> Vec<ImageMapAccessibilityState> {
        let mut states = self
            .viewport
            .as_ref()
            .into_iter()
            .flat_map(|viewport| &viewport.page().paint.links)
            .filter_map(|link| {
                Some((
                    link.image_map_order?,
                    ImageMapAccessibilityState {
                        key: link.key.clone()?,
                        name: link
                            .accessible_name
                            .clone()
                            .filter(|name| !name.trim().is_empty())
                            .unwrap_or_else(|| link.url.clone()),
                        url: link.url.clone(),
                    },
                ))
            })
            .collect::<Vec<_>>();
        states.sort_by_key(|(order, _)| *order);
        states.into_iter().map(|(_, state)| state).collect()
    }

    pub fn controls(&self) -> &BrowserControlModel {
        &self.controls
    }

    pub fn contenteditable_states(&self) -> Vec<ContentEditableAccessibilityState> {
        self.contenteditables.accessibility_states()
    }

    pub fn contenteditable_diagnostics(&self) -> &[ContentEditableDiagnostic] {
        self.contenteditables.diagnostics()
    }

    pub fn live_value_states(&self) -> Vec<LiveValueState> {
        self.controls.live_value_states()
    }

    pub fn live_value_state(&self, key: &str) -> Option<LiveValueState> {
        self.controls.live_value_state(key)
    }

    pub fn live_value_states_host_json(&self) -> String {
        self.controls.live_value_states_host_json()
    }

    pub fn set_live_value<M, S, FM, R>(
        &mut self,
        key: &str,
        value: Option<&str>,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = self.controls.set_live_value(key, value)?;
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn recalculate_output<M, S, FM, R, F>(
        &mut self,
        key: &str,
        calculate: F,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
        F: FnOnce(&[OutputDependencyValue]) -> String,
    {
        let effect = self.controls.recalculate_output(key, calculate)?;
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    /// Return reusable validation and accessibility value metadata for one
    /// control without exposing host-specific widget state.
    pub fn control_value_state(&self, key: &str) -> Option<ControlValueState> {
        self.controls.value_state(key)
    }

    pub fn focused_control_value_state(&self) -> Option<ControlValueState> {
        self.controls
            .focused_key()
            .and_then(|key| self.controls.value_state(key))
    }

    pub fn control_choice_state(&self, key: &str) -> Option<ControlChoiceState> {
        self.controls.choice_state(key)
    }

    pub fn focused_control_choice_state(&self) -> Option<ControlChoiceState> {
        self.controls
            .focused_key()
            .and_then(|key| self.controls.choice_state(key))
    }

    pub fn control_suggestion_state(&self, key: &str) -> Option<&ControlSuggestionState> {
        self.controls.suggestion_state(key)
    }

    pub fn focused_control_suggestion_state(&self) -> Option<&ControlSuggestionState> {
        self.controls.focused_suggestion_state()
    }

    pub fn open_control_suggestions<M, S, FM, R>(
        &mut self,
        key: &str,
        query: &str,
        limit: usize,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = self.controls.open_suggestions(key, query, limit)?;
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn control_suggestion_picker_action<M, S, FM, R>(
        &mut self,
        key: &str,
        action: ControlSuggestionPickerAction,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = self.controls.apply_suggestion_picker_action(key, action)?;
        self.record_control_effect_events(&effect);
        self.form_diagnostics.clear();
        self.controls.clear_validation();
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn control_default_state(&self, key: &str) -> Option<ControlDefaultState> {
        self.controls.default_state(key)
    }

    pub fn control_autofill_descriptors(&self) -> Vec<ControlAutofillDescriptor> {
        self.controls.autofill_descriptors()
    }

    pub fn capture_form_state(&self, privacy: ControlStatePrivacy) -> ControlStateSnapshot {
        self.controls.capture_state(privacy)
    }

    pub fn restore_form_state<M, S, FM, R>(
        &mut self,
        snapshot: &ControlStateSnapshot,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Vec<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effects = self.controls.restore_state(snapshot);
        self.form_diagnostics.clear();
        self.controls.clear_validation();
        self.reflow_controls(pipeline);
        effects
    }

    pub fn apply_control_autofill<M, S, FM, R>(
        &mut self,
        transaction: &ControlAutofillTransaction,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> ControlAutofillOutcome
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let outcome = self.controls.apply_autofill(transaction);
        self.control_mutation_events
            .extend(outcome.events.iter().cloned());
        self.form_diagnostics.clear();
        self.controls.clear_validation();
        self.reflow_controls(pipeline);
        outcome
    }

    pub fn take_control_mutation_events(&mut self) -> Vec<ControlMutationEvent> {
        std::mem::take(&mut self.control_mutation_events)
    }

    fn record_control_effect_events(&mut self, effect: &ControlEffect) {
        let ControlEffect::SuggestionCommitted { key, .. } = effect else {
            return;
        };
        self.control_mutation_events.extend([
            ControlMutationEvent {
                key: key.clone(),
                kind: ControlMutationEventKind::Input,
                source: ControlMutationSource::SuggestionPicker,
            },
            ControlMutationEvent {
                key: key.clone(),
                kind: ControlMutationEventKind::Change,
                source: ControlMutationSource::SuggestionPicker,
            },
        ]);
    }

    pub fn control_file_state(&self, key: &str) -> Option<ControlFileState> {
        self.controls.file_state(key)
    }

    pub fn focused_control_file_state(&self) -> Option<ControlFileState> {
        self.controls
            .focused_key()
            .and_then(|key| self.controls.file_state(key))
    }

    pub fn focused_file_picker_request(&self) -> Option<ControlFilePickerRequest> {
        self.controls
            .focused_key()
            .and_then(|key| self.controls.file_picker_request(key))
    }

    pub fn form_associated_custom_elements(&self) -> &[FormAssociatedCustomElementState] {
        self.controls.form_associated_custom_elements()
    }

    pub fn attach_form_associated_custom_element(
        &mut self,
        key: &str,
    ) -> Result<(), CustomElementInternalsError> {
        self.controls.attach_form_associated_custom_element(key)
    }

    pub fn reassociate_form_associated_custom_element(
        &mut self,
        key: &str,
        association: CustomElementFormAssociation,
    ) -> Result<(), CustomElementInternalsError> {
        self.controls
            .reassociate_form_associated_custom_element(key, association)
    }

    pub fn set_custom_element_form_value(
        &mut self,
        key: &str,
        value: Option<CustomElementFormValue>,
        restoration_state: Option<CustomElementFormValue>,
    ) -> Result<(), CustomElementInternalsError> {
        self.controls
            .set_custom_element_form_value(key, value, restoration_state)
    }

    pub fn set_custom_element_validity(
        &mut self,
        key: &str,
        validity: CustomElementValidity,
        message: Option<String>,
        anchor: Option<String>,
    ) -> Result<(), CustomElementInternalsError> {
        self.controls
            .set_custom_element_validity(key, validity, message, anchor)
    }

    pub fn set_custom_element_disabled(
        &mut self,
        key: &str,
        disabled: bool,
    ) -> Result<(), CustomElementInternalsError> {
        self.controls.set_custom_element_disabled(key, disabled)
    }

    pub fn set_custom_element_accessibility_value(
        &mut self,
        key: &str,
        value: CustomElementAccessibilityValue,
    ) -> Result<(), CustomElementInternalsError> {
        self.controls
            .set_custom_element_accessibility_value(key, value)
    }

    pub fn set_custom_element_accessibility_projection(
        &mut self,
        key: &str,
        projection: CustomElementAccessibilityProjection,
    ) -> Result<(), CustomElementInternalsError> {
        self.controls
            .set_custom_element_accessibility_projection(key, projection)
    }

    pub fn custom_element_accessibility_action(
        &mut self,
        key: &str,
        action: CustomElementAccessibilityAction,
    ) -> Result<(), CustomElementInternalsError> {
        self.controls
            .custom_element_accessibility_action(key, action)
    }

    pub fn custom_element_accessibility_state(
        &self,
        key: &str,
    ) -> Option<CustomElementAccessibilityState> {
        self.controls.custom_element_accessibility_state(key)
    }

    pub fn restore_custom_element_state(
        &mut self,
        key: &str,
        mode: CustomElementStateRestoreMode,
    ) -> Result<(), CustomElementInternalsError> {
        self.controls.restore_custom_element_state(key, mode)
    }

    pub fn take_custom_element_lifecycle_events(&mut self) -> Vec<CustomElementLifecycleEvent> {
        self.controls.take_custom_element_lifecycle_events()
    }

    /// Deliver a path-free picker result into the shared reducer. Native and
    /// web hosts retain responsibility only for opening their picker and
    /// reading the selected bytes.
    pub fn control_files_selected<M, S, FM, R>(
        &mut self,
        key: &str,
        files: Vec<HostFileSelection>,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = self.controls.apply_file_selection(key, files)?;
        self.form_diagnostics.clear();
        self.controls.clear_validation();
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn form_diagnostics(&self) -> &[FormDiagnostic] {
        &self.form_diagnostics
    }

    pub fn take_form_lifecycle_events(&mut self) -> Vec<FormLifecycleEvent> {
        std::mem::take(&mut self.form_lifecycle_events)
    }

    /// Execute script-style `requestSubmit()` through validation, submit,
    /// mutable form-data dispatch, and transactional navigation.
    pub fn request_submit<F, D, M, S, FM, R>(
        &mut self,
        form_index: usize,
        submitter_key: Option<&str>,
        dispatch: D,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<(), BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        D: FnMut(&mut FormLifecycleEvent),
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let page = self
            .viewport
            .as_ref()
            .map(BrowserViewport::page)
            .ok_or_else(|| BrowserLoadError::Form {
                message: "requestSubmit requires a loaded page".into(),
            })?;
        let outcome = dispatch_request_submit(
            &page.document,
            &self.controls,
            form_index,
            submitter_key,
            &page.final_url,
            dispatch,
        )
        .map_err(form_load_error)?;
        self.apply_form_dispatch(outcome, pipeline, fetcher)
    }

    /// Dispatch a cancelable script-style form reset before mutating controls.
    pub fn request_form_reset<D, M, S, FM, R>(
        &mut self,
        form_index: usize,
        dispatch: D,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Result<(), BrowserLoadError>
    where
        D: FnMut(&mut FormLifecycleEvent),
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let page = self
            .viewport
            .as_ref()
            .map(BrowserViewport::page)
            .ok_or_else(|| BrowserLoadError::Form {
                message: "form reset requires a loaded page".into(),
            })?;
        let outcome =
            dispatch_form_reset(&page.document, form_index, dispatch).map_err(form_load_error)?;
        self.apply_form_dispatch_without_navigation(outcome, pipeline)
    }

    /// Run non-interactive `checkValidity()` and retain its invalid events.
    pub fn check_form_validity<D>(
        &mut self,
        form_index: usize,
        dispatch: D,
    ) -> Result<bool, BrowserLoadError>
    where
        D: FnMut(&mut FormLifecycleEvent),
    {
        let page = self
            .viewport
            .as_ref()
            .map(BrowserViewport::page)
            .ok_or_else(|| BrowserLoadError::Form {
                message: "form validation requires a loaded page".into(),
            })?;
        let report =
            check_planned_form_validity(&page.document, &self.controls, form_index, dispatch)
                .map_err(form_load_error)?;
        let valid = report.valid;
        self.form_lifecycle_events.extend(report.events);
        Ok(valid)
    }

    /// Run interactive `reportValidity()` and project only diagnostics whose
    /// cancelable invalid events were not prevented.
    pub fn report_form_validity<D, M, S, FM, R>(
        &mut self,
        form_index: usize,
        dispatch: D,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Result<bool, BrowserLoadError>
    where
        D: FnMut(&mut FormLifecycleEvent),
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let page = self
            .viewport
            .as_ref()
            .map(BrowserViewport::page)
            .ok_or_else(|| BrowserLoadError::Form {
                message: "form validation requires a loaded page".into(),
            })?;
        let report =
            report_planned_form_validity(&page.document, &self.controls, form_index, dispatch)
                .map_err(form_load_error)?;
        let valid = report.valid;
        let diagnostics = report.reportable_diagnostics();
        self.form_lifecycle_events.extend(report.events);
        self.controls.clear_validation();
        for diagnostic in &diagnostics {
            if let Some(key) = &diagnostic.key {
                self.controls.set_invalid(key, diagnostic.message.clone());
            }
        }
        if self.controls.focus_first_invalid().is_some() {
            self.focused_link = None;
            self.focused_disclosure = None;
            self.focused_generic = None;
        }
        self.form_diagnostics = diagnostics;
        self.reflow_controls(pipeline);
        Ok(valid)
    }

    pub fn hovered_control_key(&self, viewport_x: f64, viewport_y: f64) -> Option<&str> {
        self.viewport
            .as_ref()?
            .hit_test_control(viewport_x, viewport_y)
            .map(|control| control.key.as_str())
    }

    /// Return rendered, enabled targets in HTML sequential-focus order.
    pub fn page_focus_accessibility_states(&self) -> Vec<PageFocusAccessibilityState> {
        self.page_focus_items()
            .into_iter()
            .map(|item| item.state)
            .collect()
    }

    fn page_focus_items(&self) -> Vec<PageFocusItem> {
        let Some(viewport) = &self.viewport else {
            return Vec::new();
        };
        let page = viewport.page();
        let mut items = Vec::new();
        for region in &page.paint.links {
            let (Some(order), Some(key)) = (region.focus_order, region.key.as_ref()) else {
                continue;
            };
            if items
                .iter()
                .any(|item: &PageFocusItem| item.state.key == *key)
            {
                continue;
            }
            items.push(PageFocusItem {
                target: PageFocusTarget::Link(key.clone()),
                state: PageFocusAccessibilityState {
                    key: key.clone(),
                    role: "link".into(),
                    name: region
                        .accessible_name
                        .clone()
                        .unwrap_or_else(|| region.url.clone()),
                    access_keys: region.access_keys.clone(),
                    tab_index: region.tab_index,
                    focused: self.focused_link.as_deref() == Some(key),
                    x: region.x,
                    y: region.y,
                    width: region.width,
                    height: region.height,
                },
                order,
                fixed: region.fixed,
            });
        }
        for region in &page.paint.controls {
            let Some(order) = region.focus_order else {
                continue;
            };
            if region.disabled
                || region.label_activation
                || items
                    .iter()
                    .any(|item: &PageFocusItem| item.state.key == region.key)
            {
                continue;
            }
            let control = self.controls.control(&region.key);
            items.push(PageFocusItem {
                target: PageFocusTarget::Control(region.key.clone()),
                state: PageFocusAccessibilityState {
                    key: region.key.clone(),
                    role: region.kind.name().into(),
                    name: region
                        .accessible_name
                        .clone()
                        .filter(|name| !name.is_empty())
                        .or_else(|| control.map(|control| control.display_value()))
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| region.kind.name().into()),
                    access_keys: region.access_keys.clone(),
                    tab_index: region.tab_index,
                    focused: self.controls.focused_key() == Some(region.key.as_str()),
                    x: region.x,
                    y: region.y,
                    width: region.width,
                    height: region.height,
                },
                order,
                fixed: region.fixed,
            });
        }
        let disclosure_states = self.disclosure_accessibility_states();
        for region in &page.paint.disclosures {
            let Some(order) = region.focus_order else {
                continue;
            };
            if items
                .iter()
                .any(|item: &PageFocusItem| item.state.key == region.key)
            {
                continue;
            }
            let name = disclosure_states
                .iter()
                .find(|state| state.key == region.key)
                .map(|state| state.name.clone())
                .unwrap_or_else(|| "Details".into());
            items.push(PageFocusItem {
                target: PageFocusTarget::Disclosure(region.key.clone()),
                state: PageFocusAccessibilityState {
                    key: region.key.clone(),
                    role: "disclosure".into(),
                    name,
                    access_keys: region.access_keys.clone(),
                    tab_index: region.tab_index,
                    focused: self.focused_disclosure.as_deref() == Some(&region.key),
                    x: region.x,
                    y: region.y,
                    width: region.width,
                    height: region.height,
                },
                order,
                fixed: region.fixed,
            });
        }
        for region in &page.paint.focus_regions {
            let Some(order) = region.focus_order else {
                continue;
            };
            if items
                .iter()
                .any(|item: &PageFocusItem| item.state.key == region.key)
            {
                continue;
            }
            items.push(PageFocusItem {
                target: PageFocusTarget::Generic(region.key.clone()),
                state: PageFocusAccessibilityState {
                    key: region.key.clone(),
                    role: region.role.clone(),
                    name: region
                        .accessible_name
                        .clone()
                        .filter(|name| !name.trim().is_empty())
                        .unwrap_or_else(|| region.role.clone()),
                    access_keys: region.access_keys.clone(),
                    tab_index: region.tab_index,
                    focused: self.focused_generic.as_deref() == Some(&region.key),
                    x: region.x,
                    y: region.y,
                    width: region.width,
                    height: region.height,
                },
                order,
                fixed: region.fixed,
            });
        }
        if let Some(modal) = page
            .paint
            .top_layers
            .iter()
            .filter(|region| region.modal)
            .max_by_key(|region| region.top_layer_index)
        {
            items.retain(|item| match &item.target {
                PageFocusTarget::Link(key) => page.paint.links.iter().any(|region| {
                    region.key.as_deref() == Some(key)
                        && region.top_layer_index == Some(modal.top_layer_index)
                }),
                PageFocusTarget::Control(key) => page.paint.controls.iter().any(|region| {
                    region.key == *key
                        && !region.label_activation
                        && region.top_layer_index == Some(modal.top_layer_index)
                }),
                PageFocusTarget::Disclosure(key) => page.paint.disclosures.iter().any(|region| {
                    region.key == *key && region.top_layer_index == Some(modal.top_layer_index)
                }),
                PageFocusTarget::Generic(key) => page.paint.focus_regions.iter().any(|region| {
                    region.key == *key && region.top_layer_index == Some(modal.top_layer_index)
                }),
            });
        }
        items.sort_by_key(|item| {
            if item.state.tab_index > 0 {
                (0, item.state.tab_index, item.order)
            } else {
                (1, 0, item.order)
            }
        });
        items
    }

    fn access_key_items(&self) -> Vec<AccessKeyItem> {
        let Some(viewport) = &self.viewport else {
            return Vec::new();
        };
        let page = viewport.page();
        let mut items = Vec::new();
        for region in &page.paint.links {
            let (Some(access_order), Some(key)) = (region.access_order, region.key.as_ref()) else {
                continue;
            };
            if items
                .iter()
                .any(|item: &AccessKeyItem| item.access_order == access_order)
            {
                continue;
            }
            items.push(AccessKeyItem {
                target: PageFocusTarget::Link(key.clone()),
                key: key.clone(),
                role: "link".into(),
                name: region
                    .accessible_name
                    .clone()
                    .unwrap_or_else(|| region.url.clone()),
                access_keys: region.access_keys.clone(),
                access_order,
                top_layer_index: region.top_layer_index,
            });
        }
        for region in &page.paint.controls {
            let Some(access_order) = region.access_order else {
                continue;
            };
            if region.disabled
                || items
                    .iter()
                    .any(|item: &AccessKeyItem| item.access_order == access_order)
            {
                continue;
            }
            let control = self.controls.control(&region.key);
            items.push(AccessKeyItem {
                target: PageFocusTarget::Control(region.key.clone()),
                key: region.key.clone(),
                role: region.kind.name().into(),
                name: region
                    .accessible_name
                    .clone()
                    .filter(|name| !name.is_empty())
                    .or_else(|| control.map(|control| control.display_value()))
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| region.kind.name().into()),
                access_keys: region.access_keys.clone(),
                access_order,
                top_layer_index: region.top_layer_index,
            });
        }
        let disclosures = self.disclosure_accessibility_states();
        for region in &page.paint.disclosures {
            let Some(access_order) = region.access_order else {
                continue;
            };
            if items
                .iter()
                .any(|item: &AccessKeyItem| item.access_order == access_order)
            {
                continue;
            }
            items.push(AccessKeyItem {
                target: PageFocusTarget::Disclosure(region.key.clone()),
                key: region.key.clone(),
                role: "disclosure".into(),
                name: disclosures
                    .iter()
                    .find(|state| state.key == region.key)
                    .map(|state| state.name.clone())
                    .unwrap_or_else(|| "Details".into()),
                access_keys: region.access_keys.clone(),
                access_order,
                top_layer_index: region.top_layer_index,
            });
        }
        for region in &page.paint.focus_regions {
            let Some(access_order) = region.access_order else {
                continue;
            };
            if items
                .iter()
                .any(|item: &AccessKeyItem| item.access_order == access_order)
            {
                continue;
            }
            items.push(AccessKeyItem {
                target: PageFocusTarget::Generic(region.key.clone()),
                key: region.key.clone(),
                role: region.role.clone(),
                name: region
                    .accessible_name
                    .clone()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| region.role.clone()),
                access_keys: region.access_keys.clone(),
                access_order,
                top_layer_index: region.top_layer_index,
            });
        }
        if let Some(modal) = page
            .paint
            .top_layers
            .iter()
            .filter(|region| region.modal)
            .max_by_key(|region| region.top_layer_index)
        {
            items.retain(|item| item.top_layer_index == Some(modal.top_layer_index));
        }
        items.sort_by_key(|item| item.access_order);
        items.truncate(MAX_ACCESS_KEY_TARGETS);
        items
    }

    /// Project normalized candidates, including deterministic duplicate status.
    pub fn access_key_candidates(&self) -> Vec<AccessKeyCandidateState> {
        let mut winners = Vec::<String>::new();
        let current = self.current_page_focus_target();
        self.access_key_items()
            .into_iter()
            .flat_map(|item| {
                item.access_keys
                    .iter()
                    .take(MAX_ACCESS_KEYS_PER_TARGET)
                    .filter_map(|token| normalize_access_key(token))
                    .map(|access_key| {
                        let conflict = winners.iter().any(|winner| winner == &access_key);
                        if !conflict {
                            winners.push(access_key.clone());
                        }
                        AccessKeyCandidateState {
                            access_key,
                            key: item.key.clone(),
                            role: item.role.clone(),
                            name: item.name.clone(),
                            access_order: item.access_order,
                            conflict,
                            focused: current.as_ref() == Some(&item.target),
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Return invalid-token and duplicate diagnostics in retained document order.
    pub fn access_key_diagnostics(&self) -> Vec<AccessKeyDiagnostic> {
        let items = self.access_key_items();
        let mut diagnostics = Vec::new();
        let mut winners = Vec::<(String, String)>::new();
        for item in items {
            for token in item.access_keys.iter().take(MAX_ACCESS_KEYS_PER_TARGET) {
                let Some(access_key) = normalize_access_key(token) else {
                    diagnostics.push(AccessKeyDiagnostic {
                        code: "invalid-access-key".into(),
                        access_key: token.clone(),
                        winner: None,
                        ignored: Some(item.key.clone()),
                    });
                    continue;
                };
                if let Some((_, winner)) = winners.iter().find(|(key, _)| key == &access_key) {
                    diagnostics.push(AccessKeyDiagnostic {
                        code: "duplicate-access-key".into(),
                        access_key,
                        winner: Some(winner.clone()),
                        ignored: Some(item.key.clone()),
                    });
                } else {
                    winners.push((access_key, item.key.clone()));
                }
            }
        }
        diagnostics
    }

    fn focus_access_key_item<M, S, FM, R>(
        &mut self,
        item: &AccessKeyItem,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<()>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        match &item.target {
            PageFocusTarget::Link(key) => {
                self.controls.blur();
                self.contenteditables.blur();
                self.focused_link = Some(key.clone());
                self.focused_disclosure = None;
                self.focused_generic = None;
            }
            PageFocusTarget::Control(key) => {
                self.controls.focus(key)?;
                self.contenteditables.blur();
                self.focused_link = None;
                self.focused_disclosure = None;
                self.focused_generic = None;
            }
            PageFocusTarget::Disclosure(key) => {
                self.controls.blur();
                self.contenteditables.blur();
                self.focused_link = None;
                self.focused_disclosure = Some(key.clone());
                self.focused_generic = None;
            }
            PageFocusTarget::Generic(key) => {
                self.controls.blur();
                if self.contenteditables.contains(key) {
                    self.contenteditables.focus(key)?;
                } else {
                    self.contenteditables.blur();
                }
                self.focused_link = None;
                self.focused_disclosure = None;
                self.focused_generic = Some(key.clone());
            }
        }
        self.reflow_controls(pipeline)?;
        self.refresh_page_focus_presentation();
        Some(())
    }

    /// Resolve a semantic modifier/character command through shared policy.
    pub fn access_key_command_and_submit<F, M, S, FM, R>(
        &mut self,
        command: AccessKeyCommand,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<bool, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let Some(character) = normalize_access_key(&command.character) else {
            return Ok(false);
        };
        let Some(item) = self.access_key_items().into_iter().find(|item| {
            item.access_keys
                .iter()
                .take(MAX_ACCESS_KEYS_PER_TARGET)
                .filter_map(|token| normalize_access_key(token))
                .any(|token| token == character)
        }) else {
            return Ok(false);
        };
        let target = item.target.clone();
        if self.focus_access_key_item(&item, pipeline).is_none() {
            return Ok(false);
        }
        match target {
            PageFocusTarget::Link(key) => {
                let link = self.viewport.as_ref().and_then(|viewport| {
                    viewport
                        .page()
                        .paint
                        .links
                        .iter()
                        .find(|region| region.key.as_deref() == Some(&key))
                        .cloned()
                });
                let Some(link) = link else {
                    return Ok(true);
                };
                self.pending_host_effect = None;
                match plan_link_activation(link) {
                    BrowserLinkActivation::Navigate(url) => self
                        .execute(BrowserNavigation::Navigate(url), pipeline, fetcher)
                        .map(|viewport| viewport.is_some()),
                    BrowserLinkActivation::HostEffect(effect) => {
                        self.pending_host_effect = Some(effect);
                        Ok(true)
                    }
                }
            }
            PageFocusTarget::Control(_) => {
                self.control_accessibility_action_and_submit(
                    ControlAccessibilityAction::Activate,
                    pipeline,
                    fetcher,
                )?;
                Ok(true)
            }
            PageFocusTarget::Disclosure(key) => Ok(self
                .disclosure_accessibility_action(
                    &key,
                    DisclosureAccessibilityAction::Toggle,
                    pipeline,
                )
                .is_some()),
            PageFocusTarget::Generic(key) => {
                let command = self.viewport.as_ref().and_then(|viewport| {
                    viewport
                        .page()
                        .paint
                        .focus_regions
                        .iter()
                        .find(|region| region.key == key)
                        .and_then(|region| {
                            Some((
                                region.activation_command.clone()?,
                                region.activation_target.clone()?,
                            ))
                        })
                });
                if let Some((command, target)) = command {
                    if let Some(action) = top_layer_action_from_command(&command) {
                        return Ok(self.apply_top_layer_action(
                            &target,
                            action,
                            Some(&key),
                            pipeline,
                        ));
                    }
                }
                Ok(true)
            }
        }
    }

    /// Convenience entry point for Alt-based hosts and direct core callers.
    pub fn access_key_and_submit<F, M, S, FM, R>(
        &mut self,
        character: &str,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<bool, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        self.access_key_command_and_submit(
            AccessKeyCommand {
                modifier: AccessKeyModifier::Alt,
                character: character.into(),
            },
            pipeline,
            fetcher,
        )
    }

    fn current_page_focus_target(&self) -> Option<PageFocusTarget> {
        if let Some(key) = &self.focused_link {
            return Some(PageFocusTarget::Link(key.clone()));
        }
        if let Some(key) = self.controls.focused_key() {
            return Some(PageFocusTarget::Control(key.into()));
        }
        if let Some(key) = &self.focused_disclosure {
            return Some(PageFocusTarget::Disclosure(key.clone()));
        }
        self.focused_generic
            .as_ref()
            .map(|key| PageFocusTarget::Generic(key.clone()))
    }

    /// Move focus across every rendered sequential target without host policy.
    pub fn focus_page<M, S, FM, R>(
        &mut self,
        reverse: bool,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<PageFocusAccessibilityState>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let items = self.page_focus_items();
        if items.is_empty() {
            return None;
        }
        let current = self.current_page_focus_target();
        let current_index = current
            .as_ref()
            .and_then(|target| items.iter().position(|item| &item.target == target));
        let index = match (current_index, reverse) {
            (Some(0), true) | (None, true) => items.len() - 1,
            (Some(index), true) => index - 1,
            (Some(index), false) => (index + 1) % items.len(),
            (None, false) => 0,
        };
        let item = items[index].clone();
        match &item.target {
            PageFocusTarget::Link(key) => {
                self.controls.blur();
                self.contenteditables.blur();
                self.focused_link = Some(key.clone());
                self.focused_disclosure = None;
                self.focused_generic = None;
            }
            PageFocusTarget::Control(key) => {
                self.controls.focus(key)?;
                self.contenteditables.blur();
                self.focused_link = None;
                self.focused_disclosure = None;
                self.focused_generic = None;
            }
            PageFocusTarget::Disclosure(key) => {
                self.controls.blur();
                self.contenteditables.blur();
                self.focused_link = None;
                self.focused_disclosure = Some(key.clone());
                self.focused_generic = None;
            }
            PageFocusTarget::Generic(key) => {
                self.controls.blur();
                if self.contenteditables.contains(key) {
                    self.contenteditables.focus(key)?;
                } else {
                    self.contenteditables.blur();
                }
                self.focused_link = None;
                self.focused_disclosure = None;
                self.focused_generic = Some(key.clone());
            }
        }
        self.reflow_controls(pipeline)?;
        if !item.fixed {
            if let Some(viewport) = self.viewport.as_mut() {
                let top = viewport.scroll_state().offset_y();
                let bottom = top + self.viewport_height;
                if item.state.y < top {
                    viewport.set_scroll_offset_y(item.state.y);
                } else if item.state.y + item.state.height > bottom {
                    viewport.set_scroll_offset_y(
                        item.state.y + item.state.height - self.viewport_height,
                    );
                }
            }
        }
        self.refresh_page_focus_presentation();
        self.page_focus_accessibility_states()
            .into_iter()
            .find(|state| state.focused)
    }

    pub fn disclosure_accessibility_states(&self) -> Vec<DisclosureAccessibilityState> {
        let Some(viewport) = &self.viewport else {
            return Vec::new();
        };
        let details = viewport
            .page()
            .document
            .disclosures
            .iter()
            .filter(|disclosure| disclosure.element == "details")
            .collect::<Vec<_>>();
        viewport
            .page()
            .paint
            .disclosures
            .iter()
            .filter_map(|region| {
                let disclosure = details.get(region.disclosure_index)?;
                Some(DisclosureAccessibilityState {
                    key: region.key.clone(),
                    name: disclosure
                        .accessible_name
                        .clone()
                        .or_else(|| disclosure.summary_text.clone())
                        .unwrap_or_else(|| "Details".into()),
                    open: region.open,
                    group_name: disclosure.name.clone().filter(|name| !name.is_empty()),
                })
            })
            .collect()
    }

    pub fn top_layer_accessibility_states(&self) -> Vec<TopLayerAccessibilityState> {
        let Some(page) = self.viewport.as_ref().map(BrowserViewport::page) else {
            return Vec::new();
        };
        let snapshots = top_layer_snapshots(&page.render_tree);
        snapshots
            .into_iter()
            .map(|snapshot| {
                let closedby = (snapshot.kind == "dialog")
                    .then(|| {
                        page.document.disclosures.iter().find(|disclosure| {
                            disclosure.element == "dialog" && disclosure.id == snapshot.id
                        })
                    })
                    .flatten()
                    .and_then(|disclosure| disclosure.closedby.as_deref());
                let light_dismiss = if snapshot.kind == "dialog" {
                    closedby == Some("any")
                } else {
                    snapshot.light_dismiss
                };
                let escape_dismiss = if snapshot.kind == "dialog" {
                    closedby
                        .map(|policy| policy != "none")
                        .unwrap_or(snapshot.modal)
                } else {
                    snapshot.escape_dismiss
                };
                let topmost = self.top_layer_stack.last() == Some(&snapshot.key);
                TopLayerAccessibilityState {
                    key: snapshot.key,
                    id: snapshot.id,
                    name: snapshot.name,
                    kind: snapshot.kind,
                    mode: snapshot.mode,
                    open: snapshot.open,
                    modal: snapshot.modal,
                    light_dismiss,
                    escape_dismiss,
                    topmost,
                }
            })
            .collect()
    }

    pub fn top_layer_diagnostics(&self) -> &[TopLayerDiagnostic] {
        &self.top_layer_diagnostics
    }

    pub fn fragment_navigation_state(&self) -> Option<&FragmentNavigationState> {
        self.fragment_navigation.as_ref()
    }

    pub fn history_restoration_state(&self) -> Option<&BrowserHistoryRestorationState> {
        self.history_restoration.as_ref()
    }

    pub fn take_top_layer_diagnostics(&mut self) -> Vec<TopLayerDiagnostic> {
        std::mem::take(&mut self.top_layer_diagnostics)
    }

    pub fn top_layer_accessibility_action<M, S, FM, R>(
        &mut self,
        key: &str,
        action: TopLayerAccessibilityAction,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> bool
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let target = self
            .top_layer_accessibility_states()
            .into_iter()
            .find(|state| state.key == key)
            .and_then(|state| state.id);
        let Some(target) = target else {
            self.top_layer_diagnostics.push(TopLayerDiagnostic {
                code: "top-layer-target-missing",
                target: Some(key.into()),
                message: "top-layer action requires an ID-addressable target",
            });
            return false;
        };
        self.apply_top_layer_action(&target, action, None, pipeline)
    }

    fn apply_top_layer_action<M, S, FM, R>(
        &mut self,
        target_id: &str,
        action: TopLayerAccessibilityAction,
        invoker: Option<&str>,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> bool
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let Some(mut current) = self
            .viewport
            .as_ref()
            .map(|viewport| viewport.page().clone())
        else {
            return false;
        };
        let snapshots = top_layer_snapshots(&current.render_tree);
        let Some(target) = snapshots
            .iter()
            .find(|surface| surface.id.as_deref() == Some(target_id))
            .cloned()
        else {
            self.top_layer_diagnostics.push(TopLayerDiagnostic {
                code: "top-layer-target-missing",
                target: Some(target_id.into()),
                message: "invoker target does not identify a dialog or popover",
            });
            return false;
        };
        let valid = matches!(
            (&*target.kind, action),
            ("dialog", TopLayerAccessibilityAction::Show)
                | ("dialog", TopLayerAccessibilityAction::ShowModal)
                | ("dialog", TopLayerAccessibilityAction::Close)
                | ("popover", TopLayerAccessibilityAction::TogglePopover)
                | ("popover", TopLayerAccessibilityAction::ShowPopover)
                | ("popover", TopLayerAccessibilityAction::HidePopover)
        );
        if !valid {
            self.top_layer_diagnostics.push(TopLayerDiagnostic {
                code: "top-layer-command-mismatch",
                target: Some(target_id.into()),
                message: "invoker command is not valid for its target surface",
            });
            return false;
        }
        let open = match action {
            TopLayerAccessibilityAction::Show | TopLayerAccessibilityAction::ShowModal => true,
            TopLayerAccessibilityAction::Close | TopLayerAccessibilityAction::HidePopover => false,
            TopLayerAccessibilityAction::TogglePopover => !target.open,
            TopLayerAccessibilityAction::ShowPopover => true,
        };
        let modal = action == TopLayerAccessibilityAction::ShowModal;

        if open && target.kind == "popover" && target.mode != "manual" {
            for surface in &snapshots {
                if surface.open
                    && surface.kind == "popover"
                    && surface.mode != "manual"
                    && surface.id.as_deref() != Some(target_id)
                {
                    if let Some(id) = surface.id.as_deref() {
                        set_top_layer_node_state(
                            &mut current.render_tree.children,
                            id,
                            false,
                            false,
                        );
                    }
                    self.top_layer_stack.retain(|key| key != &surface.key);
                }
            }
        }
        if !set_top_layer_node_state(&mut current.render_tree.children, target_id, open, modal) {
            return false;
        }
        for disclosure in &mut current.document.disclosures {
            if disclosure.element == "dialog" && disclosure.id.as_deref() == Some(target_id) {
                disclosure.open = open;
                disclosure.aria_modal = modal.then(|| "true".into());
            }
        }
        for descriptor in &mut current.document.disclosure_state_descriptors {
            if descriptor.element == "dialog" && descriptor.id.as_deref() == Some(target_id) {
                descriptor.open = open;
                descriptor.modal = modal;
                descriptor.aria_modal = modal.then(|| "true".into());
            }
        }

        self.top_layer_stack.retain(|key| key != &target.key);
        if open {
            self.top_layer_stack.push(target.key.clone());
            if let Some(invoker) = invoker {
                self.top_layer_invokers
                    .retain(|(surface, _)| surface != &target.key);
                self.top_layer_invokers
                    .push((target.key.clone(), invoker.into()));
            }
        }
        let updated = pipeline.reflow_retained_with_visited(&current, &self.visited_links);
        if let Some(viewport) = self.viewport.as_mut() {
            viewport.reflow_page(updated, self.viewport_height);
        }
        if open {
            if let Some(key) = controls_inside_top_layer(&current.render_tree, target_id).first() {
                if self.controls.focus(key).is_some() {
                    self.focused_link = None;
                    self.focused_disclosure = None;
                    self.focused_generic = None;
                }
            }
        } else if let Some(position) = self
            .top_layer_invokers
            .iter()
            .rposition(|(surface, _)| surface == &target.key)
        {
            let (_, key) = self.top_layer_invokers.remove(position);
            if self.controls.focus(&key).is_some() {
                self.focused_link = None;
                self.focused_disclosure = None;
                self.focused_generic = None;
            }
        }
        self.refresh_control_editor_presentation();
        true
    }

    /// Apply an accessibility disclosure action and reflow the retained page.
    pub fn disclosure_accessibility_action<M, S, FM, R>(
        &mut self,
        key: &str,
        action: DisclosureAccessibilityAction,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<DisclosureAccessibilityState>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let open = self
            .disclosure_accessibility_states()
            .into_iter()
            .find(|state| state.key == key)?
            .open;
        let requested = match action {
            DisclosureAccessibilityAction::Toggle => !open,
            DisclosureAccessibilityAction::Open => true,
            DisclosureAccessibilityAction::Close => false,
        };
        self.set_disclosure_open(key, requested, pipeline)
    }

    /// Toggle the details summary under a pointer coordinate.
    pub fn activate_disclosure<M, S, FM, R>(
        &mut self,
        viewport_x: f64,
        viewport_y: f64,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<DisclosureAccessibilityState>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let region = self
            .viewport
            .as_ref()?
            .hit_test_disclosure(viewport_x, viewport_y)?
            .clone();
        self.controls.blur();
        self.focused_link = None;
        self.focused_disclosure = Some(region.key.clone());
        self.focused_generic = None;
        self.set_disclosure_open(&region.key, !region.open, pipeline)
    }

    fn set_disclosure_open<M, S, FM, R>(
        &mut self,
        key: &str,
        open: bool,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<DisclosureAccessibilityState>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let mut current = self.viewport.as_ref()?.page().clone();
        let target = current
            .paint
            .disclosures
            .iter()
            .find(|region| region.key == key)?
            .disclosure_index;
        let group_name = current
            .document
            .disclosures
            .iter()
            .filter(|disclosure| disclosure.element == "details")
            .nth(target)
            .and_then(|disclosure| disclosure.name.clone())
            .filter(|name| !name.is_empty());
        let mut states = vec![(target, open)];
        if open {
            if let Some(group_name) = group_name.as_deref() {
                states.extend(
                    current
                        .document
                        .disclosures
                        .iter()
                        .filter(|disclosure| disclosure.element == "details")
                        .enumerate()
                        .filter(|(index, disclosure)| {
                            *index != target && disclosure.name.as_deref() == Some(group_name)
                        })
                        .map(|(index, _)| (index, false)),
                );
            }
        }
        let mut details_index = 0;
        apply_details_open_states(
            &mut current.render_tree.children,
            &states,
            &mut details_index,
        );
        let mut details_index = 0;
        for disclosure in &mut current.document.disclosures {
            if disclosure.element == "details" {
                if let Some((_, requested)) =
                    states.iter().find(|(index, _)| *index == details_index)
                {
                    disclosure.open = *requested;
                }
                details_index += 1;
            }
        }
        let mut details_index = 0;
        for descriptor in &mut current.document.disclosure_state_descriptors {
            if descriptor.element == "details" {
                if let Some((_, requested)) =
                    states.iter().find(|(index, _)| *index == details_index)
                {
                    descriptor.open = *requested;
                }
                details_index += 1;
            }
        }
        let updated = pipeline.reflow_retained_with_visited(&current, &self.visited_links);
        self.viewport
            .as_mut()?
            .reflow_page(updated, self.viewport_height);
        self.refresh_control_editor_presentation();
        self.disclosure_accessibility_states()
            .into_iter()
            .find(|state| state.key == key)
    }

    pub fn activate_control<M, S, FM, R>(
        &mut self,
        viewport_x: f64,
        viewport_y: f64,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let point = self
            .viewport
            .as_ref()?
            .control_local_point(viewport_x, viewport_y);
        let Some((region, x, y)) = point else {
            let (region, x, y) = self
                .viewport
                .as_ref()?
                .focus_local_point(viewport_x, viewport_y)?;
            if !self.contenteditables.contains(&region.key) {
                return None;
            }
            let effect = self.contenteditables.pointer_down(
                &region.key,
                x - CONTROL_TEXT_METRICS.inset_x,
                y - CONTROL_TEXT_METRICS.inset_y,
                CONTROL_TEXT_METRICS,
                1,
            )?;
            self.controls.blur();
            self.focused_link = None;
            self.focused_disclosure = None;
            self.focused_generic = Some(region.key);
            self.reflow_controls(pipeline)?;
            return Some(effect.into());
        };
        let effect = if region.label_activation {
            self.controls.pointer_activate(&region.key)?
        } else if region.kind.accepts_text() {
            self.controls.pointer_place(
                &region.key,
                x - CONTROL_TEXT_METRICS.inset_x,
                y - CONTROL_TEXT_METRICS.inset_y,
                CONTROL_TEXT_METRICS,
            )?
        } else {
            self.controls.pointer_activate(&region.key)?
        };
        self.focused_link = None;
        self.focused_disclosure = None;
        self.focused_generic = None;
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    /// Place a text caret using viewport coordinates. Hosts use the same
    /// method for mouse, touch, and stylus presses.
    pub fn control_pointer_down<M, S, FM, R>(
        &mut self,
        viewport_x: f64,
        viewport_y: f64,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let point = self
            .viewport
            .as_ref()?
            .control_local_point(viewport_x, viewport_y);
        let Some((region, x, y)) = point else {
            let (region, x, y) = self
                .viewport
                .as_ref()?
                .focus_local_point(viewport_x, viewport_y)?;
            if !self.contenteditables.contains(&region.key) {
                return None;
            }
            let effect = self.contenteditables.pointer_down(
                &region.key,
                x - CONTROL_TEXT_METRICS.inset_x,
                y - CONTROL_TEXT_METRICS.inset_y,
                CONTROL_TEXT_METRICS,
                1,
            )?;
            self.controls.blur();
            self.focused_link = None;
            self.focused_disclosure = None;
            self.focused_generic = Some(region.key);
            self.reflow_controls(pipeline)?;
            return Some(effect.into());
        };
        if region.label_activation || !region.kind.accepts_text() {
            return self.activate_control(viewport_x, viewport_y, pipeline);
        }
        let effect = self.controls.pointer_place(
            &region.key,
            x - CONTROL_TEXT_METRICS.inset_x,
            y - CONTROL_TEXT_METRICS.inset_y,
            CONTROL_TEXT_METRICS,
        )?;
        self.focused_link = None;
        self.focused_disclosure = None;
        self.focused_generic = None;
        self.contenteditables.blur();
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn control_pointer_down_with_click_count<M, S, FM, R>(
        &mut self,
        viewport_x: f64,
        viewport_y: f64,
        click_count: u8,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let point = self
            .viewport
            .as_ref()?
            .control_local_point(viewport_x, viewport_y);
        let Some((region, x, y)) = point else {
            let (region, x, y) = self
                .viewport
                .as_ref()?
                .focus_local_point(viewport_x, viewport_y)?;
            if !self.contenteditables.contains(&region.key) {
                return None;
            }
            let effect = self.contenteditables.pointer_down(
                &region.key,
                x - CONTROL_TEXT_METRICS.inset_x,
                y - CONTROL_TEXT_METRICS.inset_y,
                CONTROL_TEXT_METRICS,
                click_count,
            )?;
            self.controls.blur();
            self.focused_link = None;
            self.focused_disclosure = None;
            self.focused_generic = Some(region.key);
            self.reflow_controls(pipeline)?;
            return Some(effect.into());
        };
        if region.label_activation || !region.kind.accepts_text() {
            return self.activate_control(viewport_x, viewport_y, pipeline);
        }
        let effect = self.controls.pointer_select(
            &region.key,
            x - CONTROL_TEXT_METRICS.inset_x,
            y - CONTROL_TEXT_METRICS.inset_y,
            CONTROL_TEXT_METRICS,
            click_count,
        )?;
        self.contenteditables.blur();
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    /// Continue selection from the most recent pointer press. Coordinates
    /// outside the control clamp to the nearest scalar position.
    pub fn control_pointer_drag<M, S, FM, R>(
        &mut self,
        viewport_x: f64,
        viewport_y: f64,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let Some(key) = self.controls.focused_key().map(str::to_string) else {
            let key = self.focused_generic.clone()?;
            if !self.contenteditables.contains(&key) {
                return None;
            }
            let viewport = self.viewport.as_ref()?;
            let region = viewport
                .page()
                .paint
                .focus_regions
                .iter()
                .find(|region| region.key == key)?
                .clone();
            let content_y = if region.fixed {
                viewport_y
            } else {
                viewport_y + viewport.scroll_state().offset_y()
            };
            let effect = self.contenteditables.pointer_drag(
                viewport_x - region.x - CONTROL_TEXT_METRICS.inset_x,
                content_y - region.y - CONTROL_TEXT_METRICS.inset_y,
                CONTROL_TEXT_METRICS,
            )?;
            self.reflow_controls(pipeline)?;
            return Some(effect.into());
        };
        let viewport = self.viewport.as_ref()?;
        let region = viewport
            .page()
            .paint
            .controls
            .iter()
            .find(|region| region.key == key)?
            .clone();
        let content_y = if region.fixed {
            viewport_y
        } else {
            viewport_y + viewport.scroll_state().offset_y()
        };
        let effect = self.controls.pointer_drag_autoscroll(
            viewport_x - region.x - CONTROL_TEXT_METRICS.inset_x,
            content_y - region.y - CONTROL_TEXT_METRICS.inset_y,
            (region.width - CONTROL_TEXT_METRICS.inset_x * 2.0).max(0.0),
            (region.height - CONTROL_TEXT_METRICS.inset_y * 2.0).max(0.0),
            CONTROL_TEXT_METRICS,
        )?;
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn control_pointer_up(&mut self) {
        self.controls.pointer_release();
        self.contenteditables.pointer_up();
    }

    /// Read selected text for a host clipboard. Password values are rejected
    /// by the shared model before they can cross the host boundary.
    pub fn control_copy(&self) -> Option<String> {
        self.controls.copy_selection().or_else(|| {
            self.focused_generic
                .as_deref()
                .filter(|key| self.contenteditables.contains(key))?;
            self.contenteditables.copy_payload()?.plain_text
        })
    }

    pub fn control_copy_payload(&self) -> Option<ControlClipboardPayload> {
        self.controls.copy_selection_payload().or_else(|| {
            self.focused_generic
                .as_deref()
                .filter(|key| self.contenteditables.contains(key))?;
            self.contenteditables.copy_payload()
        })
    }

    pub fn control_cut<M, S, FM, R>(
        &mut self,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<String>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let text = if let Some(cut) = self.controls.cut_selection() {
            cut.text
        } else {
            self.focused_generic
                .as_deref()
                .filter(|key| self.contenteditables.contains(key))?;
            self.contenteditables.cut()?.0
        };
        self.form_diagnostics.clear();
        self.controls.clear_validation();
        self.reflow_controls(pipeline)?;
        Some(text)
    }

    pub fn control_paste<M, S, FM, R>(
        &mut self,
        text: &str,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = if let Some(effect) = self.controls.paste_text(text) {
            effect
        } else {
            self.focused_generic
                .as_deref()
                .filter(|key| self.contenteditables.contains(key))?;
            self.contenteditables
                .paste(&ControlClipboardPayload::from_plain_text(text))?
                .into()
        };
        self.form_diagnostics.clear();
        self.controls.clear_validation();
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn control_paste_payload<M, S, FM, R>(
        &mut self,
        payload: &ControlClipboardPayload,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = if let Some(effect) = self.controls.paste_payload(payload) {
            effect
        } else {
            self.focused_generic
                .as_deref()
                .filter(|key| self.contenteditables.contains(key))?;
            self.contenteditables.paste(payload)?.into()
        };
        self.form_diagnostics.clear();
        self.controls.clear_validation();
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn control_accessibility_action<M, S, FM, R>(
        &mut self,
        action: ControlAccessibilityAction,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let (effect, is_form_control) = if self.controls.focused_key().is_some() {
            (self.controls.accessibility_action(action)?, true)
        } else {
            self.focused_generic
                .as_deref()
                .filter(|key| self.contenteditables.contains(key))?;
            (
                self.contenteditables.accessibility_action(action)?.into(),
                false,
            )
        };
        if is_form_control {
            self.record_control_effect_events(&effect);
        }
        self.form_diagnostics.clear();
        self.controls.clear_validation();
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    /// Apply an accessibility action and execute submit/reset activation through
    /// the same planner used by pointer and keyboard input.
    pub fn control_accessibility_action_and_submit<F, M, S, FM, R>(
        &mut self,
        action: ControlAccessibilityAction,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<Option<ControlEffect>, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = self.controls.accessibility_action(action);
        if let Some(effect) = &effect {
            self.record_control_effect_events(effect);
        }
        if let Some(ControlEffect::Activated(key)) = &effect {
            let command = self
                .viewport
                .as_ref()
                .and_then(|viewport| control_top_layer_command(&viewport.page().render_tree, key));
            let handled = command
                .and_then(|(command, target)| {
                    top_layer_action_from_command(&command).map(|action| {
                        self.apply_top_layer_action(&target, action, Some(key), pipeline)
                    })
                })
                .unwrap_or(false);
            if !handled {
                let outcome = self.dispatch_form_activation(key, |_| {})?;
                self.apply_form_dispatch(outcome, pipeline, fetcher)?;
            }
        } else if effect.is_some() {
            self.form_diagnostics.clear();
            self.controls.clear_validation();
            self.reflow_controls(pipeline);
        }
        Ok(effect)
    }

    /// Advance caret animation from a host-provided monotonic duration.
    pub fn control_advance_caret_blink(&mut self, elapsed_ms: u64) -> bool {
        let changed = self.controls.advance_caret_blink(elapsed_ms)
            | self.contenteditables.advance_caret_blink(elapsed_ms);
        if changed {
            self.refresh_control_editor_presentation();
        }
        changed
    }

    pub fn focused_ime_candidate_rect(&mut self) -> Option<ControlRect> {
        let key = self
            .controls
            .focused_key()
            .map(str::to_string)
            .or_else(|| self.contenteditables.focused_key().map(str::to_string))?;
        let mut rect = self
            .refresh_control_editor_presentation()
            .into_iter()
            .find(|presentation| presentation.key == key)?
            .candidate_rect?;
        let viewport = self.viewport.as_ref()?;
        let fixed = viewport
            .page()
            .paint
            .controls
            .iter()
            .find(|region| region.key == key)
            .map(|region| region.fixed)
            .or_else(|| {
                viewport
                    .page()
                    .paint
                    .focus_regions
                    .iter()
                    .find(|region| region.key == key)
                    .map(|region| region.fixed)
            })?;
        if !fixed {
            rect.y -= viewport.scroll_state().offset_y();
        }
        Some(rect)
    }

    pub fn activate_control_and_submit<F, M, S, FM, R>(
        &mut self,
        viewport_x: f64,
        viewport_y: f64,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<Option<ControlEffect>, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let Some((region, x, y)) = self
            .viewport
            .as_ref()
            .and_then(|viewport| viewport.control_local_point(viewport_x, viewport_y))
        else {
            return Ok(None);
        };
        let key = region.key.clone();
        let top_layer_command = self
            .viewport
            .as_ref()
            .and_then(|viewport| control_top_layer_command(&viewport.page().render_tree, &key));
        let effect = if region.label_activation {
            self.controls.pointer_activate(&key)
        } else if region.kind.accepts_text() {
            self.controls.pointer_place(
                &key,
                x - CONTROL_TEXT_METRICS.inset_x,
                y - CONTROL_TEXT_METRICS.inset_y,
                CONTROL_TEXT_METRICS,
            )
        } else {
            self.controls.pointer_activate(&key)
        };
        let Some(effect) = effect else {
            return Ok(None);
        };
        self.focused_link = None;
        self.focused_disclosure = None;
        self.focused_generic = None;
        if matches!(effect, ControlEffect::Activated(_)) {
            if let Some((command, target)) = top_layer_command {
                if let Some(action) = top_layer_action_from_command(&command) {
                    if self.apply_top_layer_action(&target, action, Some(&key), pipeline) {
                        return Ok(Some(effect));
                    }
                }
            }
            let image_coordinates = self
                .controls
                .binding(&key)
                .is_some_and(|binding| binding.control_type == "image")
                .then(|| {
                    if region.label_activation {
                        ImageSubmitCoordinates::KEYBOARD
                    } else {
                        ImageSubmitCoordinates::from_local_point(x, y)
                    }
                });
            let outcome = self.dispatch_form_activation_with_image_coordinates(
                &key,
                image_coordinates.unwrap_or(ImageSubmitCoordinates::KEYBOARD),
                |_| {},
            )?;
            self.apply_form_dispatch(outcome, pipeline, fetcher)?;
        } else {
            self.form_diagnostics.clear();
            self.controls.clear_validation();
            self.reflow_controls(pipeline);
        }
        Ok(Some(effect))
    }

    /// Route a page click through controls, links, then details summaries.
    ///
    /// Links deliberately win over an enclosing summary so interactive
    /// descendants retain their authored activation behavior.
    pub fn activate_page_interaction<F, M, S, FM, R>(
        &mut self,
        viewport_x: f64,
        viewport_y: f64,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<bool, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        if let Some(topmost) = self
            .top_layer_accessibility_states()
            .into_iter()
            .find(|state| state.open && state.topmost)
        {
            let inside = self
                .viewport
                .as_ref()
                .and_then(|viewport| viewport.hit_test_top_layer(viewport_x, viewport_y))
                .is_some_and(|region| region.key == topmost.key);
            if !inside && topmost.light_dismiss {
                if let Some(id) = topmost.id {
                    return Ok(self.apply_top_layer_action(
                        &id,
                        if topmost.kind == "dialog" {
                            TopLayerAccessibilityAction::Close
                        } else {
                            TopLayerAccessibilityAction::HidePopover
                        },
                        None,
                        pipeline,
                    ));
                }
            }
            if !inside && topmost.modal {
                return Ok(true);
            }
        }
        if self
            .viewport
            .as_ref()
            .and_then(|viewport| viewport.hit_test_control(viewport_x, viewport_y))
            .is_some()
        {
            self.focused_link = None;
            self.focused_disclosure = None;
            self.focused_generic = None;
            return Ok(self
                .activate_control_and_submit(viewport_x, viewport_y, pipeline, fetcher)?
                .is_some());
        }
        if let Some(link) = self
            .viewport
            .as_ref()
            .and_then(|viewport| viewport.hit_test_link(viewport_x, viewport_y))
            .cloned()
        {
            self.controls.blur();
            self.focused_link = link.key;
            self.focused_disclosure = None;
            self.focused_generic = None;
            self.reflow_controls(pipeline);
            return Ok(false);
        }
        Ok(self
            .activate_disclosure(viewport_x, viewport_y, pipeline)
            .is_some())
    }

    pub fn control_key_down_and_submit<F, M, S, FM, R>(
        &mut self,
        key: ControlKey,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<Option<ControlEffect>, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        self.control_key_down_with_shift_and_submit(key, false, pipeline, fetcher)
    }

    pub fn control_key_down_with_shift_and_submit<F, M, S, FM, R>(
        &mut self,
        key: ControlKey,
        shift: bool,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<Option<ControlEffect>, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let focused_key = self.controls.focused_key().map(str::to_owned);
        let focused_accepts_implicit = focused_key
            .as_deref()
            .and_then(|focused| self.controls.control(focused))
            .is_some_and(|control| {
                control.kind.accepts_text() && control.kind.name() != "textarea"
            });
        let effect = self.controls.key_down_with_shift(key, shift);
        if let Some(effect) = &effect {
            self.record_control_effect_events(effect);
        }
        let activation = match &effect {
            Some(ControlEffect::Activated(activated)) => {
                let command = self.viewport.as_ref().and_then(|viewport| {
                    control_top_layer_command(&viewport.page().render_tree, activated)
                });
                if let Some((command, target)) = command {
                    if let Some(action) = top_layer_action_from_command(&command) {
                        if self.apply_top_layer_action(&target, action, Some(activated), pipeline) {
                            return Ok(effect);
                        }
                    }
                }
                Some(self.dispatch_form_activation(activated, |_| {})?)
            }
            Some(
                ControlEffect::SuggestionCommitted { .. }
                | ControlEffect::SuggestionPickerChanged { .. },
            ) => None,
            _ if key == ControlKey::Enter && focused_accepts_implicit => {
                let focused = focused_key.as_deref().expect("focused key checked above");
                Some(self.dispatch_implicit_form_activation(focused, |_| {})?)
            }
            _ => None,
        };
        if let Some(outcome) = activation {
            self.apply_form_dispatch(outcome, pipeline, fetcher)?;
        } else if effect.is_some() {
            self.form_diagnostics.clear();
            self.controls.clear_validation();
            self.reflow_controls(pipeline);
        }
        Ok(effect)
    }

    /// Route host keyboard input through the shared page-focus model.
    pub fn page_key_down_with_shift_and_submit<F, M, S, FM, R>(
        &mut self,
        key: ControlKey,
        shift: bool,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<bool, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        if key == ControlKey::Tab {
            return Ok(self.focus_page(shift, pipeline).is_some());
        }
        if key == ControlKey::Escape {
            if let Some(topmost) = self
                .top_layer_accessibility_states()
                .into_iter()
                .find(|state| state.open && state.topmost && state.escape_dismiss)
            {
                if let Some(id) = topmost.id {
                    return Ok(self.apply_top_layer_action(
                        &id,
                        if topmost.kind == "dialog" {
                            TopLayerAccessibilityAction::Close
                        } else {
                            TopLayerAccessibilityAction::HidePopover
                        },
                        None,
                        pipeline,
                    ));
                }
            }
        }
        if matches!(key, ControlKey::Enter | ControlKey::Space) {
            if key == ControlKey::Enter {
                if let Some(focused) = self.focused_link.clone() {
                    let link = self.viewport.as_ref().and_then(|viewport| {
                        viewport
                            .page()
                            .paint
                            .links
                            .iter()
                            .find(|region| region.key.as_deref() == Some(&focused))
                            .cloned()
                    });
                    if let Some(link) = link {
                        self.pending_host_effect = None;
                        return match plan_link_activation(link) {
                            BrowserLinkActivation::Navigate(url) => self
                                .execute(BrowserNavigation::Navigate(url), pipeline, fetcher)
                                .map(|viewport| viewport.is_some()),
                            BrowserLinkActivation::HostEffect(effect) => {
                                self.pending_host_effect = Some(effect);
                                Ok(true)
                            }
                        };
                    }
                }
            }
            if let Some(disclosure) = self.focused_disclosure.clone() {
                return Ok(self
                    .disclosure_accessibility_action(
                        &disclosure,
                        DisclosureAccessibilityAction::Toggle,
                        pipeline,
                    )
                    .is_some());
            }
        }
        if self.controls.focused_key().is_some() {
            self.focused_link = None;
            self.focused_disclosure = None;
            self.focused_generic = None;
            return Ok(self
                .control_key_down_with_shift_and_submit(key, shift, pipeline, fetcher)?
                .is_some());
        }
        Ok(false)
    }

    fn dispatch_form_activation<F>(
        &self,
        key: &str,
        dispatch: F,
    ) -> Result<FormDispatchOutcome, BrowserLoadError>
    where
        F: FnMut(&mut FormLifecycleEvent),
    {
        self.dispatch_form_activation_with_image_coordinates(
            key,
            ImageSubmitCoordinates::KEYBOARD,
            dispatch,
        )
    }

    fn dispatch_form_activation_with_image_coordinates<F>(
        &self,
        key: &str,
        image_coordinates: ImageSubmitCoordinates,
        dispatch: F,
    ) -> Result<FormDispatchOutcome, BrowserLoadError>
    where
        F: FnMut(&mut FormLifecycleEvent),
    {
        let page = self
            .viewport
            .as_ref()
            .map(BrowserViewport::page)
            .ok_or_else(|| BrowserLoadError::Form {
                message: "form activation requires a loaded page".into(),
            })?;
        dispatch_activation_with_image_coordinates(
            &page.document,
            &self.controls,
            key,
            &page.final_url,
            image_coordinates,
            dispatch,
        )
        .map_err(form_load_error)
    }

    fn dispatch_implicit_form_activation<F>(
        &self,
        focused_key: &str,
        dispatch: F,
    ) -> Result<FormDispatchOutcome, BrowserLoadError>
    where
        F: FnMut(&mut FormLifecycleEvent),
    {
        let page = self
            .viewport
            .as_ref()
            .map(BrowserViewport::page)
            .ok_or_else(|| BrowserLoadError::Form {
                message: "form activation requires a loaded page".into(),
            })?;
        dispatch_implicit_submission(
            &page.document,
            &self.controls,
            focused_key,
            &page.final_url,
            dispatch,
        )
        .map_err(form_load_error)
    }

    fn apply_form_dispatch_without_navigation<M, S, FM, R>(
        &mut self,
        outcome: FormDispatchOutcome,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Result<(), BrowserLoadError>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        self.form_lifecycle_events.extend(outcome.events);
        self.form_diagnostics.clear();
        self.controls.clear_validation();
        match outcome.activation {
            FormActivation::None => {}
            FormActivation::Reset {
                form_id,
                form_index,
            } => {
                self.controls
                    .reset_form(form_id.as_deref(), Some(form_index));
            }
            _ => {
                return Err(BrowserLoadError::Form {
                    message: "non-navigation form dispatch produced navigation".into(),
                });
            }
        }
        self.reflow_controls(pipeline);
        Ok(())
    }

    fn apply_form_dispatch<F, M, S, FM, R>(
        &mut self,
        outcome: FormDispatchOutcome,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<(), BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        self.pending_host_effect = None;
        let reportable_diagnostics = outcome.reportable_diagnostics();
        self.form_lifecycle_events.extend(outcome.events);
        match outcome.activation {
            FormActivation::None => {
                self.form_diagnostics.clear();
                self.controls.clear_validation();
                self.reflow_controls(pipeline);
            }
            FormActivation::Reset {
                form_id,
                form_index,
            } => {
                self.form_diagnostics.clear();
                self.controls.clear_validation();
                self.controls
                    .reset_form(form_id.as_deref(), Some(form_index));
                self.reflow_controls(pipeline);
            }
            FormActivation::Invalid(_) => {
                self.controls.clear_validation();
                for diagnostic in &reportable_diagnostics {
                    if let Some(key) = &diagnostic.key {
                        self.controls.set_invalid(key, diagnostic.message.clone());
                    }
                }
                if self.controls.focus_first_invalid().is_some() {
                    self.focused_link = None;
                    self.focused_disclosure = None;
                    self.focused_generic = None;
                }
                self.form_diagnostics = reportable_diagnostics;
                self.reflow_controls(pipeline);
            }
            FormActivation::Navigate(navigation) => {
                self.form_diagnostics.clear();
                self.controls.clear_validation();
                self.execute_form_navigation(navigation, pipeline, fetcher)?;
            }
        }
        Ok(())
    }

    fn execute_form_navigation<F, M, S, FM, R>(
        &mut self,
        navigation: FormNavigation,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<(), BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let target =
            BrowserBrowsingContextTarget::from_effective_target(navigation.target.as_deref());
        let noopener = navigation.rel_noopener
            || navigation.rel_noreferrer
            || (target == BrowserBrowsingContextTarget::Blank && !navigation.rel_opener);
        let noreferrer = navigation.rel_noreferrer;
        let request = BrowserFetchRequest {
            method: match navigation.method {
                FormMethod::Get => BrowserFetchMethod::Get,
                FormMethod::Post => BrowserFetchMethod::Post,
            },
            url: navigation.url,
            content_type: navigation.content_type,
            body: navigation.body,
        };
        if !target.routes_current_context() {
            self.pending_host_effect = Some(BrowserHostEffect::OpenBrowsingContext(
                BrowserBrowsingContextRequest {
                    noopener,
                    noreferrer,
                    target,
                    request,
                },
            ));
            return Ok(());
        }
        let departing_state = self.current_history_entry_state();
        let mut history = self.history.clone();
        history.navigate(request.url.clone());
        let page =
            pipeline.load_request_pending_with_visited(&request, fetcher, &self.visited_links)?;
        let mut visited_links = self.visited_links.clone();
        let _ = visited_links.record(&page.final_url);
        let controls = BrowserControlModel::from_render_tree(&page.render_tree);
        let contenteditables =
            ContentEditableModel::from_page(&page.render_tree, &page.paint.focus_regions);
        let top_layer_stack = top_layer_snapshots(&page.render_tree)
            .into_iter()
            .filter(|surface| surface.open)
            .map(|surface| surface.key)
            .collect();
        history.replace_current(page.final_url.clone());
        self.viewport = Some(BrowserViewport::new(page, self.viewport_height));
        self.history = history;
        self.visited_links = visited_links;
        self.controls = controls;
        self.contenteditables = contenteditables;
        self.focused_link = None;
        self.focused_disclosure = None;
        self.focused_generic = None;
        self.top_layer_stack = top_layer_stack;
        self.top_layer_invokers.clear();
        self.top_layer_diagnostics.clear();
        if let Some((entry_id, state)) = departing_state {
            self.remember_history_entry_state(entry_id, state);
        }
        self.history_restoration = None;
        self.form_diagnostics.clear();
        self.navigation_id = self.navigation_id.wrapping_add(1).max(1);
        self.refresh_control_editor_presentation();
        for request in self.pending_subresource_requests() {
            let completion = request.resolve(fetcher);
            self.complete_subresource(completion, pipeline);
        }
        Ok(())
    }

    pub fn focus_control<M, S, FM, R>(
        &mut self,
        reverse: bool,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let mut keys = self
            .viewport
            .as_ref()?
            .page()
            .paint
            .controls
            .iter()
            .map(|region| region.key.clone())
            .collect::<Vec<_>>();
        if let Some(modal) = self
            .top_layer_accessibility_states()
            .into_iter()
            .find(|state| state.open && state.topmost && state.modal)
        {
            if let Some(id) = modal.id {
                let inside =
                    controls_inside_top_layer(&self.viewport.as_ref()?.page().render_tree, &id);
                keys.retain(|key| inside.contains(key));
            }
        }
        let effect = self.controls.focus_next_in(&keys, reverse)?;
        self.focused_link = None;
        self.focused_disclosure = None;
        self.focused_generic = None;
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn control_key_down<M, S, FM, R>(
        &mut self,
        key: ControlKey,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        self.control_key_down_with_shift(key, false, pipeline)
    }

    pub fn control_key_down_with_shift<M, S, FM, R>(
        &mut self,
        key: ControlKey,
        shift: bool,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = if let Some(effect) = self.controls.key_down_with_shift(key, shift) {
            effect
        } else {
            self.focused_generic
                .as_deref()
                .filter(|key| self.contenteditables.contains(key))?;
            self.contenteditables.key_down(key, shift)?.into()
        };
        self.record_control_effect_events(&effect);
        self.form_diagnostics.clear();
        self.controls.clear_validation();
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn control_text_input<M, S, FM, R>(
        &mut self,
        text: &str,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = if let Some(effect) = self.controls.text_input(text) {
            effect
        } else {
            self.focused_generic
                .as_deref()
                .filter(|key| self.contenteditables.contains(key))?;
            self.contenteditables.text_input(text)?.into()
        };
        self.form_diagnostics.clear();
        self.controls.clear_validation();
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn control_set_selection<M, S, FM, R>(
        &mut self,
        key: &str,
        anchor: usize,
        focus: usize,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = self
            .controls
            .set_selection(key, anchor, focus)
            .or_else(|| {
                self.contenteditables
                    .set_selection(key, anchor, focus)
                    .map(Into::into)
            })?;
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn control_update_composition<M, S, FM, R>(
        &mut self,
        text: &str,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = if let Some(effect) = self.controls.update_composition(text) {
            effect
        } else {
            self.focused_generic
                .as_deref()
                .filter(|key| self.contenteditables.contains(key))?;
            self.contenteditables.update_composition(text)?.into()
        };
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn control_commit_composition<M, S, FM, R>(
        &mut self,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = if let Some(effect) = self.controls.commit_composition() {
            effect
        } else {
            self.focused_generic
                .as_deref()
                .filter(|key| self.contenteditables.contains(key))?;
            self.contenteditables.commit_composition()?.into()
        };
        self.form_diagnostics.clear();
        self.controls.clear_validation();
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    pub fn control_cancel_composition<M, S, FM, R>(
        &mut self,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<ControlEffect>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let effect = if let Some(effect) = self.controls.cancel_composition() {
            effect
        } else {
            self.focused_generic
                .as_deref()
                .filter(|key| self.contenteditables.contains(key))?;
            self.contenteditables.cancel_composition()?.into()
        };
        self.reflow_controls(pipeline)?;
        Some(effect)
    }

    /// Rebuild retained editor overlays and return their host-facing
    /// geometry, including the IME candidate rectangle and accessibility
    /// description.
    fn refresh_control_editor_presentation(&mut self) -> Vec<ControlEditorPresentation> {
        let regions = self
            .viewport
            .as_ref()
            .map(|viewport| viewport.page.paint.controls.clone())
            .unwrap_or_default();
        let editable_regions = self
            .viewport
            .as_ref()
            .map(|viewport| viewport.page.paint.focus_regions.clone())
            .unwrap_or_default();
        let mut presentations = Vec::new();
        let mut overlays = Vec::new();
        for region in regions {
            let bounds = ControlRect {
                x: region.x,
                y: region.y,
                width: region.width,
                height: region.height,
            };
            let Some(presentation) =
                self.controls
                    .editor_presentation(&region.key, bounds, CONTROL_TEXT_METRICS)
            else {
                continue;
            };
            let mut children = Vec::new();
            for rect in &presentation.selection {
                if let Some(rect) = clipped_editor_rect(*rect, presentation.viewport) {
                    children.push(PaintInstruction::Rect(PaintRect::filled(
                        rect.x,
                        rect.y,
                        rect.width,
                        rect.height,
                        "rgba(37, 99, 235, 0.32)",
                    )));
                }
            }
            for rect in &presentation.composition_underlines {
                if let Some(rect) = clipped_editor_rect(*rect, presentation.viewport) {
                    children.push(PaintInstruction::Rect(PaintRect::filled(
                        rect.x,
                        rect.y,
                        rect.width,
                        rect.height,
                        "#2563eb",
                    )));
                }
            }
            if let Some(rect) = presentation
                .caret
                .and_then(|rect| clipped_editor_rect(rect, presentation.viewport))
            {
                children.push(PaintInstruction::Rect(PaintRect::filled(
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    "#111827",
                )));
            }
            if presentation.invalid_message.is_some() {
                children.push(PaintInstruction::Rect(PaintRect {
                    base: PaintBase::default(),
                    x: region.x + 1.0,
                    y: region.y + 1.0,
                    width: (region.width - 2.0).max(0.0),
                    height: (region.height - 2.0).max(0.0),
                    fill: None,
                    stroke: Some("#dc2626".into()),
                    stroke_width: Some(2.0),
                    corner_radius: Some(3.0),
                    stroke_dash: None,
                    stroke_dash_offset: None,
                }));
            }
            let mut metadata = std::collections::HashMap::new();
            if region.fixed {
                metadata.insert("layout.position".into(), "fixed".into());
            }
            overlays.push(PaintInstruction::Group(PaintGroup {
                base: PaintBase {
                    id: Some(format!("{EDITOR_OVERLAY_PREFIX}{}", region.key)),
                    metadata: (!metadata.is_empty()).then_some(metadata),
                },
                children,
                transform: None,
                opacity: None,
            }));
            presentations.push(presentation);
        }
        for region in editable_regions {
            if !self.contenteditables.contains(&region.key) {
                continue;
            }
            let bounds = ControlRect {
                x: region.x,
                y: region.y,
                width: region.width,
                height: region.height,
            };
            let Some(presentation) =
                self.contenteditables
                    .presentation(&region.key, bounds, CONTROL_TEXT_METRICS)
            else {
                continue;
            };
            let mut children = Vec::new();
            for rect in &presentation.selection {
                if let Some(rect) = clipped_editor_rect(*rect, presentation.viewport) {
                    children.push(PaintInstruction::Rect(PaintRect::filled(
                        rect.x,
                        rect.y,
                        rect.width,
                        rect.height,
                        "rgba(37, 99, 235, 0.32)",
                    )));
                }
            }
            for rect in &presentation.composition_underlines {
                if let Some(rect) = clipped_editor_rect(*rect, presentation.viewport) {
                    children.push(PaintInstruction::Rect(PaintRect::filled(
                        rect.x,
                        rect.y,
                        rect.width,
                        rect.height,
                        "#2563eb",
                    )));
                }
            }
            if let Some(rect) = presentation
                .caret
                .and_then(|rect| clipped_editor_rect(rect, presentation.viewport))
            {
                children.push(PaintInstruction::Rect(PaintRect::filled(
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    "#111827",
                )));
            }
            let mut metadata = std::collections::HashMap::new();
            if region.fixed {
                metadata.insert("layout.position".into(), "fixed".into());
            }
            overlays.push(PaintInstruction::Group(PaintGroup {
                base: PaintBase {
                    id: Some(format!("{EDITOR_OVERLAY_PREFIX}{}", region.key)),
                    metadata: (!metadata.is_empty()).then_some(metadata),
                },
                children,
                transform: None,
                opacity: None,
            }));
            presentations.push(presentation);
        }
        if let Some(viewport) = self.viewport.as_mut() {
            viewport.page.paint.scene.instructions.retain(|instruction| {
                !matches!(instruction,
                    PaintInstruction::Group(group)
                        if group.base.id.as_deref().is_some_and(|id| id.starts_with(EDITOR_OVERLAY_PREFIX)))
            });
            viewport.page.paint.scene.instructions.extend(overlays);
        }
        self.refresh_page_focus_presentation();
        presentations
    }

    fn refresh_page_focus_presentation(&mut self) {
        let focused_link = self.focused_link.as_deref();
        let focused_disclosure = self.focused_disclosure.as_deref();
        let focused_generic = self.focused_generic.as_deref();
        let regions = self
            .viewport
            .as_ref()
            .map(|viewport| {
                let page = viewport.page();
                page.paint
                    .links
                    .iter()
                    .filter_map(|region| {
                        (region.key.as_deref() == focused_link).then_some((
                            region.x,
                            region.y,
                            region.width,
                            region.height,
                            region.fixed,
                        ))
                    })
                    .chain(page.paint.disclosures.iter().filter_map(|region| {
                        (Some(region.key.as_str()) == focused_disclosure).then_some((
                            region.x,
                            region.y,
                            region.width,
                            region.height,
                            region.fixed,
                        ))
                    }))
                    .chain(page.paint.focus_regions.iter().filter_map(|region| {
                        (Some(region.key.as_str()) == focused_generic).then_some((
                            region.x,
                            region.y,
                            region.width,
                            region.height,
                            region.fixed,
                        ))
                    }))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let overlays = regions
            .into_iter()
            .enumerate()
            .map(|(index, (x, y, width, height, fixed))| {
                let mut metadata = std::collections::HashMap::new();
                if fixed {
                    metadata.insert("layout.position".into(), "fixed".into());
                }
                PaintInstruction::Group(PaintGroup {
                    base: PaintBase {
                        id: Some(format!("{PAGE_FOCUS_OVERLAY_PREFIX}{index}")),
                        metadata: (!metadata.is_empty()).then_some(metadata),
                    },
                    children: vec![PaintInstruction::Rect(PaintRect {
                        base: PaintBase::default(),
                        x: x - 2.0,
                        y: y - 2.0,
                        width: width + 4.0,
                        height: height + 4.0,
                        fill: None,
                        stroke: Some("#005fcc".into()),
                        stroke_width: Some(2.0),
                        corner_radius: Some(2.0),
                        stroke_dash: Some(vec![2.0, 2.0]),
                        stroke_dash_offset: None,
                    })],
                    transform: None,
                    opacity: None,
                })
            })
            .collect::<Vec<_>>();
        if let Some(viewport) = self.viewport.as_mut() {
            viewport.page.paint.scene.instructions.retain(|instruction| {
                !matches!(instruction,
                    PaintInstruction::Group(group)
                        if group.base.id.as_deref().is_some_and(|id| id.starts_with(PAGE_FOCUS_OVERLAY_PREFIX)))
            });
            viewport.page.paint.scene.instructions.extend(overlays);
        }
    }

    fn reflow_controls<M, S, FM, R>(
        &mut self,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> Option<()>
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let mut current = self.viewport.as_ref()?.page().clone();
        self.controls.sync_render_tree(&mut current.render_tree);
        self.contenteditables
            .sync_render_tree(&mut current.render_tree);
        let updated = pipeline.reflow_retained_with_visited(&current, &self.visited_links);
        self.viewport
            .as_mut()?
            .reflow_page(updated, self.viewport_height);
        self.refresh_control_editor_presentation();
        self.refresh_find_after_reflow();
        Some(())
    }

    fn current_history_entry_state(&self) -> Option<(NavigationEntryId, BrowserHistoryEntryState)> {
        Some((
            self.history.current_entry_id()?,
            BrowserHistoryEntryState {
                title: self
                    .viewport
                    .as_ref()
                    .and_then(|viewport| viewport.page().document.title.as_deref())
                    .map(str::trim)
                    .filter(|title| !title.is_empty())
                    .or_else(|| self.history.current_url())
                    .unwrap_or_default()
                    .to_string(),
                controls: self.controls.capture_state(ControlStatePrivacy::Public),
                contenteditables: self.contenteditables.capture_state(),
                scroll_offset_y: self
                    .viewport
                    .as_ref()
                    .map_or(0.0, |viewport| viewport.scroll_state().offset_y()),
            },
        ))
    }

    fn remember_history_entry_state(
        &mut self,
        entry_id: NavigationEntryId,
        state: BrowserHistoryEntryState,
    ) {
        if let Some(position) = self
            .history_states
            .iter()
            .position(|(candidate, _)| *candidate == entry_id)
        {
            self.history_states.remove(position);
        }
        self.history_states.push((entry_id, state));
        if self.history_states.len() > SESSION_HISTORY_STATE_LIMIT {
            self.history_states.remove(0);
        }
    }

    /// Recompose the retained document for a new layout viewport without
    /// refetching or reparsing the page. Inline image resources continue to use
    /// the browser-owned fetch seam, and failures remain recoverable paint
    /// fallbacks just as they are during the initial page load.
    pub fn reflow<'session, F, M, S, FM, R>(
        &'session mut self,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        _fetcher: &F,
        viewport_height: f64,
    ) -> Option<&'session BrowserViewport>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let page = pipeline
            .reflow_retained_with_visited(self.viewport.as_ref()?.page(), &self.visited_links);
        self.viewport_height = finite_non_negative(viewport_height);
        self.viewport
            .as_mut()?
            .reflow_page(page, self.viewport_height);
        self.refresh_control_editor_presentation();
        self.refresh_find_after_reflow();
        self.viewport.as_ref()
    }

    pub fn execute<'session, F, M, S, FM, R>(
        &'session mut self,
        navigation: BrowserNavigation,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<Option<&'session BrowserViewport>, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let update = self.begin_execute(navigation, pipeline, fetcher)?;
        for request in update.requests {
            let completion = request.resolve(fetcher);
            let _ = self.complete_subresource(completion, pipeline);
        }
        Ok(update.viewport_changed.then(|| {
            self.viewport
                .as_ref()
                .expect("committed navigation must retain a viewport")
        }))
    }

    /// Commit a document and emit its image requests without fetching them.
    pub fn begin_execute<F, M, S, FM, R>(
        &mut self,
        navigation: BrowserNavigation,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        document_fetcher: &F,
    ) -> Result<BrowserNavigationUpdate, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let reloads_document = matches!(&navigation, BrowserNavigation::Reload);
        let traverses_history = matches!(
            &navigation,
            BrowserNavigation::Back
                | BrowserNavigation::Forward
                | BrowserNavigation::HistoryEntry(_)
        );
        let departing_state = (!matches!(&navigation, BrowserNavigation::Reload))
            .then(|| self.current_history_entry_state())
            .flatten();
        let mut history = self.history.clone();
        let requested_url = match navigation {
            BrowserNavigation::Navigate(url) => Some(history.navigate(url).to_string()),
            BrowserNavigation::Back => history.back().map(str::to_owned),
            BrowserNavigation::Forward => history.forward().map(str::to_owned),
            BrowserNavigation::HistoryEntry(entry_id) => {
                history.go_to_entry(entry_id).map(str::to_owned)
            }
            BrowserNavigation::Home => Some(history.home().to_string()),
            BrowserNavigation::Reload => history.reload().map(str::to_owned),
        };
        let Some(requested_url) = requested_url else {
            return Ok(BrowserNavigationUpdate::default());
        };
        let target_entry_id = history
            .current_entry_id()
            .expect("a navigable history URL must have an entry identifier");
        let restored_state = traverses_history
            .then(|| {
                self.history_states
                    .iter()
                    .rev()
                    .find(|(entry_id, _)| *entry_id == target_entry_id)
                    .map(|(_, state)| state.clone())
            })
            .flatten();

        if !reloads_document {
            let same_document = self.viewport.as_ref().and_then(|viewport| {
                same_document_fragment(&viewport.page().final_url, &requested_url)
            });
            if let Some(fragment) = same_document {
                let _ = self.visited_links.record(&requested_url);
                if let Some(state) = &restored_state {
                    self.controls.restore_state(&state.controls);
                    self.reflow_controls(pipeline);
                } else {
                    let page = pipeline.reflow_retained_with_visited(
                        self.viewport
                            .as_ref()
                            .expect("same-document navigation requires a viewport")
                            .page(),
                        &self.visited_links,
                    );
                    self.viewport
                        .as_mut()
                        .expect("same-document navigation requires a viewport")
                        .reflow_page(page, self.viewport_height);
                }
                let viewport = self
                    .viewport
                    .as_mut()
                    .expect("same-document navigation requires a viewport");
                let fragment_state = if let Some(restored) = &restored_state {
                    let scroll_offset_y = viewport.set_scroll_offset_y(restored.scroll_offset_y);
                    let decoded = fragment
                        .as_deref()
                        .filter(|value| !value.is_empty())
                        .map(|value| percent_decode(value).unwrap_or_else(|_| value.to_string()));
                    let target_found = decoded.as_deref().is_none_or(|target| {
                        navigation_target_offset(&viewport.page().paint.positioned, target)
                            .is_some()
                    });
                    FragmentNavigationState {
                        url: requested_url,
                        fragment: decoded,
                        target_found,
                        scroll_offset_y,
                    }
                } else {
                    viewport.navigate_to_fragment(requested_url, fragment)
                };
                if let Some((entry_id, state)) = departing_state {
                    self.remember_history_entry_state(entry_id, state);
                }
                self.history = history;
                self.fragment_navigation = Some(fragment_state);
                self.history_restoration =
                    restored_state
                        .as_ref()
                        .map(|_| BrowserHistoryRestorationState {
                            entry_id: target_entry_id,
                            restored_form_state: true,
                            restored_editing_state: true,
                            restored_scroll: true,
                            scroll_offset_y: self
                                .fragment_navigation
                                .as_ref()
                                .expect("fragment state was just committed")
                                .scroll_offset_y,
                        });
                self.form_diagnostics.clear();
                self.refresh_find_after_reflow();
                return Ok(BrowserNavigationUpdate {
                    viewport_changed: true,
                    requests: Vec::new(),
                    cancelled: Vec::new(),
                });
            }
        }

        let (fetch_url, requested_fragment) = fragmentless_request(&requested_url);
        let mut page = pipeline.load_pending_with_visited(
            &fetch_url,
            document_fetcher,
            &self.visited_links,
        )?;
        if let Some(fragment) = requested_fragment.clone() {
            let mut final_url = Url::parse(&page.final_url).ok();
            if let Some(final_url) = final_url.as_mut() {
                final_url.fragment = Some(fragment);
                page.final_url = final_url.to_url_string();
            }
            page.requested_url = requested_url.clone();
        }
        let cancelled = self.pending_subresource_requests();
        let mut visited_links = self.visited_links.clone();
        let _ = visited_links.record(&page.final_url);
        let mut controls = BrowserControlModel::from_render_tree(&page.render_tree);
        let mut contenteditables =
            ContentEditableModel::from_page(&page.render_tree, &page.paint.focus_regions);
        let top_layer_stack = top_layer_snapshots(&page.render_tree)
            .into_iter()
            .filter(|surface| surface.open)
            .map(|surface| surface.key)
            .collect();
        if let Some(state) = &restored_state {
            controls.restore_state(&state.controls);
            contenteditables.restore_state(&state.contenteditables);
        }
        history.replace_current(page.final_url.clone());
        if let Some(viewport) = self.viewport.as_mut() {
            viewport.replace_page(page);
        } else {
            self.viewport = Some(BrowserViewport::new(page, self.viewport_height));
        }
        self.history = history;
        self.visited_links = visited_links;
        self.controls = controls;
        self.contenteditables = contenteditables;
        self.focused_link = None;
        self.focused_disclosure = None;
        self.focused_generic = None;
        self.top_layer_stack = top_layer_stack;
        self.top_layer_invokers.clear();
        self.top_layer_diagnostics.clear();
        if restored_state.is_some() {
            self.reflow_controls(pipeline);
        }
        self.fragment_navigation = if let Some(state) = &restored_state {
            let scroll_offset_y = self
                .viewport
                .as_mut()
                .expect("committed navigation must retain a viewport")
                .set_scroll_offset_y(state.scroll_offset_y);
            requested_fragment.as_deref().map(|fragment| {
                let decoded = percent_decode(fragment).unwrap_or_else(|_| fragment.to_string());
                let target_found = navigation_target_offset(
                    &self
                        .viewport
                        .as_ref()
                        .expect("committed navigation must retain a viewport")
                        .page()
                        .paint
                        .positioned,
                    &decoded,
                )
                .is_some();
                FragmentNavigationState {
                    url: self
                        .history
                        .current_url()
                        .expect("committed navigation must retain history")
                        .to_string(),
                    fragment: Some(decoded),
                    target_found,
                    scroll_offset_y,
                }
            })
        } else if let Some(fragment) = requested_fragment {
            let url = self
                .history
                .current_url()
                .expect("committed navigation must retain history")
                .to_string();
            Some(
                self.viewport
                    .as_mut()
                    .expect("committed navigation must retain a viewport")
                    .navigate_to_fragment(url, Some(fragment)),
            )
        } else {
            None
        };
        if let Some((entry_id, state)) = departing_state {
            self.remember_history_entry_state(entry_id, state);
        }
        self.history_restoration =
            restored_state
                .as_ref()
                .map(|_| BrowserHistoryRestorationState {
                    entry_id: target_entry_id,
                    restored_form_state: true,
                    restored_editing_state: true,
                    restored_scroll: true,
                    scroll_offset_y: self
                        .viewport
                        .as_ref()
                        .expect("committed navigation must retain a viewport")
                        .scroll_state()
                        .offset_y(),
                });
        self.form_diagnostics.clear();
        self.navigation_id = self.navigation_id.wrapping_add(1).max(1);
        self.refresh_control_editor_presentation();
        self.refresh_find_after_reflow();
        Ok(BrowserNavigationUpdate {
            viewport_changed: true,
            requests: self.pending_subresource_requests(),
            cancelled,
        })
    }

    /// Apply one completion to the current retained page and recompose paint.
    /// Stale navigation results and duplicate deliveries are harmless no-ops.
    pub fn complete_subresource<M, S, FM, R>(
        &mut self,
        completion: BrowserSubresourceCompletion,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
    ) -> BrowserSubresourceUpdate
    where
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        let pending_before = self.pending_subresource_requests();
        if completion.request.navigation_id != self.navigation_id {
            return BrowserSubresourceUpdate {
                disposition: BrowserSubresourceDisposition::IgnoredStaleNavigation,
                repaint_required: false,
                pending_count: self.pending_subresource_requests().len(),
                requests: Vec::new(),
            };
        }
        let Some(current) = self
            .viewport
            .as_ref()
            .map(|viewport| viewport.page().clone())
        else {
            return BrowserSubresourceUpdate {
                disposition: BrowserSubresourceDisposition::IgnoredStaleNavigation,
                repaint_required: false,
                pending_count: 0,
                requests: Vec::new(),
            };
        };
        let mut updated = current;
        let repaint_required = match completion.request.kind {
            BrowserSubresourceKind::Image => {
                let Some(resource) = updated.image_resources.get(completion.request.ordinal) else {
                    return self.ignored_duplicate_update();
                };
                if resource.url != completion.request.url
                    || !matches!(resource.state, BrowserImageResourceState::Pending)
                {
                    return self.ignored_duplicate_update();
                }
                updated.image_resources[completion.request.ordinal].state = match completion.result
                {
                    Ok(BrowserSubresourcePayload::Image(pixels)) => {
                        BrowserImageResourceState::Ready(pixels)
                    }
                    Err(BrowserSubresourceError::Image(error)) => {
                        BrowserImageResourceState::Failed(error)
                    }
                    _ => return self.ignored_duplicate_update(),
                };
                true
            }
            BrowserSubresourceKind::Stylesheet => {
                let before = active_stylesheet_source_count(&updated.stylesheet_resources);
                let Some(resource) = updated.stylesheet_resources.get(completion.request.ordinal)
                else {
                    return self.ignored_duplicate_update();
                };
                if resource.url.as_deref() != Some(&completion.request.url)
                    || !matches!(resource.state, BrowserStylesheetResourceState::Pending)
                {
                    return self.ignored_duplicate_update();
                }
                match completion.result {
                    Ok(BrowserSubresourcePayload::Stylesheet(source)) => {
                        complete_stylesheet_source(
                            &mut updated.stylesheet_resources,
                            completion.request.ordinal,
                            source,
                            pipeline.viewport.width,
                            pipeline.viewport.height,
                        );
                    }
                    Err(BrowserSubresourceError::Stylesheet(error)) => {
                        updated.stylesheet_resources[completion.request.ordinal].state =
                            BrowserStylesheetResourceState::Failed(error);
                    }
                    _ => return self.ignored_duplicate_update(),
                }
                active_stylesheet_source_count(&updated.stylesheet_resources) != before
            }
        };
        let updated = pipeline.reflow_retained_with_visited(&updated, &self.visited_links);
        if let Some(viewport) = self.viewport.as_mut() {
            viewport.reflow_page(updated, self.viewport_height);
        }
        self.refresh_control_editor_presentation();
        self.refresh_find_after_reflow();
        let pending_after = self.pending_subresource_requests();
        let requests = pending_after
            .iter()
            .filter(|request| !pending_before.contains(request))
            .cloned()
            .collect();
        BrowserSubresourceUpdate {
            disposition: BrowserSubresourceDisposition::Applied,
            repaint_required,
            pending_count: pending_after.len(),
            requests,
        }
    }

    fn ignored_duplicate_update(&self) -> BrowserSubresourceUpdate {
        BrowserSubresourceUpdate {
            disposition: BrowserSubresourceDisposition::IgnoredDuplicate,
            repaint_required: false,
            pending_count: self.pending_subresource_requests().len(),
            requests: Vec::new(),
        }
    }

    pub fn activate_link<'session, F, M, S, FM, R>(
        &'session mut self,
        viewport_x: f64,
        viewport_y: f64,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<Option<&'session BrowserViewport>, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        self.pending_host_effect = None;
        let Some(link) = self
            .viewport()
            .and_then(|viewport| viewport.hit_test_link(viewport_x, viewport_y))
            .cloned()
        else {
            return Ok(None);
        };
        match plan_link_activation(link) {
            BrowserLinkActivation::Navigate(url) => {
                self.execute(BrowserNavigation::Navigate(url), pipeline, fetcher)
            }
            BrowserLinkActivation::HostEffect(effect) => {
                self.pending_host_effect = Some(effect);
                Ok(self.viewport.as_ref())
            }
        }
    }

    pub fn activate_image_map_area<'session, F, M, S, FM, R>(
        &'session mut self,
        key: &str,
        pipeline: &BrowserPagePipeline<'_, M, S, FM, R>,
        fetcher: &F,
    ) -> Result<Option<&'session BrowserViewport>, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
        M: TextMeasurer,
        S: TextShaper,
        FM: FontMetrics<Handle = S::Handle>,
        R: FontResolver<Handle = S::Handle>,
    {
        self.pending_host_effect = None;
        let Some(link) = self
            .viewport()
            .and_then(|viewport| {
                viewport
                    .page()
                    .paint
                    .links
                    .iter()
                    .find(|link| link.key.as_deref() == Some(key))
            })
            .cloned()
        else {
            return Ok(None);
        };
        match plan_link_activation(link) {
            BrowserLinkActivation::Navigate(url) => {
                self.execute(BrowserNavigation::Navigate(url), pipeline, fetcher)
            }
            BrowserLinkActivation::HostEffect(effect) => {
                self.pending_host_effect = Some(effect);
                Ok(self.viewport.as_ref())
            }
        }
    }
}

fn clipped_editor_rect(rect: ControlRect, viewport: ControlRect) -> Option<ControlRect> {
    let x = rect.x.max(viewport.x);
    let y = rect.y.max(viewport.y);
    let right = (rect.x + rect.width).min(viewport.x + viewport.width);
    let bottom = (rect.y + rect.height).min(viewport.y + viewport.height);
    (right > x && bottom > y).then_some(ControlRect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

fn pending_stylesheet_ordinals(resources: &[BrowserStylesheetResource]) -> Vec<usize> {
    let mut pending = Vec::new();
    for index in resources
        .iter()
        .enumerate()
        .filter_map(|(index, resource)| resource.imported_by.is_none().then_some(index))
    {
        collect_pending_stylesheet_ordinals(resources, index, &mut pending);
    }
    pending
}

fn collect_pending_stylesheet_ordinals(
    resources: &[BrowserStylesheetResource],
    index: usize,
    pending: &mut Vec<usize>,
) {
    let Some(resource) = resources.get(index) else {
        return;
    };
    if matches!(resource.state, BrowserStylesheetResourceState::Pending) {
        pending.push(index);
        return;
    }
    for imported in &resource.imports {
        collect_pending_stylesheet_ordinals(resources, *imported, pending);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserLoadError {
    Fetch { url: String, message: String },
    HttpStatus { url: String, status: u16 },
    UnsupportedMediaType { url: String, media_type: String },
    Parse { url: String, message: String },
    Form { message: String },
}

impl fmt::Display for BrowserLoadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch { url, message } => write!(formatter, "failed to fetch {url}: {message}"),
            Self::HttpStatus { url, status } => {
                write!(formatter, "HTTP status {status} while loading {url}")
            }
            Self::UnsupportedMediaType { url, media_type } => {
                write!(formatter, "unsupported media type {media_type} for {url}")
            }
            Self::Parse { url, message } => write!(formatter, "failed to parse {url}: {message}"),
            Self::Form { message } => write!(formatter, "form activation failed: {message}"),
        }
    }
}

impl std::error::Error for BrowserLoadError {}

fn form_load_error(error: FormPlanningError) -> BrowserLoadError {
    BrowserLoadError::Form {
        message: error.to_string(),
    }
}

/// Failure while executing a browser command through a native host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserCommandError {
    Load(BrowserLoadError),
    Bookmark(BookmarkRepositoryError),
}

impl fmt::Display for BrowserCommandError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(error) => error.fmt(formatter),
            Self::Bookmark(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for BrowserCommandError {}

impl From<BrowserLoadError> for BrowserCommandError {
    fn from(error: BrowserLoadError) -> Self {
        Self::Load(error)
    }
}

impl From<BookmarkRepositoryError> for BrowserCommandError {
    fn from(error: BookmarkRepositoryError) -> Self {
        Self::Bookmark(error)
    }
}

/// Reusable layout and font services for loading pages into paint scenes.
pub struct BrowserPagePipeline<'a, M, S, FM, R> {
    pub theme: &'a HtmlTheme,
    pub viewport: HtmlPaintViewport,
    pub measurer: &'a M,
    pub shaper: &'a S,
    pub metrics: &'a FM,
    pub resolver: &'a R,
}

impl<'a, M, S, FM, R> BrowserPagePipeline<'a, M, S, FM, R>
where
    M: TextMeasurer,
    S: TextShaper,
    FM: FontMetrics<Handle = S::Handle>,
    R: FontResolver<Handle = S::Handle>,
{
    pub fn new(
        theme: &'a HtmlTheme,
        viewport: HtmlPaintViewport,
        measurer: &'a M,
        shaper: &'a S,
        metrics: &'a FM,
        resolver: &'a R,
    ) -> Self {
        Self {
            theme,
            viewport,
            measurer,
            shaper,
            metrics,
            resolver,
        }
    }

    /// Fetch and compose one HTML page through a resolved `PaintScene`.
    ///
    /// Missing `Content-Type` is accepted for compatibility with early web
    /// servers. Explicit non-HTML content is left to standalone-image or
    /// raw-text host policies.
    pub fn load<F>(&self, requested_url: &str, fetcher: &F) -> Result<BrowserPage, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
    {
        self.load_with_visited(requested_url, fetcher, &VisitedLinks::new())
    }

    /// Compose a core-owned synthetic document without network access.
    pub fn compose_auxiliary_document(
        &self,
        auxiliary: &BrowserAuxiliaryDocument,
    ) -> Result<BrowserPage, BrowserLoadError> {
        let parsed = parse_html(&auxiliary.html).map_err(|error| BrowserLoadError::Parse {
            url: auxiliary.address.clone(),
            message: error.to_string(),
        })?;
        let document = BrowserDocument::from_document(&parsed);
        let render_tree =
            BrowserRenderTree::from_document_with_document_url(&parsed, &auxiliary.address);
        let stylesheet_resources = stylesheet_resources_for_document(
            &document,
            &auxiliary.address,
            self.viewport.width,
            self.viewport.height,
        );
        let (paint, image_failures, stylesheet_failures) = self.compose(
            &render_tree,
            &[],
            &stylesheet_resources,
            &VisitedLinks::new(),
        );

        Ok(BrowserPage {
            requested_url: auxiliary.address.clone(),
            final_url: auxiliary.address.clone(),
            status: 200,
            source: auxiliary.html.clone(),
            document,
            render_tree,
            paint,
            image_failures,
            image_resources: Vec::new(),
            stylesheet_failures,
            stylesheet_resources,
        })
    }

    /// Fetch and compose one HTML page against existing session link state.
    /// The final response URL is included prospectively for self-links, but
    /// the caller's set is never mutated; `BrowserSession` commits it only
    /// after the complete page load succeeds.
    pub fn load_with_visited<F>(
        &self,
        requested_url: &str,
        fetcher: &F,
        visited_links: &VisitedLinks,
    ) -> Result<BrowserPage, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
    {
        let mut page = self.load_pending_with_visited(requested_url, fetcher, visited_links)?;
        let mut stylesheet_index = 0;
        while stylesheet_index < page.stylesheet_resources.len() {
            if matches!(
                page.stylesheet_resources[stylesheet_index].state,
                BrowserStylesheetResourceState::Pending
            ) {
                let url = page.stylesheet_resources[stylesheet_index]
                    .url
                    .clone()
                    .expect("pending stylesheet URL");
                match fetch_browser_stylesheet(&url, fetcher) {
                    Ok(source) => complete_stylesheet_source(
                        &mut page.stylesheet_resources,
                        stylesheet_index,
                        source,
                        self.viewport.width,
                        self.viewport.height,
                    ),
                    Err(error) => {
                        page.stylesheet_resources[stylesheet_index].state =
                            BrowserStylesheetResourceState::Failed(error);
                    }
                }
            }
            stylesheet_index += 1;
        }
        for resource in &mut page.image_resources {
            resource.state = match fetch_and_decode_browser_image(&resource.url, fetcher) {
                Ok(pixels) => BrowserImageResourceState::Ready(pixels),
                Err(error) => BrowserImageResourceState::Failed(error),
            };
        }
        let mut prospective_visited = visited_links.clone();
        let _ = prospective_visited.record(&page.final_url);
        Ok(self.reflow_retained_with_visited(&page, &prospective_visited))
    }

    /// Fetch and parse only the main document, leaving inline images pending.
    pub fn load_pending_with_visited<F>(
        &self,
        requested_url: &str,
        document_fetcher: &F,
        visited_links: &VisitedLinks,
    ) -> Result<BrowserPage, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
    {
        self.load_request_pending_with_visited(
            &BrowserFetchRequest::get(requested_url),
            document_fetcher,
            visited_links,
        )
    }

    pub fn load_request_pending_with_visited<F>(
        &self,
        request: &BrowserFetchRequest,
        document_fetcher: &F,
        visited_links: &VisitedLinks,
    ) -> Result<BrowserPage, BrowserLoadError>
    where
        F: BrowserResourceFetcher,
    {
        let response =
            document_fetcher
                .fetch_request(request)
                .map_err(|message| BrowserLoadError::Fetch {
                    url: request.url.clone(),
                    message,
                })?;
        ensure_success(&response)?;
        ensure_html_media_type(&response)?;

        let source = String::from_utf8_lossy(&response.body).into_owned();
        let parsed = parse_html(&source).map_err(|error| BrowserLoadError::Parse {
            url: response.final_url.clone(),
            message: error.to_string(),
        })?;
        let document = BrowserDocument::from_document(&parsed);
        let stylesheet_resources = stylesheet_resources_for_document(
            &document,
            &response.final_url,
            self.viewport.width,
            self.viewport.height,
        );
        let render_tree =
            BrowserRenderTree::from_document_with_document_url(&parsed, &response.final_url);
        let mut prospective_visited = visited_links.clone();
        let _ = prospective_visited.record(&response.final_url);
        let (style_context, stylesheet_failures) = style_context_for_resources(
            self.theme,
            &stylesheet_resources,
            self.viewport.width,
            self.viewport.height,
        );
        let mut paint = html_render_tree_to_paint_with_style_context(
            &render_tree,
            &style_context,
            &|url| prospective_visited.contains(url),
            self.viewport,
            self.measurer,
            self.shaper,
            self.metrics,
            self.resolver,
        );
        let image_resources = scene_image_resource_uris(&paint.scene)
            .into_iter()
            .map(|url| BrowserImageResource {
                url,
                state: BrowserImageResourceState::Pending,
            })
            .collect::<Vec<_>>();
        let image_resolution = resolve_scene_image_resources_incrementally(
            &paint.scene,
            &RetainedImageResolver(&image_resources),
        );
        paint.scene = image_resolution.scene;

        Ok(BrowserPage {
            requested_url: request.url.clone(),
            final_url: response.final_url,
            status: response.status,
            source,
            document,
            render_tree,
            paint,
            image_failures: image_resolution.failures,
            image_resources,
            stylesheet_failures,
            stylesheet_resources,
        })
    }

    /// Recompose a previously loaded page for this pipeline's viewport.
    /// Document bytes, parse output, navigation metadata, and history identity
    /// are retained; only layout, paint, links, and image placement change.
    pub fn reflow<F>(&self, page: &BrowserPage, fetcher: &F) -> BrowserPage
    where
        F: BrowserResourceFetcher,
    {
        self.reflow_with_visited(page, fetcher, &VisitedLinks::new())
    }

    pub fn reflow_with_visited<F>(
        &self,
        page: &BrowserPage,
        _fetcher: &F,
        visited_links: &VisitedLinks,
    ) -> BrowserPage
    where
        F: BrowserResourceFetcher,
    {
        self.reflow_retained_with_visited(page, visited_links)
    }

    /// Recompose from retained document and subresource state only.
    pub fn reflow_retained_with_visited(
        &self,
        page: &BrowserPage,
        visited_links: &VisitedLinks,
    ) -> BrowserPage {
        let (paint, image_failures, stylesheet_failures) = self.compose(
            &page.render_tree,
            &page.image_resources,
            &page.stylesheet_resources,
            visited_links,
        );
        let mut reflowed = page.clone();
        reflowed.paint = paint;
        reflowed.image_failures = image_failures;
        reflowed.stylesheet_failures = stylesheet_failures;
        reflowed
    }

    fn compose(
        &self,
        render_tree: &BrowserRenderTree,
        image_resources: &[BrowserImageResource],
        stylesheet_resources: &[BrowserStylesheetResource],
        visited_links: &VisitedLinks,
    ) -> (
        HtmlPaintOutput,
        Vec<HtmlImageResourceError>,
        Vec<BrowserStylesheetError>,
    ) {
        let (style_context, stylesheet_failures) = style_context_for_resources(
            self.theme,
            stylesheet_resources,
            self.viewport.width,
            self.viewport.height,
        );
        let style_context =
            style_context.with_image_intrinsics(image_resources.iter().filter_map(|resource| {
                match &resource.state {
                    BrowserImageResourceState::Ready(pixels) => Some((
                        resource.url.clone(),
                        f64::from(pixels.width),
                        f64::from(pixels.height),
                    )),
                    BrowserImageResourceState::Pending | BrowserImageResourceState::Failed(_) => {
                        None
                    }
                }
            }));
        let mut paint = html_render_tree_to_paint_with_style_context(
            render_tree,
            &style_context,
            &|url| visited_links.contains(url),
            self.viewport,
            self.measurer,
            self.shaper,
            self.metrics,
            self.resolver,
        );
        let image_resolution = resolve_scene_image_resources_incrementally(
            &paint.scene,
            &RetainedImageResolver(image_resources),
        );
        paint.scene = image_resolution.scene;
        (paint, image_resolution.failures, stylesheet_failures)
    }
}

fn stylesheet_resources_for_document(
    document: &BrowserDocument,
    document_url: &str,
    viewport_width: f64,
    viewport_height: f64,
) -> Vec<BrowserStylesheetResource> {
    let mut resources = document
        .stylesheets
        .iter()
        .map(|stylesheet| {
            let active = !stylesheet.disabled
                && !stylesheet.alternate
                && html_media_query_applies(
                    stylesheet.media.as_deref(),
                    viewport_width,
                    viewport_height,
                );
            let authored_url = stylesheet
                .resolved_href
                .as_deref()
                .or(stylesheet.href.as_deref());
            let url = authored_url.and_then(|href| resolve_subresource_url(document_url, href));
            let state = if !active {
                BrowserStylesheetResourceState::Inactive
            } else if let Some(source) = &stylesheet.text {
                match HtmlAuthorStylesheet::parse(source) {
                    Ok(_) => BrowserStylesheetResourceState::Ready(source.clone()),
                    Err(error) => {
                        BrowserStylesheetResourceState::Failed(BrowserStylesheetError::Parse {
                            url: None,
                            message: error.to_string(),
                        })
                    }
                }
            } else if url.is_some() {
                BrowserStylesheetResourceState::Pending
            } else {
                BrowserStylesheetResourceState::Inactive
            };
            BrowserStylesheetResource {
                base_url: url.clone().unwrap_or_else(|| document_url.to_string()),
                url,
                media: stylesheet.media.clone(),
                render_blocking: active && stylesheet.href.is_some(),
                imported_by: None,
                imports: Vec::new(),
                state,
            }
        })
        .collect::<Vec<_>>();
    let root_count = resources.len();
    for index in 0..root_count {
        let source = match &resources[index].state {
            BrowserStylesheetResourceState::Ready(source) => Some(source.clone()),
            _ => None,
        };
        if let Some(source) = source {
            complete_stylesheet_source(
                &mut resources,
                index,
                source,
                viewport_width,
                viewport_height,
            );
        }
    }
    resources
}

fn resolve_subresource_url(document_url: &str, resource_url: &str) -> Option<String> {
    Url::parse(document_url)
        .and_then(|base| base.resolve(resource_url))
        .map(|url| url.to_url_string())
        .ok()
        .or_else(|| resource_url.contains(':').then(|| resource_url.to_string()))
}

fn complete_stylesheet_source(
    resources: &mut Vec<BrowserStylesheetResource>,
    index: usize,
    source: String,
    viewport_width: f64,
    viewport_height: f64,
) {
    let parsed = match HtmlAuthorStylesheet::parse(&source) {
        Ok(parsed) => parsed,
        Err(error) => {
            let url = resources
                .get(index)
                .and_then(|resource| resource.url.clone());
            if let Some(resource) = resources.get_mut(index) {
                resource.state =
                    BrowserStylesheetResourceState::Failed(BrowserStylesheetError::Parse {
                        url,
                        message: error.to_string(),
                    });
            }
            return;
        }
    };
    let Some(parent_url) = resources
        .get(index)
        .map(|resource| resource.base_url.clone())
    else {
        return;
    };
    if let Some(resource) = resources.get_mut(index) {
        resource.state = BrowserStylesheetResourceState::Ready(source);
    }
    let mut imported_ordinals = Vec::new();
    for import in parsed.imports() {
        let resolved = resolve_subresource_url(&parent_url, &import.href);
        let active =
            html_media_query_applies(import.media.as_deref(), viewport_width, viewport_height);
        let state = if !active {
            BrowserStylesheetResourceState::Inactive
        } else if let Some(url) = resolved.as_deref() {
            if stylesheet_import_would_cycle(resources, index, url) {
                BrowserStylesheetResourceState::Failed(BrowserStylesheetError::ImportCycle {
                    url: url.to_string(),
                })
            } else {
                BrowserStylesheetResourceState::Pending
            }
        } else {
            BrowserStylesheetResourceState::Failed(BrowserStylesheetError::Fetch {
                url: import.href.clone(),
                message: "could not resolve imported stylesheet URL".into(),
            })
        };
        let ordinal = resources.len();
        resources.push(BrowserStylesheetResource {
            base_url: resolved.clone().unwrap_or_else(|| parent_url.clone()),
            url: resolved,
            media: import.media.clone(),
            render_blocking: active,
            imported_by: Some(index),
            imports: Vec::new(),
            state,
        });
        imported_ordinals.push(ordinal);
    }
    if let Some(resource) = resources.get_mut(index) {
        resource.imports = imported_ordinals;
    }
}

fn stylesheet_import_would_cycle(
    resources: &[BrowserStylesheetResource],
    parent: usize,
    imported_url: &str,
) -> bool {
    let mut cursor = Some(parent);
    while let Some(index) = cursor {
        let Some(resource) = resources.get(index) else {
            break;
        };
        if resource.url.as_deref() == Some(imported_url) {
            return true;
        }
        cursor = resource.imported_by;
    }
    false
}

fn active_stylesheet_source_count(resources: &[BrowserStylesheetResource]) -> usize {
    let mut count = 0;
    for index in resources
        .iter()
        .enumerate()
        .filter_map(|(index, resource)| resource.imported_by.is_none().then_some(index))
    {
        if !count_active_stylesheets(resources, index, &mut count) {
            break;
        }
    }
    count
}

fn count_active_stylesheets(
    resources: &[BrowserStylesheetResource],
    index: usize,
    count: &mut usize,
) -> bool {
    let Some(resource) = resources.get(index) else {
        return true;
    };
    if matches!(resource.state, BrowserStylesheetResourceState::Pending) {
        return false;
    }
    for imported in &resource.imports {
        if !count_active_stylesheets(resources, *imported, count) {
            return false;
        }
    }
    if matches!(resource.state, BrowserStylesheetResourceState::Ready(_)) {
        *count += 1;
    }
    true
}

fn style_context_for_resources(
    theme: &HtmlTheme,
    resources: &[BrowserStylesheetResource],
    viewport_width: f64,
    viewport_height: f64,
) -> (HtmlStyleContext, Vec<BrowserStylesheetError>) {
    let mut context =
        HtmlStyleContext::new(theme.clone()).with_viewport(viewport_width, viewport_height);
    let mut failures = Vec::new();
    for index in resources
        .iter()
        .enumerate()
        .filter_map(|(index, resource)| resource.imported_by.is_none().then_some(index))
    {
        if !append_stylesheet_context(
            resources,
            index,
            &mut context.author_stylesheets,
            &mut failures,
        ) {
            break;
        }
    }
    (context, failures)
}

fn append_stylesheet_context(
    resources: &[BrowserStylesheetResource],
    index: usize,
    stylesheets: &mut Vec<HtmlAuthorStylesheet>,
    failures: &mut Vec<BrowserStylesheetError>,
) -> bool {
    let Some(resource) = resources.get(index) else {
        return true;
    };
    if matches!(resource.state, BrowserStylesheetResourceState::Pending) {
        return false;
    }
    for imported in &resource.imports {
        if !append_stylesheet_context(resources, *imported, stylesheets, failures) {
            return false;
        }
    }
    match &resource.state {
        BrowserStylesheetResourceState::Ready(source) => {
            match HtmlAuthorStylesheet::parse(source) {
                Ok(stylesheet) => stylesheets.push(stylesheet),
                Err(error) => failures.push(BrowserStylesheetError::Parse {
                    url: resource.url.clone(),
                    message: error.to_string(),
                }),
            }
        }
        BrowserStylesheetResourceState::Failed(error) => failures.push(error.clone()),
        BrowserStylesheetResourceState::Pending => return false,
        BrowserStylesheetResourceState::Inactive => {}
    }
    true
}

fn image_resource_state(resources: &[BrowserImageResource], url: &str) -> HtmlImageResource {
    match resources.iter().find(|resource| resource.url == url) {
        Some(BrowserImageResource {
            state: BrowserImageResourceState::Ready(pixels),
            ..
        }) => HtmlImageResource::Ready(pixels.clone()),
        Some(BrowserImageResource {
            state: BrowserImageResourceState::Failed(error),
            ..
        }) => HtmlImageResource::Failed(error.clone()),
        _ => HtmlImageResource::Pending,
    }
}

fn fetch_and_decode_browser_image<F>(
    url: &str,
    fetcher: &F,
) -> Result<PixelContainer, HtmlImageResourceError>
where
    F: BrowserResourceFetcher,
{
    let response = fetcher
        .fetch(url)
        .map_err(|message| HtmlImageResourceError::Fetch {
            uri: url.to_string(),
            message,
        })?;
    if !is_success(response.status) {
        return Err(HtmlImageResourceError::Fetch {
            uri: url.to_string(),
            message: format!("HTTP status {}", response.status),
        });
    }
    decode_image_resource(url, FetchedImage::new(response.body, response.media_type))
}

fn fetch_browser_stylesheet<F>(url: &str, fetcher: &F) -> Result<String, BrowserStylesheetError>
where
    F: BrowserResourceFetcher,
{
    let response = fetcher
        .fetch(url)
        .map_err(|message| BrowserStylesheetError::Fetch {
            url: url.to_string(),
            message,
        })?;
    if !(200..300).contains(&response.status) {
        return Err(BrowserStylesheetError::HttpStatus {
            url: url.to_string(),
            status: response.status,
        });
    }
    if let Some(media_type) = response.media_type.as_deref() {
        let essence = media_type.split(';').next().unwrap_or_default().trim();
        if !essence.eq_ignore_ascii_case("text/css") {
            return Err(BrowserStylesheetError::UnsupportedMediaType {
                url: url.to_string(),
                media_type: media_type.to_string(),
            });
        }
    }
    Ok(String::from_utf8_lossy(&response.body).into_owned())
}

struct RetainedImageResolver<'a>(&'a [BrowserImageResource]);

impl HtmlImageResolver for RetainedImageResolver<'_> {
    fn resolve(&self, uri: &str) -> HtmlImageResource {
        image_resource_state(self.0, uri)
    }
}

fn ensure_success(response: &BrowserFetchResponse) -> Result<(), BrowserLoadError> {
    if is_success(response.status) {
        Ok(())
    } else {
        Err(BrowserLoadError::HttpStatus {
            url: response.final_url.clone(),
            status: response.status,
        })
    }
}

fn is_success(status: u16) -> bool {
    (200..300).contains(&status)
}

fn finite_non_negative(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn escape_html_text(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            character => escaped.push(character),
        }
    }
    escaped
}

fn ensure_html_media_type(response: &BrowserFetchResponse) -> Result<(), BrowserLoadError> {
    let Some(media_type) = response.media_type.as_deref() else {
        return Ok(());
    };
    let essence = media_type.split(';').next().unwrap_or("").trim();
    if essence.eq_ignore_ascii_case("text/html")
        || essence.eq_ignore_ascii_case("application/xhtml+xml")
    {
        Ok(())
    } else {
        Err(BrowserLoadError::UnsupportedMediaType {
            url: response.final_url.clone(),
            media_type: media_type.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use html_to_layout::mosaic_html_theme;
    use html_to_paint::HtmlPaintViewport;
    use image_codec_gif::encode_gif;
    use layout_ir::{FontSpec, MeasureResult};
    use paint_instructions::{ImageSrc, PaintInstruction, PixelContainer};
    use std::cell::RefCell;

    fn count_pixel_images(instructions: &[PaintInstruction]) -> usize {
        instructions
            .iter()
            .map(|instruction| match instruction {
                PaintInstruction::Image(image) if matches!(image.src, ImageSrc::Pixels(_)) => 1,
                PaintInstruction::Group(group) => count_pixel_images(&group.children),
                PaintInstruction::Layer(layer) => count_pixel_images(&layer.children),
                PaintInstruction::Clip(clip) => count_pixel_images(&clip.children),
                _ => 0,
            })
            .sum()
    }

    fn positioned_text_color(
        node: &layout_ir::PositionedNode,
        value: &str,
    ) -> Option<layout_ir::Color> {
        if let Some(layout_ir::Content::Text(text)) = &node.content {
            if text.value == value {
                return Some(text.color);
            }
        }
        node.children
            .iter()
            .find_map(|child| positioned_text_color(child, value))
    }

    fn positioned_by_id<'a>(
        node: &'a layout_ir::PositionedNode,
        id: &str,
    ) -> Option<&'a layout_ir::PositionedNode> {
        if node.id.as_deref() == Some(id) {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| positioned_by_id(child, id))
    }

    #[derive(Default)]
    struct RecordingScheduler(Vec<String>);

    impl BrowserSubresourceScheduler for RecordingScheduler {
        fn cancel(&mut self, request: &BrowserSubresourceRequest) {
            self.0.push(format!("cancel:{}", request.url));
        }

        fn request(&mut self, request: BrowserSubresourceRequest) {
            self.0.push(format!("request:{}", request.url));
        }
    }
    use text_interfaces::{
        Direction, FontQuery, FontResolutionError, Glyph, ShapeOptions, ShapedRun, ShapedText,
        ShapingError,
    };

    #[test]
    fn mosaic_bridge_event_decoder_owns_the_complete_event_vocabulary() {
        let cases = [
            ("onBack", None, BrowserChromeEvent::Back),
            ("onForward", None, BrowserChromeEvent::Forward),
            ("onHome", None, BrowserChromeEvent::Home),
            ("onReload", None, BrowserChromeEvent::Reload),
            ("onToggleBookmark", None, BrowserChromeEvent::ToggleBookmark),
            ("onCopyAddress", None, BrowserChromeEvent::CopyAddress),
            (
                "onOpenPageInNewWindow",
                None,
                BrowserChromeEvent::OpenPageInNewWindow,
            ),
            ("onSavePage", None, BrowserChromeEvent::SavePage),
            ("onPrintPage", None, BrowserChromeEvent::PrintPage),
            ("onSharePage", None, BrowserChromeEvent::SharePage),
            ("onPageInfo", None, BrowserChromeEvent::PageInfo),
            ("onPageInfoClose", None, BrowserChromeEvent::PageInfoClose),
            ("onZoomOut", None, BrowserChromeEvent::ZoomOut),
            ("onZoomReset", None, BrowserChromeEvent::ZoomReset),
            ("onZoomIn", None, BrowserChromeEvent::ZoomIn),
            ("onViewSource", None, BrowserChromeEvent::ViewSource),
            ("onViewSourceCopy", None, BrowserChromeEvent::ViewSourceCopy),
            (
                "onViewSourceClose",
                None,
                BrowserChromeEvent::ViewSourceClose,
            ),
            ("onFindOpen", None, BrowserChromeEvent::FindOpen),
            (
                "onFindChange",
                Some("needle"),
                BrowserChromeEvent::FindChange("needle".into()),
            ),
            ("onFindNext", None, BrowserChromeEvent::FindNext),
            ("onFindPrevious", None, BrowserChromeEvent::FindPrevious),
            ("onFindClose", None, BrowserChromeEvent::FindClose),
            (
                "onAddressChange",
                Some("https://example.test/"),
                BrowserChromeEvent::AddressChange("https://example.test/".into()),
            ),
            ("onNavigate", None, BrowserChromeEvent::Navigate),
        ];

        for (name, value, expected) in cases {
            let decoded = BrowserChromeEvent::from_mosaic_event(name, value)
                .unwrap_or_else(|error| panic!("decode {name}: {error:?}"));
            assert_eq!(decoded, expected);
            assert_eq!(decoded.mosaic_name(), name);
        }
        assert_eq!(
            BrowserChromeEvent::from_mosaic_event("onFindChange", None),
            Err(BrowserBridgeEventError::MissingValue)
        );
        assert_eq!(
            BrowserChromeEvent::from_mosaic_event("onAddressChange", None),
            Err(BrowserBridgeEventError::MissingValue)
        );
        assert_eq!(
            BrowserChromeEvent::from_mosaic_event("onUnknown", Some("ignored")),
            Err(BrowserBridgeEventError::UnknownEvent)
        );
    }

    #[test]
    fn native_bridge_effect_json_is_stable_for_every_effect() {
        let cases = [
            (
                BrowserHostEffect::OpenAuxiliaryDocument(BrowserAuxiliaryDocument {
                    kind: BrowserAuxiliaryDocumentKind::ViewSource,
                    address: "view-source:https://example.test/".into(),
                    title: "Source: Example".into(),
                    html: "<pre>\"source\"</pre>".into(),
                }),
                r#"{"type":"open-auxiliary-document","document":{"kind":"view-source","address":"view-source:https://example.test/","title":"Source: Example","html":"<pre>\"source\"</pre>"}}"#,
            ),
            (
                BrowserHostEffect::OpenBrowsingContext(BrowserBrowsingContextRequest {
                    target: BrowserBrowsingContextTarget::Named("reports".into()),
                    request: BrowserFetchRequest {
                        method: BrowserFetchMethod::Post,
                        url: "https://example.test/report".into(),
                        content_type: Some("application/x-www-form-urlencoded".into()),
                        body: vec![97, 61, 49],
                    },
                    noopener: true,
                    noreferrer: false,
                }),
                r#"{"type":"open-browsing-context","target":"reports","request":{"url":"https://example.test/report","method":"POST","contentType":"application/x-www-form-urlencoded","body":[97,61,49]},"noopener":true,"noreferrer":false}"#,
            ),
            (
                BrowserHostEffect::Download(BrowserDownloadRequest {
                    request: BrowserFetchRequest::get("https://example.test/report.pdf"),
                    suggested_filename: Some("report.pdf".into()),
                }),
                r#"{"type":"download","request":{"url":"https://example.test/report.pdf","method":"GET","contentType":null,"body":[]},"suggestedFilename":"report.pdf"}"#,
            ),
            (
                BrowserHostEffect::Print(BrowserPrintRequest {
                    address: "https://example.test/".into(),
                    title: "Example".into(),
                }),
                r#"{"type":"print","address":"https://example.test/","title":"Example"}"#,
            ),
            (
                BrowserHostEffect::Share(BrowserShareRequest {
                    address: "https://example.test/".into(),
                    title: "Example".into(),
                }),
                r#"{"type":"share","address":"https://example.test/","title":"Example"}"#,
            ),
            (
                BrowserHostEffect::PageInfo(BrowserPageInfoRequest {
                    requested_address: "https://example.test/start".into(),
                    address: "https://example.test/final".into(),
                    title: "Example".into(),
                    status: 200,
                    image_resource_count: 3,
                    image_failure_count: 1,
                    stylesheet_resource_count: 2,
                    stylesheet_failure_count: 0,
                }),
                r#"{"type":"page-info","requestedAddress":"https://example.test/start","address":"https://example.test/final","title":"Example","status":200,"imageResourceCount":3,"imageFailureCount":1,"stylesheetResourceCount":2,"stylesheetFailureCount":0}"#,
            ),
            (
                BrowserHostEffect::WriteClipboard("quoted \"line\"\nnext".into()),
                r#"{"type":"write-clipboard","text":"quoted \"line\"\nnext"}"#,
            ),
            (
                BrowserHostEffect::CancelSubresources(vec![BrowserSubresourceRequest {
                    navigation_id: 7,
                    kind: BrowserSubresourceKind::Image,
                    ordinal: 2,
                    url: "https://example.test/image.png".into(),
                }]),
                r#"{"type":"cancel-subresources","requests":[{"navigationId":7,"kind":"image","ordinal":2,"url":"https://example.test/image.png"}]}"#,
            ),
        ];

        for (effect, expected) in cases {
            assert_eq!(effect.to_bridge_json(), expected);
        }
    }

    #[test]
    fn native_bridge_response_serializes_every_prop_and_optional_envelope() {
        let props = BrowserChromeProps {
            address: "https://example.test/\"draft\"".into(),
            page_title: "Line\nTitle".into(),
            status_text: "Ready\tsoon".into(),
            back_disabled: true,
            forward_disabled: false,
            stop_disabled: false,
            bookmark_label: "Remove \"bookmark\"".into(),
            bookmark_disabled: false,
            bookmarks_label: "Bookmarks (2)".into(),
            bookmarks_disabled: false,
            bookmarks_open: true,
            bookmarks_position: "2 of 2".into(),
            bookmarks_title: "Second".into(),
            bookmarks_address: "https://example.test/second".into(),
            bookmarks_previous_disabled: false,
            bookmarks_next_disabled: false,
            bookmarks_navigate_disabled: false,
            history_label: "History (3)".into(),
            history_disabled: false,
            history_open: true,
            history_position: "2 of 3".into(),
            history_title: "History entry".into(),
            history_address: "https://example.test/history".into(),
            history_previous_disabled: false,
            history_next_disabled: false,
            history_navigate_disabled: false,
            copy_address_disabled: true,
            open_page_disabled: false,
            save_page_disabled: true,
            print_page_disabled: false,
            share_page_disabled: true,
            page_info_disabled: false,
            page_info_open: true,
            page_info_title: "Example".into(),
            page_info_address: "https://example.test/final".into(),
            page_info_requested_address: "https://example.test/start".into(),
            page_info_status: "HTTP 200".into(),
            page_info_resources: "Images: 3 (1 failed)  Stylesheets: 2 (0 failed)".into(),
            zoom_label: "125%".into(),
            zoom_out_disabled: true,
            zoom_reset_disabled: false,
            zoom_in_disabled: true,
            view_source_disabled: false,
            view_source_open: true,
            view_source_title: "Source: Example".into(),
            view_source_address: "https://example.test/final".into(),
            view_source_content: "<p>source</p>\n".into(),
            find_open: true,
            find_query: "a\\b".into(),
            find_result_label: "1 of 2".into(),
            find_disabled: false,
            navigation_disabled: true,
        };
        let effect = BrowserHostEffect::WriteClipboard("copy\u{1}".into());

        assert_eq!(
            browser_bridge_response_json(&props, Some(&effect), Some("bad\nrequest")),
            r#"{"props":{"address":"https://example.test/\"draft\"","page-title":"Line\nTitle","status-text":"Ready\tsoon","back-disabled":true,"forward-disabled":false,"stop-disabled":false,"bookmark-label":"Remove \"bookmark\"","bookmark-disabled":false,"bookmarks-label":"Bookmarks (2)","bookmarks-disabled":false,"bookmarks-open":true,"bookmarks-position":"2 of 2","bookmarks-title":"Second","bookmarks-address":"https://example.test/second","bookmarks-previous-disabled":false,"bookmarks-next-disabled":false,"bookmarks-navigate-disabled":false,"history-label":"History (3)","history-disabled":false,"history-open":true,"history-position":"2 of 3","history-title":"History entry","history-address":"https://example.test/history","history-previous-disabled":false,"history-next-disabled":false,"history-navigate-disabled":false,"copy-address-disabled":true,"open-page-disabled":false,"save-page-disabled":true,"print-page-disabled":false,"share-page-disabled":true,"page-info-disabled":false,"page-info-open":true,"page-info-title":"Example","page-info-address":"https://example.test/final","page-info-requested-address":"https://example.test/start","page-info-status":"HTTP 200","page-info-resources":"Images: 3 (1 failed)  Stylesheets: 2 (0 failed)","zoom-label":"125%","zoom-out-disabled":true,"zoom-reset-disabled":false,"zoom-in-disabled":true,"view-source-disabled":false,"view-source-open":true,"view-source-title":"Source: Example","view-source-address":"https://example.test/final","view-source-content":"<p>source</p>\n","find-open":true,"find-query":"a\\b","find-result-label":"1 of 2","find-disabled":false,"navigation-disabled":true},"effect":{"type":"write-clipboard","text":"copy\u0001"},"error":"bad\nrequest"}"#
        );
    }

    #[test]
    fn navigation_history_matches_back_forward_home_and_reload_model() {
        let mut history =
            NavigationHistory::with_current("http://home.test/", "http://example.test/a");
        history.navigate("http://example.test/b");
        history.navigate("http://example.test/c");

        assert_eq!(history.back(), Some("http://example.test/b"));
        assert_eq!(history.forward_stack(), &["http://example.test/c"]);
        assert_eq!(history.forward(), Some("http://example.test/c"));
        assert_eq!(history.reload(), Some("http://example.test/c"));

        history.back();
        history.navigate("http://example.test/d");
        assert!(history.forward_stack().is_empty());
        assert_eq!(history.home(), "http://home.test/");
        assert_eq!(
            history.replace_current("http://home.test/index.html"),
            Some("http://home.test/index.html")
        );
    }

    #[test]
    fn mosaic_chrome_reduces_events_and_projects_session_state() {
        let home_url = "http://home.test/";
        let page_url = "http://example.test/guide";
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<title> Venture Guide </title><p>Ready</p>".to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(220.0, 100.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(home_url, 40.0);
        let mut chrome = BrowserChromeController::new(&session);

        assert_eq!(chrome.address_draft(), home_url);
        assert_eq!(
            chrome.props(&session, "Ready", false),
            BrowserChromeProps {
                address: home_url.into(),
                page_title: String::new(),
                status_text: "Ready".into(),
                back_disabled: true,
                forward_disabled: true,
                stop_disabled: true,
                bookmark_label: "Bookmark".into(),
                bookmark_disabled: true,
                bookmarks_label: "Bookmarks (0)".into(),
                bookmarks_disabled: true,
                bookmarks_open: false,
                bookmarks_position: String::new(),
                bookmarks_title: String::new(),
                bookmarks_address: String::new(),
                bookmarks_previous_disabled: true,
                bookmarks_next_disabled: true,
                bookmarks_navigate_disabled: true,
                history_label: "History (0)".into(),
                history_disabled: true,
                history_open: false,
                history_position: String::new(),
                history_title: String::new(),
                history_address: String::new(),
                history_previous_disabled: true,
                history_next_disabled: true,
                history_navigate_disabled: true,
                copy_address_disabled: true,
                open_page_disabled: true,
                save_page_disabled: true,
                print_page_disabled: true,
                share_page_disabled: true,
                page_info_disabled: true,
                page_info_open: false,
                page_info_title: String::new(),
                page_info_address: String::new(),
                page_info_requested_address: String::new(),
                page_info_status: String::new(),
                page_info_resources: String::new(),
                zoom_label: "100%".into(),
                zoom_out_disabled: true,
                zoom_reset_disabled: true,
                zoom_in_disabled: true,
                view_source_disabled: true,
                view_source_open: false,
                view_source_title: String::new(),
                view_source_address: String::new(),
                view_source_content: String::new(),
                find_open: false,
                find_query: String::new(),
                find_result_label: String::new(),
                find_disabled: true,
                navigation_disabled: false,
            }
        );
        assert_eq!(
            chrome.handle_event(BrowserChromeEvent::Back, &session, false),
            None
        );
        assert_eq!(
            chrome.handle_event(BrowserChromeEvent::Reload, &session, false),
            None
        );

        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .expect("home should load")
            .expect("home should create a viewport");
        chrome.synchronize(&session);

        assert_eq!(
            chrome.handle_event(
                BrowserChromeEvent::AddressChange(format!("  {page_url}  ")),
                &session,
                false,
            ),
            None
        );
        let action = chrome
            .handle_event(BrowserChromeEvent::Navigate, &session, false)
            .expect("non-empty address should navigate");
        assert_eq!(
            action,
            BrowserChromeAction::Navigate(BrowserNavigation::Navigate(page_url.into()))
        );
        let BrowserChromeAction::Navigate(navigation) = action else {
            unreachable!("Navigate should reduce to navigation")
        };
        session
            .execute(navigation, &pipeline, &fetcher)
            .expect("chrome navigation should load")
            .expect("chrome navigation should create a viewport");
        chrome.synchronize(&session);

        assert_eq!(
            chrome.props(&session, "Status: 200", false),
            BrowserChromeProps {
                address: page_url.into(),
                page_title: "Venture Guide".into(),
                status_text: "Status: 200".into(),
                back_disabled: false,
                forward_disabled: true,
                stop_disabled: true,
                bookmark_label: "Bookmark".into(),
                bookmark_disabled: false,
                bookmarks_label: "Bookmarks (0)".into(),
                bookmarks_disabled: true,
                bookmarks_open: false,
                bookmarks_position: String::new(),
                bookmarks_title: String::new(),
                bookmarks_address: String::new(),
                bookmarks_previous_disabled: true,
                bookmarks_next_disabled: true,
                bookmarks_navigate_disabled: true,
                history_label: "History (2)".into(),
                history_disabled: false,
                history_open: false,
                history_position: "2 of 2".into(),
                history_title: "Venture Guide".into(),
                history_address: page_url.into(),
                history_previous_disabled: false,
                history_next_disabled: false,
                history_navigate_disabled: true,
                copy_address_disabled: false,
                open_page_disabled: false,
                save_page_disabled: false,
                print_page_disabled: false,
                share_page_disabled: false,
                page_info_disabled: false,
                page_info_open: false,
                page_info_title: String::new(),
                page_info_address: String::new(),
                page_info_requested_address: String::new(),
                page_info_status: String::new(),
                page_info_resources: String::new(),
                zoom_label: "100%".into(),
                zoom_out_disabled: false,
                zoom_reset_disabled: true,
                zoom_in_disabled: false,
                view_source_disabled: false,
                view_source_open: false,
                view_source_title: String::new(),
                view_source_address: String::new(),
                view_source_content: String::new(),
                find_open: false,
                find_query: String::new(),
                find_result_label: String::new(),
                find_disabled: false,
                navigation_disabled: false,
            }
        );
        assert_eq!(
            chrome.handle_event(BrowserChromeEvent::Back, &session, false),
            Some(BrowserChromeAction::Navigate(BrowserNavigation::Back))
        );

        chrome.handle_event(
            BrowserChromeEvent::AddressChange("http://draft.test/".into()),
            &session,
            false,
        );
        chrome.handle_event(
            BrowserChromeEvent::AddressChange("ignored while loading".into()),
            &session,
            true,
        );
        assert_eq!(chrome.address_draft(), "http://draft.test/");
        let disabled = chrome.props(&session, "Loading", true);
        assert!(disabled.back_disabled);
        assert!(disabled.forward_disabled);
        assert!(disabled.bookmark_disabled);
        assert!(disabled.copy_address_disabled);
        assert!(disabled.open_page_disabled);
        assert!(disabled.save_page_disabled);
        assert!(disabled.print_page_disabled);
        assert!(disabled.share_page_disabled);
        assert!(disabled.page_info_disabled);
        assert!(disabled.view_source_disabled);
        assert!(disabled.find_disabled);
        assert!(disabled.navigation_disabled);
    }

    #[test]
    fn shared_find_session_matches_wraps_scrolls_and_paints_without_host_policy() {
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<p>Venture first</p><div style='height: 180px'></div><p>venture second</p><p>Cross <strong>inline</strong> phrase</p><p>Cross</p><p>block</p>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(220.0, 100.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/", 60.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        assert!(session.open_find());
        assert!(!session.open_find());
        assert!(session.find_in_page("VENTURE"));
        assert_eq!(
            session.find_state(),
            &BrowserFindState {
                open: true,
                query: "VENTURE".into(),
                match_count: 2,
                active_match: Some(0),
                wrapped: false,
                truncated: false,
            }
        );
        assert_eq!(session.find_state().result_label(), "1 of 2");
        assert_eq!(find_overlay_count(session.viewport().unwrap()), 2);

        assert!(session.find_next());
        assert_eq!(session.find_state().result_label(), "2 of 2");
        assert!(session.scroll_metrics().unwrap().offset_y > 0.0);
        assert!(session.find_next());
        assert_eq!(session.find_state().active_match, Some(0));
        assert!(session.find_state().wrapped);

        assert!(session.close_find());
        assert_eq!(session.find_state(), &BrowserFindState::default());
        assert!(!session.close_find());
        assert_eq!(find_overlay_count(session.viewport().unwrap()), 0);

        assert!(session.find_in_page("cross inline phrase"));
        assert_eq!(session.find_state().match_count, 1);
        assert_eq!(
            find_overlay_fragment_count(session.viewport().unwrap(), 0),
            3
        );
        assert!(session.find_in_page("cross block"));
        assert_eq!(session.find_state().match_count, 0);

        let many = format!("<p>{}</p>", "match ".repeat(MAX_FIND_MATCHES + 1));
        let many_fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                many.as_bytes().to_vec(),
            ))
        };
        session
            .execute(
                BrowserNavigation::Navigate("http://example.test/many".into()),
                &pipeline,
                &many_fetcher,
            )
            .unwrap();
        assert!(session.find_in_page("match"));
        assert_eq!(session.find_state().match_count, MAX_FIND_MATCHES);
        assert!(session.find_state().truncated);
        assert_eq!(session.find_diagnostics()[0].code, "find-match-limit");
    }

    fn find_overlay_count(viewport: &BrowserViewport) -> usize {
        viewport
            .page()
            .paint
            .scene
            .instructions
            .iter()
            .filter(|instruction| {
                matches!(instruction,
                    PaintInstruction::Group(group)
                        if group.base.id.as_deref().is_some_and(|id| id.starts_with(FIND_OVERLAY_PREFIX)))
            })
            .count()
    }

    fn find_overlay_fragment_count(viewport: &BrowserViewport, index: usize) -> usize {
        let id = format!("{FIND_OVERLAY_PREFIX}{index}");
        viewport
            .page()
            .paint
            .scene
            .instructions
            .iter()
            .find_map(|instruction| match instruction {
                PaintInstruction::Group(group) if group.base.id.as_deref() == Some(&id) => {
                    Some(group.children.len())
                }
                _ => None,
            })
            .unwrap_or(0)
    }

    #[test]
    fn mosaic_chrome_event_names_match_the_generated_bridge_contract() {
        let events = [
            BrowserChromeEvent::Back,
            BrowserChromeEvent::Forward,
            BrowserChromeEvent::Home,
            BrowserChromeEvent::Reload,
            BrowserChromeEvent::Stop,
            BrowserChromeEvent::ToggleBookmark,
            BrowserChromeEvent::BookmarksOpen,
            BrowserChromeEvent::BookmarksPrevious,
            BrowserChromeEvent::BookmarksNext,
            BrowserChromeEvent::BookmarksNavigate,
            BrowserChromeEvent::BookmarksClose,
            BrowserChromeEvent::HistoryOpen,
            BrowserChromeEvent::HistoryPrevious,
            BrowserChromeEvent::HistoryNext,
            BrowserChromeEvent::HistoryNavigate,
            BrowserChromeEvent::HistoryClose,
            BrowserChromeEvent::CopyAddress,
            BrowserChromeEvent::OpenPageInNewWindow,
            BrowserChromeEvent::SavePage,
            BrowserChromeEvent::PrintPage,
            BrowserChromeEvent::SharePage,
            BrowserChromeEvent::PageInfo,
            BrowserChromeEvent::PageInfoClose,
            BrowserChromeEvent::ZoomOut,
            BrowserChromeEvent::ZoomReset,
            BrowserChromeEvent::ZoomIn,
            BrowserChromeEvent::ViewSource,
            BrowserChromeEvent::ViewSourceCopy,
            BrowserChromeEvent::ViewSourceClose,
            BrowserChromeEvent::FindOpen,
            BrowserChromeEvent::FindChange(String::new()),
            BrowserChromeEvent::FindNext,
            BrowserChromeEvent::FindPrevious,
            BrowserChromeEvent::FindClose,
            BrowserChromeEvent::AddressChange(String::new()),
            BrowserChromeEvent::Navigate,
        ];
        assert_eq!(
            events.map(|event| event.mosaic_name()),
            VENTURE_CHROME_EVENT_NAMES
        );
    }

    #[test]
    fn page_zoom_is_bounded_and_maps_physical_surfaces_to_logical_layout() {
        let mut session = BrowserSession::new("http://example.test/", 180.0);
        assert_eq!(
            session.paint_viewport(320.0, 180.0),
            HtmlPaintViewport::new(320.0, 180.0, 1.0)
        );
        for _ in 0..8 {
            session.zoom_out();
        }
        assert_eq!(session.zoom_percent(), 50);
        assert!(!session.can_zoom_out());
        assert_eq!(
            session.paint_viewport(320.0, 180.0),
            HtmlPaintViewport::new(640.0, 360.0, 0.5)
        );
        for _ in 0..8 {
            session.zoom_in();
        }
        assert_eq!(session.zoom_percent(), 200);
        assert!(!session.can_zoom_in());
        assert_eq!(
            session.paint_viewport(320.0, 180.0),
            HtmlPaintViewport::new(160.0, 90.0, 2.0)
        );
        assert!(session.reset_zoom());
        assert!(!session.reset_zoom());
    }

    #[test]
    fn shared_host_controller_keeps_native_adapter_behavior_in_one_state_machine() {
        let home_url = "http://example.test/";
        let next_url = "http://example.test/next";
        let fetcher = |url: &str| match url {
            "http://example.test/" => Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<title>Home</title><p><a href='/next'>Next</a></p>".to_vec(),
            )),
            "http://example.test/next" => Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                format!(
                    "<title>Next</title>{}",
                    (0..40)
                        .map(|index| format!("<p>Scrollable row {index}</p>"))
                        .collect::<String>()
                )
                .into_bytes(),
            )),
            _ => Err("offline".to_string()),
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(220.0, 80.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(home_url, 40.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .expect("home should load");
        let mut host = BrowserHostController::new(session);
        let mut bookmarks = MemoryBookmarkRepository::default();

        assert_eq!(host.props().page_title, "Home");
        let link = host.session().viewport().unwrap().page().paint.links[0].clone();
        assert!(host.update_hover(link.x + 1.0, link.y + 1.0));
        assert_eq!(host.props().status_text, next_url);
        assert!(host
            .activate_link(link.x + 1.0, link.y + 1.0, |session, navigation| {
                Ok(session.execute(navigation, &pipeline, &fetcher)?.is_some())
            })
            .expect("link should load"));
        assert_eq!(host.props().page_title, "Next");
        assert_eq!(host.props().address, next_url);
        assert!(host.scroll_by(40.0));
        assert!(host.scroll_metrics().unwrap().offset_y > 0.0);

        assert!(!host
            .handle_event(
                BrowserChromeEvent::AddressChange("http://missing.test/".into()),
                &mut bookmarks,
                |_, _| unreachable!("address edits do not execute navigation"),
            )
            .unwrap());
        let error = host
            .handle_event(
                BrowserChromeEvent::Navigate,
                &mut bookmarks,
                |session, navigation| {
                    Ok(session.execute(navigation, &pipeline, &fetcher)?.is_some())
                },
            )
            .expect_err("missing page should fail transactionally");
        assert!(matches!(
            error,
            BrowserCommandError::Load(BrowserLoadError::Fetch { .. })
        ));
        assert_eq!(host.session().history().current_url(), Some(next_url));
        assert_eq!(host.props().address, "http://missing.test/");
        assert!(host.props().status_text.starts_with("Load failed:"));
    }

    #[test]
    fn view_source_emits_a_network_free_preformatted_auxiliary_document() {
        let url = "http://example.test/source?mode=raw&lang=html";
        let raw_source = "<title>Source test</title>\n<pre>&lt;already escaped&gt;</pre>\n<p data-note=\"'quoted'\">Ready & waiting</p>";
        let fetcher = |requested: &str| {
            Ok(BrowserFetchResponse::new(
                requested,
                200,
                Some("text/html".into()),
                raw_source.as_bytes().to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(640.0, 480.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(url, 480.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        let mut host = BrowserHostController::new(session);
        let mut bookmarks = MemoryBookmarkRepository::default();

        host.handle_event_with_effect(
            BrowserChromeEvent::AddressChange("http://draft.test/not-committed".into()),
            &mut bookmarks,
            |_, _| unreachable!("editing the address draft must not navigate"),
        )
        .unwrap();

        let copied = host
            .handle_event_with_effect(BrowserChromeEvent::CopyAddress, &mut bookmarks, |_, _| {
                unreachable!("copy address must not navigate or refetch")
            })
            .unwrap();
        assert!(!copied.changed);
        assert_eq!(
            copied.effect,
            Some(BrowserHostEffect::WriteClipboard(url.to_string()))
        );
        assert_eq!(host.props().status_text, "Page address copied");

        let opened = host
            .handle_event_with_effect(
                BrowserChromeEvent::OpenPageInNewWindow,
                &mut bookmarks,
                |_, _| unreachable!("open page must not navigate or refetch the current context"),
            )
            .unwrap();
        assert!(!opened.changed);
        assert_eq!(
            opened.effect,
            Some(BrowserHostEffect::OpenBrowsingContext(
                BrowserBrowsingContextRequest {
                    target: BrowserBrowsingContextTarget::Blank,
                    request: BrowserFetchRequest::get(url),
                    noopener: true,
                    noreferrer: false,
                }
            ))
        );
        assert_eq!(host.props().status_text, "New window requested");

        let saved = host
            .handle_event_with_effect(BrowserChromeEvent::SavePage, &mut bookmarks, |_, _| {
                unreachable!("save page must not navigate or refetch the current context")
            })
            .unwrap();
        assert!(!saved.changed);
        assert_eq!(
            saved.effect,
            Some(BrowserHostEffect::Download(BrowserDownloadRequest {
                request: BrowserFetchRequest::get(url),
                suggested_filename: None,
            }))
        );
        assert_eq!(host.props().status_text, "Page download requested");

        let printed = host
            .handle_event_with_effect(BrowserChromeEvent::PrintPage, &mut bookmarks, |_, _| {
                unreachable!("print page must not navigate or refetch the current context")
            })
            .unwrap();
        assert!(!printed.changed);
        assert_eq!(
            printed.effect,
            Some(BrowserHostEffect::Print(BrowserPrintRequest {
                address: url.to_string(),
                title: "Source test".to_string(),
            }))
        );
        assert_eq!(host.props().status_text, "Print dialog requested");

        let shared = host
            .handle_event_with_effect(BrowserChromeEvent::SharePage, &mut bookmarks, |_, _| {
                unreachable!("share page must not navigate or refetch the current context")
            })
            .unwrap();
        assert!(!shared.changed);
        assert_eq!(
            shared.effect,
            Some(BrowserHostEffect::Share(BrowserShareRequest {
                address: url.to_string(),
                title: "Source test".to_string(),
            }))
        );
        assert_eq!(host.props().status_text, "Share sheet requested");

        let page_info = host
            .handle_event_with_effect(BrowserChromeEvent::PageInfo, &mut bookmarks, |_, _| {
                unreachable!("page info must not navigate or refetch the current context")
            })
            .unwrap();
        assert!(page_info.changed);
        assert_eq!(
            page_info.effect,
            Some(BrowserHostEffect::PageInfo(BrowserPageInfoRequest {
                requested_address: url.to_string(),
                address: url.to_string(),
                title: "Source test".to_string(),
                status: 200,
                image_resource_count: 0,
                image_failure_count: 0,
                stylesheet_resource_count: 0,
                stylesheet_failure_count: 0,
            }))
        );
        let info_props = host.props();
        assert_eq!(info_props.status_text, "Page information shown");
        assert!(info_props.page_info_open);
        assert_eq!(info_props.page_info_title, "Source test");
        assert_eq!(info_props.page_info_address, url);
        assert_eq!(info_props.page_info_requested_address, url);
        assert_eq!(info_props.page_info_status, "HTTP 200");
        assert_eq!(
            info_props.page_info_resources,
            "Images: 0 (0 failed)  Stylesheets: 0 (0 failed)"
        );

        let closed = host
            .handle_event_with_effect(BrowserChromeEvent::PageInfoClose, &mut bookmarks, |_, _| {
                unreachable!("closing page info must not navigate")
            })
            .unwrap();
        assert_eq!(closed, BrowserHostEventOutcome::changed(true));
        assert!(!host.props().page_info_open);
        assert_eq!(host.props().status_text, "Ready");

        let zoomed = host
            .handle_event_with_effect(BrowserChromeEvent::ZoomIn, &mut bookmarks, |_, _| {
                unreachable!("zoom must reflow retained content without navigation")
            })
            .unwrap();
        assert!(zoomed.changed);
        assert!(zoomed.page_reflow_required);
        assert_eq!(host.session().zoom_percent(), 125);
        assert_eq!(host.props().zoom_label, "125%");
        assert!(!host.props().zoom_reset_disabled);
        assert_eq!(
            host.session().paint_viewport(320.0, 180.0),
            HtmlPaintViewport::new(256.0, 144.0, 1.25)
        );

        let reset = host
            .handle_event_with_effect(BrowserChromeEvent::ZoomReset, &mut bookmarks, |_, _| {
                unreachable!("zoom reset must not navigate")
            })
            .unwrap();
        assert!(reset.page_reflow_required);
        assert_eq!(host.session().zoom_percent(), 100);

        let outcome = host
            .handle_event_with_effect(BrowserChromeEvent::ViewSource, &mut bookmarks, |_, _| {
                unreachable!("view source must not navigate or refetch")
            })
            .unwrap();
        assert!(outcome.changed);
        let BrowserHostEffect::OpenAuxiliaryDocument(auxiliary) = outcome.effect.unwrap() else {
            panic!("view source must produce an auxiliary document");
        };
        assert_eq!(auxiliary.kind, BrowserAuxiliaryDocumentKind::ViewSource);
        assert_eq!(
            auxiliary.address,
            "view-source:http://example.test/source?mode=raw&lang=html"
        );
        assert_eq!(auxiliary.title, format!("Source: {url}"));
        assert!(auxiliary.html.contains("<body><pre>"));
        assert!(auxiliary
            .html
            .contains("&lt;title&gt;Source test&lt;/title&gt;"));
        assert!(auxiliary.html.contains("&amp;lt;already escaped&amp;gt;"));
        let source_props = host.props();
        assert_eq!(source_props.status_text, "Page source shown");
        assert!(source_props.view_source_open);
        assert_eq!(source_props.view_source_title, format!("Source: {url}"));
        assert_eq!(source_props.view_source_address, url);
        assert_eq!(source_props.view_source_content, raw_source);

        let source_page = pipeline.compose_auxiliary_document(&auxiliary).unwrap();
        assert_eq!(source_page.final_url, auxiliary.address);
        assert_eq!(
            source_page.document.title.as_deref(),
            Some(auxiliary.title.as_str())
        );
        assert_eq!(
            source_page.document.body_text,
            raw_source.replace('\n', " ")
        );
        assert!(source_page.image_failures.is_empty());
        assert_eq!(host.session().history().current_url(), Some(url));
        assert_eq!(host.session().viewport().unwrap().page().source, raw_source);

        let copied = host
            .handle_event_with_effect(
                BrowserChromeEvent::ViewSourceCopy,
                &mut bookmarks,
                |_, _| unreachable!("copying source must not navigate"),
            )
            .unwrap();
        assert_eq!(
            copied,
            BrowserHostEventOutcome::effect(BrowserHostEffect::WriteClipboard(raw_source.into()))
        );
        assert!(host.props().view_source_open);
        assert_eq!(host.props().status_text, "Page source copied");

        let closed = host
            .handle_event_with_effect(
                BrowserChromeEvent::ViewSourceClose,
                &mut bookmarks,
                |_, _| unreachable!("closing source must not navigate"),
            )
            .unwrap();
        assert_eq!(closed, BrowserHostEventOutcome::changed(true));
        assert!(!host.props().view_source_open);
        assert_eq!(host.props().status_text, "Ready");
    }

    #[test]
    fn bookmark_command_persists_before_chrome_state_changes() {
        let url = "http://example.test/guide#chapter";
        let fetcher = |requested: &str| {
            Ok(BrowserFetchResponse::new(
                requested,
                200,
                Some("text/html".into()),
                b"<title>Guide chapter</title><p>Ready</p>".to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(220.0, 80.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(url, 40.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        let mut host = BrowserHostController::new(session);
        let mut repository = MemoryBookmarkRepository::default();

        assert_eq!(host.props().bookmark_label, "Bookmark");
        assert!(host
            .handle_event(
                BrowserChromeEvent::ToggleBookmark,
                &mut repository,
                |_, _| unreachable!("bookmark action does not navigate"),
            )
            .unwrap());
        assert_eq!(host.props().bookmark_label, "Remove Bookmark");
        assert_eq!(repository.stored().entries()[0].title(), "Guide chapter");
        assert_eq!(repository.stored().entries()[0].url().as_str(), url);

        repository.fail_saves_with("disk full");
        let error = host
            .handle_event(
                BrowserChromeEvent::ToggleBookmark,
                &mut repository,
                |_, _| unreachable!("bookmark action does not navigate"),
            )
            .unwrap_err();
        assert!(matches!(error, BrowserCommandError::Bookmark(_)));
        assert_eq!(host.props().bookmark_label, "Remove Bookmark");
        assert!(host.props().status_text.starts_with("Bookmark failed:"));
    }

    #[test]
    fn bookmark_catalog_wraps_and_opens_the_selected_entry() {
        let first = "https://example.test/first";
        let second = "https://example.test/second";
        let mut session = BrowserSession::new("https://example.test/", 40.0);
        session.replace_bookmarks(
            BookmarkCatalog::from_entries(vec![
                Bookmark::new(first, "First").unwrap(),
                Bookmark::new(second, "Second").unwrap(),
            ])
            .unwrap(),
        );
        let mut host = BrowserHostController::new(session);
        let mut repository = MemoryBookmarkRepository::default();

        assert_eq!(host.props().bookmarks_label, "Bookmarks (2)");
        assert!(!host.props().bookmarks_disabled);
        assert!(host
            .handle_event(
                BrowserChromeEvent::BookmarksOpen,
                &mut repository,
                |_, _| { unreachable!("opening bookmarks must not navigate") }
            )
            .unwrap());
        assert!(host.props().bookmarks_open);
        assert_eq!(host.props().bookmarks_position, "1 of 2");
        assert_eq!(host.props().bookmarks_title, "First");

        host.handle_event(
            BrowserChromeEvent::BookmarksPrevious,
            &mut repository,
            |_, _| unreachable!("browsing bookmarks must not navigate"),
        )
        .unwrap();
        assert_eq!(host.props().bookmarks_position, "2 of 2");
        assert_eq!(host.props().bookmarks_address, second);

        host.handle_event(
            BrowserChromeEvent::BookmarksNext,
            &mut repository,
            |_, _| unreachable!("browsing bookmarks must not navigate"),
        )
        .unwrap();
        assert_eq!(host.props().bookmarks_position, "1 of 2");
        host.handle_event(
            BrowserChromeEvent::BookmarksNext,
            &mut repository,
            |_, _| unreachable!("browsing bookmarks must not navigate"),
        )
        .unwrap();

        let opened = RefCell::new(None);
        assert!(host
            .handle_event(
                BrowserChromeEvent::BookmarksNavigate,
                &mut repository,
                |_, navigation| {
                    opened.replace(Some(navigation));
                    Ok(true)
                },
            )
            .unwrap());
        assert_eq!(
            opened.into_inner(),
            Some(BrowserNavigation::Navigate(second.into()))
        );
        assert!(!host.props().bookmarks_open);

        host.session_mut().replace_bookmarks(BookmarkCatalog::new());
        assert!(host.props().bookmarks_disabled);
        assert!(!host
            .handle_event(
                BrowserChromeEvent::BookmarksOpen,
                &mut repository,
                |_, _| { unreachable!("an empty catalog must not navigate") }
            )
            .unwrap());
    }

    #[test]
    fn history_catalog_wraps_and_traverses_to_stable_duplicate_entries() {
        let first = "https://example.test/first";
        let repeated = "https://example.test/repeated";
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                format!("<title>{url}</title><p>{url}</p>").into_bytes(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(220.0, 80.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(first, 40.0);
        session
            .execute(
                BrowserNavigation::Navigate(first.into()),
                &pipeline,
                &fetcher,
            )
            .unwrap();
        session
            .execute(
                BrowserNavigation::Navigate(repeated.into()),
                &pipeline,
                &fetcher,
            )
            .unwrap();
        let repeated_first = session.history().current_entry_id().unwrap();
        session
            .execute(
                BrowserNavigation::Navigate(repeated.into()),
                &pipeline,
                &fetcher,
            )
            .unwrap();
        let repeated_second = session.history().current_entry_id().unwrap();
        assert_ne!(repeated_first, repeated_second);

        let mut host = BrowserHostController::new(session);
        let mut repository = MemoryBookmarkRepository::default();
        assert_eq!(host.props().history_label, "History (3)");
        assert!(host
            .handle_event(
                BrowserChromeEvent::HistoryOpen,
                &mut repository,
                |_, _| unreachable!("opening history must not navigate"),
            )
            .unwrap());
        assert!(host.props().history_open);
        assert_eq!(host.props().history_position, "3 of 3");
        assert_eq!(host.props().history_title, repeated);
        assert_eq!(host.props().history_address, repeated);
        assert!(host.props().history_navigate_disabled);

        host.handle_event(
            BrowserChromeEvent::HistoryPrevious,
            &mut repository,
            |_, _| unreachable!("browsing history must not navigate"),
        )
        .unwrap();
        assert_eq!(host.props().history_position, "2 of 3");
        assert_eq!(host.props().history_title, repeated);
        assert!(!host.props().history_navigate_disabled);

        assert!(host
            .handle_event(
                BrowserChromeEvent::HistoryNavigate,
                &mut repository,
                |session, navigation| {
                    Ok(session.execute(navigation, &pipeline, &fetcher)?.is_some())
                },
            )
            .unwrap());
        assert_eq!(
            host.session().history().current_entry_id(),
            Some(repeated_first)
        );
        assert_eq!(host.session().history().entries().len(), 3);
        assert_eq!(
            host.session().history().forward_stack(),
            &[String::from(repeated)]
        );
        assert!(!host.props().history_open);
        assert_eq!(host.props().history_position, "2 of 3");
        assert!(host.props().history_navigate_disabled);
    }

    #[test]
    fn browser_session_dispatches_navigation_transactionally() {
        let requested = "http://example.test/start";
        let first_page = "http://example.test/guide/index.html";
        let next_page = "http://example.test/guide/next.html";
        let home_page = "http://home.test/";
        let fetched_urls = RefCell::new(Vec::new());
        let fetcher = |url: &str| {
            fetched_urls.borrow_mut().push(url.to_string());
            match url {
                "http://example.test/start" => Ok(BrowserFetchResponse::new(
                    first_page,
                    200,
                    Some("text/html".into()),
                    b"<title>Guide</title><p><a href='next.html'>Next</a></p>".to_vec(),
                )),
                "http://example.test/guide/index.html" => Ok(BrowserFetchResponse::new(
                    url,
                    200,
                    Some("text/html".into()),
                    b"<title>Guide</title><p><a href='next.html'>Next</a></p>".to_vec(),
                )),
                "http://example.test/guide/next.html" => Ok(BrowserFetchResponse::new(
                    url,
                    200,
                    Some("text/html".into()),
                    b"<title>Next</title><p>Destination</p>".to_vec(),
                )),
                "http://home.test/" => Ok(BrowserFetchResponse::new(
                    url,
                    200,
                    Some("text/html".into()),
                    b"<title>Home</title><p>Venture home</p>".to_vec(),
                )),
                "http://example.test/broken" => Err("offline".into()),
                _ => Err(format!("unexpected URL {url}")),
            }
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(220.0, 100.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(home_page, 40.0);

        assert!(session
            .execute(BrowserNavigation::Back, &pipeline, &fetcher)
            .expect("empty Back should be a no-op")
            .is_none());
        session
            .execute(
                BrowserNavigation::Navigate(requested.into()),
                &pipeline,
                &fetcher,
            )
            .expect("initial navigation should load")
            .expect("initial navigation should create a viewport");
        assert_eq!(session.history().current_url(), Some(first_page));
        assert!(session.visited_links().contains(first_page));
        assert_eq!(session.visited_links().len(), 1);
        assert_eq!(
            session
                .viewport()
                .map(|viewport| viewport.page().final_url.as_str()),
            Some(first_page)
        );

        let link = session
            .viewport()
            .and_then(|viewport| viewport.page().paint.links.first())
            .cloned()
            .expect("first page should expose its resolved link");
        let offset = session
            .viewport_mut()
            .expect("loaded page should have a viewport")
            .set_scroll_offset_y(link.y);
        session
            .activate_link(
                link.x + link.width / 2.0,
                link.y - offset + link.height / 2.0,
                &pipeline,
                &fetcher,
            )
            .expect("link activation should load")
            .expect("link activation should replace the viewport");
        assert_eq!(session.history().current_url(), Some(next_page));
        assert_eq!(session.history().back_stack(), &[first_page.to_string()]);
        assert!(session.visited_links().contains(next_page));
        assert_eq!(session.visited_links().len(), 2);

        session
            .viewport_mut()
            .expect("loaded page should have a viewport")
            .scroll_by(20.0);
        let before_failure = session.clone();
        assert_eq!(
            session.execute(
                BrowserNavigation::Navigate("http://example.test/broken".into()),
                &pipeline,
                &fetcher,
            ),
            Err(BrowserLoadError::Fetch {
                url: "http://example.test/broken".into(),
                message: "offline".into(),
            })
        );
        assert_eq!(session, before_failure);

        session
            .execute(BrowserNavigation::Back, &pipeline, &fetcher)
            .expect("Back should reload the prior page")
            .expect("Back should replace the viewport");
        assert_eq!(session.history().current_url(), Some(first_page));
        assert_eq!(
            session
                .viewport()
                .map(|viewport| viewport.scroll_state().offset_y()),
            Some(offset)
        );
        session
            .execute(BrowserNavigation::Forward, &pipeline, &fetcher)
            .expect("Forward should reload the next page")
            .expect("Forward should replace the viewport");
        assert_eq!(session.history().current_url(), Some(next_page));
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .expect("Home should load")
            .expect("Home should replace the viewport");
        assert_eq!(session.history().current_url(), Some(home_page));
        let history_before_reload = session.history().clone();
        session
            .execute(BrowserNavigation::Reload, &pipeline, &fetcher)
            .expect("Reload should load")
            .expect("Reload should replace the viewport");
        assert_eq!(session.history(), &history_before_reload);
        assert_eq!(session.visited_links().len(), 3);

        assert_eq!(
            fetched_urls.into_inner(),
            vec![
                requested,
                next_page,
                "http://example.test/broken",
                first_page,
                next_page,
                home_page,
                home_page,
            ]
        );
    }

    #[test]
    fn visited_links_follow_final_urls_and_repaint_across_history_and_reflow() {
        let requested = "http://example.test/start";
        let first = "http://example.test:80/guide/../index.html#intro";
        let next_request = "http://example.test/next";
        let next = "http://example.test/next#top";
        let broken = "http://example.test/broken";
        let fetcher = |url: &str| match url {
            "http://example.test/start" => Ok(BrowserFetchResponse::new(
                first,
                200,
                Some("text/html".into()),
                b"<p><a href='/index.html#details'>Self</a> \
                    <a href='/next'>Next</a></p>"
                    .to_vec(),
            )),
            "http://example.test:80/guide/../index.html" => Ok(BrowserFetchResponse::new(
                first,
                200,
                Some("text/html".into()),
                b"<p><a href='/index.html#details'>Self</a> \
                        <a href='/next'>Next</a></p>"
                    .to_vec(),
            )),
            "http://example.test/next" => Ok(BrowserFetchResponse::new(
                next,
                200,
                Some("text/html".into()),
                b"<p><a href='/index.html'>First</a> \
                    <a href='/next#other'>Self</a></p>"
                    .to_vec(),
            )),
            "http://example.test/next#top" => Ok(BrowserFetchResponse::new(
                next,
                200,
                Some("text/html".into()),
                b"<p><a href='/index.html'>First</a> \
                    <a href='/next#other'>Self</a></p>"
                    .to_vec(),
            )),
            "http://example.test/broken" => Err("offline".into()),
            _ => Err(format!("unexpected URL {url}")),
        };
        let theme = mosaic_html_theme();
        let wide = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(240.0, 80.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(requested, 80.0);

        session
            .execute(
                BrowserNavigation::Navigate(requested.into()),
                &wide,
                &fetcher,
            )
            .expect("redirected page should load");
        assert_eq!(session.history().current_url(), Some(first));
        assert_eq!(session.visited_links().len(), 1);
        assert!(session
            .visited_links()
            .contains("http://example.test/index.html#another"));
        assert!(!session.visited_links().contains(requested));
        assert_scene_has_fill(session.viewport().unwrap(), "rgb(85, 26, 139)");
        assert_scene_has_fill(session.viewport().unwrap(), "rgb(0, 0, 238)");

        session
            .execute(
                BrowserNavigation::Navigate(next_request.into()),
                &wide,
                &fetcher,
            )
            .expect("next page should load");
        assert_eq!(session.visited_links().len(), 2);
        assert!(session
            .visited_links()
            .contains("http://example.test/next#different"));
        assert_eq!(
            scene_fill_count(session.viewport().unwrap(), "rgb(0, 0, 238)"),
            0
        );

        session
            .execute(BrowserNavigation::Back, &wide, &fetcher)
            .expect("back should reload the first page");
        assert_eq!(session.visited_links().len(), 2);
        assert_eq!(
            scene_fill_count(session.viewport().unwrap(), "rgb(0, 0, 238)"),
            0
        );

        let narrow = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(90.0, 80.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        session.reflow(&narrow, &fetcher, 80.0);
        assert_eq!(session.visited_links().len(), 2);
        assert_eq!(
            scene_fill_count(session.viewport().unwrap(), "rgb(0, 0, 238)"),
            0
        );

        let before_failure = session.clone();
        assert!(session
            .execute(BrowserNavigation::Navigate(broken.into()), &wide, &fetcher)
            .is_err());
        assert_eq!(session, before_failure);
    }

    #[test]
    fn scroll_state_clamps_offsets_and_reacts_to_geometry_changes() {
        let mut scroll = ScrollState::new(100.0, 260.0);
        assert_eq!(scroll.max_offset_y(), 160.0);
        assert_eq!(scroll.scroll_by(-20.0), 0.0);
        assert_eq!(scroll.set_offset_y(75.0), 75.0);
        assert_eq!(scroll.scroll_by(200.0), 160.0);
        assert_eq!(
            BrowserScrollMetrics::from(&scroll),
            BrowserScrollMetrics {
                offset_y: 160.0,
                viewport_height: 100.0,
                content_height: 260.0,
                max_offset_y: 160.0,
            }
        );
        assert_eq!(scroll.scroll_by(f64::NAN), 160.0);

        assert_eq!(scroll.set_dimensions(120.0, 80.0), 0.0);
        assert_eq!(scroll.max_offset_y(), 0.0);
        assert_eq!(scroll.set_dimensions(f64::NAN, f64::INFINITY), 0.0);
        assert_eq!(scroll.viewport_height(), 0.0);
        assert_eq!(scroll.content_height(), 0.0);
    }

    #[test]
    fn semantic_scroll_commands_share_exact_names_and_clamped_behavior() {
        let commands = [
            BrowserScrollCommand::LineUp,
            BrowserScrollCommand::LineDown,
            BrowserScrollCommand::PageUp,
            BrowserScrollCommand::PageDown,
            BrowserScrollCommand::DocumentStart,
            BrowserScrollCommand::DocumentEnd,
        ];
        assert_eq!(
            commands.map(BrowserScrollCommand::name),
            VENTURE_SCROLL_COMMAND_NAMES
        );
        for command in commands {
            assert_eq!(
                BrowserScrollCommand::from_name(command.name()),
                Some(command)
            );
        }
        assert_eq!(BrowserScrollCommand::from_name("page-sideways"), None);

        let mut scroll = ScrollState::new(100.0, 260.0);
        assert_eq!(scroll.apply_command(BrowserScrollCommand::LineDown), 40.0);
        assert_eq!(scroll.apply_command(BrowserScrollCommand::PageDown), 130.0);
        assert_eq!(
            scroll.apply_command(BrowserScrollCommand::DocumentEnd),
            160.0
        );
        assert_eq!(scroll.apply_command(BrowserScrollCommand::LineDown), 160.0);
        assert_eq!(scroll.apply_command(BrowserScrollCommand::PageUp), 70.0);
        assert_eq!(scroll.apply_command(BrowserScrollCommand::LineUp), 30.0);
        assert_eq!(
            scroll.apply_command(BrowserScrollCommand::DocumentStart),
            0.0
        );
    }

    #[test]
    fn scroll_state_hit_tests_content_and_wraps_a_translated_viewport_scene() {
        let link = LinkRegion {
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
            url: "http://example.test/next".into(),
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
        let mut scroll = ScrollState::new(60.0, 140.0);
        scroll.set_offset_y(60.0);
        assert_eq!(
            scroll.hit_test(std::slice::from_ref(&link), 10.0, 20.0),
            Some(&link)
        );

        let mut document = PaintScene::new(100.0, 140.0);
        document.background = "rgb(192, 192, 192)".into();
        document.instructions.push(PaintInstruction::Rect(
            paint_instructions::PaintRect::filled(0.0, 70.0, 20.0, 20.0, "#000000"),
        ));
        let viewport = scrolled_viewport_scene(&document, &scroll);

        assert_eq!(viewport.width, 100.0);
        assert_eq!(viewport.height, 60.0);
        assert_eq!(viewport.background, document.background);
        let [PaintInstruction::Group(group)] = viewport.instructions.as_slice() else {
            panic!("viewport should contain one translated group");
        };
        assert_eq!(group.transform, Some([1.0, 0.0, 0.0, 1.0, 0.0, -60.0]));
        assert_eq!(group.children, document.instructions);
    }

    #[test]
    fn link_targets_and_downloads_become_bounded_host_effects() {
        let url = "http://example.test/";
        let fetcher = |requested: &str| {
            if requested != url {
                return Err(format!("unexpected auxiliary fetch {requested}"));
            }
            Ok(BrowserFetchResponse::new(
                requested,
                200,
                Some("text/html".into()),
                b"<a href='/report' target='_blank' rel='noreferrer'>Report</a>\
                  <a href='/archive' download='report.html'>Archive</a>\
                  <a href='/trusted' target='_blank' rel='opener'>Trusted</a>\
                  <form action='/submit' method='post' target='reports' rel='noreferrer'>\
                    <button id='go' name='mode' value='preview'>Go</button></form>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(260.0, 100.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(url, 100.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        let links = session.viewport().unwrap().page().paint.links.clone();
        let history = session.history().clone();

        session
            .activate_link(links[0].x + 1.0, links[0].y + 1.0, &pipeline, &fetcher)
            .unwrap();
        let Some(BrowserHostEffect::OpenBrowsingContext(context)) = session.take_host_effect()
        else {
            panic!("blank target must become a browsing-context effect");
        };
        assert_eq!(context.target, BrowserBrowsingContextTarget::Blank);
        assert_eq!(context.request.url, "http://example.test/report");
        assert!(context.noopener);
        assert!(context.noreferrer);
        assert_eq!(session.history(), &history);

        session
            .activate_link(links[1].x + 1.0, links[1].y + 1.0, &pipeline, &fetcher)
            .unwrap();
        let Some(BrowserHostEffect::Download(download)) = session.take_host_effect() else {
            panic!("download link must become a host download effect");
        };
        assert_eq!(download.request.url, "http://example.test/archive");
        assert_eq!(download.suggested_filename.as_deref(), Some("report.html"));
        assert_eq!(session.history(), &history);

        session
            .activate_link(links[2].x + 1.0, links[2].y + 1.0, &pipeline, &fetcher)
            .unwrap();
        let Some(BrowserHostEffect::OpenBrowsingContext(context)) = session.take_host_effect()
        else {
            panic!("explicit opener must remain part of the shared blank-target policy");
        };
        assert_eq!(context.target, BrowserBrowsingContextTarget::Blank);
        assert!(!context.noopener);
        assert!(!context.noreferrer);
        assert_eq!(session.history(), &history);

        session
            .request_submit(0, Some("control:0:id:go"), |_| {}, &pipeline, &fetcher)
            .unwrap();
        let Some(BrowserHostEffect::OpenBrowsingContext(context)) = session.take_host_effect()
        else {
            panic!("named form target must become a browsing-context effect");
        };
        assert_eq!(
            context.target,
            BrowserBrowsingContextTarget::Named("reports".into())
        );
        assert_eq!(context.request.url, "http://example.test/submit");
        assert_eq!(context.request.method, BrowserFetchMethod::Post);
        assert_eq!(
            context.request.content_type.as_deref(),
            Some("application/x-www-form-urlencoded")
        );
        assert_eq!(context.request.body, b"mode=preview");
        assert!(context.noopener);
        assert!(context.noreferrer);
        assert_eq!(session.history(), &history);
    }

    #[test]
    fn browsing_context_target_keywords_are_case_insensitive() {
        assert_eq!(
            BrowserBrowsingContextTarget::from_effective_target(Some(" _TOP ")),
            BrowserBrowsingContextTarget::Top
        );
        assert!(BrowserBrowsingContextTarget::Parent.routes_current_context());
        assert_eq!(
            BrowserBrowsingContextTarget::from_effective_target(Some("reports")),
            BrowserBrowsingContextTarget::Named("reports".into())
        );
    }

    #[test]
    fn viewport_scene_keeps_fixed_content_and_clamps_sticky_content() {
        let sticky = PaintInstruction::Group(PaintGroup {
            base: PaintBase {
                id: None,
                metadata: Some(std::collections::HashMap::from([
                    ("layout.position".into(), "sticky".into()),
                    ("layout.sticky.top".into(), "5".into()),
                    ("layout.sticky.y".into(), "20".into()),
                ])),
            },
            children: Vec::new(),
            transform: None,
            opacity: None,
        });
        let fixed = PaintInstruction::Group(PaintGroup {
            base: PaintBase {
                id: None,
                metadata: Some(std::collections::HashMap::from([(
                    "layout.position".into(),
                    "fixed".into(),
                )])),
            },
            children: Vec::new(),
            transform: None,
            opacity: None,
        });
        let scene = PaintScene {
            width: 100.0,
            height: 300.0,
            background: "white".into(),
            instructions: vec![
                sticky,
                PaintInstruction::Group(PaintGroup {
                    base: PaintBase::default(),
                    children: vec![fixed],
                    transform: None,
                    opacity: None,
                }),
            ],
            id: None,
            metadata: None,
        };
        let mut scroll = ScrollState::new(80.0, 300.0);
        scroll.set_offset_y(40.0);
        let viewport = scrolled_viewport_scene(&scene, &scroll);

        assert_eq!(viewport.instructions.len(), 2);
        let PaintInstruction::Group(document) = &viewport.instructions[0] else {
            panic!("expected translated document group");
        };
        assert_eq!(document.transform.unwrap()[5], -40.0);
        let PaintInstruction::Group(sticky) = &document.children[0] else {
            panic!("expected sticky group");
        };
        assert_eq!(sticky.transform.unwrap()[5], 25.0);
        assert!(is_fixed_instruction(&viewport.instructions[1]));
    }

    #[test]
    fn redirected_html_and_image_fetch_reach_cairo_pixels() {
        let mut source_pixels = PixelContainer::new(2, 2);
        source_pixels.fill(255, 0, 255, 255);
        let gif = encode_gif(&source_pixels).unwrap();
        let requested = "http://example.test/start";
        let final_url = "http://example.test/guide/index.html";
        let fetched_urls = RefCell::new(Vec::new());
        let fetcher = |url: &str| {
            fetched_urls.borrow_mut().push(url.to_string());
            match url {
                "http://example.test/start" => Ok(BrowserFetchResponse::new(
                    final_url,
                    200,
                    Some("text/html; charset=utf-8".into()),
                    b"<title>Venture guide</title><h1>Venture</h1>\
                      <p><a href='next.html'>Next</a></p>\
                      <img src='logo.gif' alt='logo' width='20' height='20'>"
                        .to_vec(),
                )),
                "http://example.test/guide/logo.gif" => Ok(BrowserFetchResponse::new(
                    url,
                    200,
                    Some("image/gif".into()),
                    gif.clone(),
                )),
                _ => Err(format!("unexpected URL {url}")),
            }
        };

        let theme = mosaic_html_theme();
        // The Linux Cairo painter only accepts glyph IDs from its own text
        // backend's domain (`cairo:` font bindings), so a fake shaper's
        // `fake:mosaic` glyphs are refused at raster time. Drive this
        // end-to-end rasterization test with the real Cairo text backend on
        // Linux; other hosts keep the deterministic fakes.
        #[cfg(target_os = "linux")]
        let (shaper, metrics, resolver) = (
            text_native_cairo::CairoTextShaper::new(),
            text_native_cairo::CairoFontMetrics::new(),
            text_native_cairo::CairoFontResolver::new(),
        );
        #[cfg(not(target_os = "linux"))]
        let (shaper, metrics, resolver) = (FakeShaper, FakeMetrics, FakeResolver);
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(220.0, 100.0, 1.0),
            &MonoMeasurer,
            &shaper,
            &metrics,
            &resolver,
        );
        let page = pipeline
            .load(requested, &fetcher)
            .expect("canned navigation should load");

        assert_eq!(page.requested_url, requested);
        assert_eq!(page.final_url, final_url);
        assert_eq!(page.document.title.as_deref(), Some("Venture guide"));
        assert!(page.image_failures.is_empty());
        assert_eq!(page.paint.links.len(), 1);
        assert_eq!(
            page.paint.links[0].url,
            "http://example.test/guide/next.html"
        );
        assert!(page.paint.scene.instructions.iter().any(|instruction| {
            matches!(
                instruction,
                PaintInstruction::Image(image)
                    if matches!(&image.src, ImageSrc::Pixels(pixels)
                        if pixels.width == 2 && pixels.height == 2)
            )
        }));
        assert_eq!(
            fetched_urls.into_inner(),
            vec![
                "http://example.test/start",
                "http://example.test/guide/logo.gif"
            ]
        );

        let pixels =
            paint_vm_cairo::render(&page.paint.scene).expect("page scene should rasterize");
        assert_eq!(pixels.width, 220);
        assert_eq!(
            pixels.data.len(),
            pixels.width as usize * pixels.height as usize * 4
        );
        assert!(pixels
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| *pixel != [192, 192, 192, 255]));

        let link = page.paint.links[0].clone();
        let mut viewport = BrowserViewport::new(page, 40.0);
        let offset = viewport.set_scroll_offset_y(link.y);
        let viewport_y = link.y - offset + link.height / 2.0;
        assert_eq!(
            viewport.hit_test_link(link.x + link.width / 2.0, viewport_y),
            Some(&link)
        );
        let scene = viewport.viewport_scene();
        assert_eq!(scene.height, 40.0);
        let [PaintInstruction::Group(group)] = scene.instructions.as_slice() else {
            panic!("browser viewport should project one translated group");
        };
        assert_eq!(group.transform, Some([1.0, 0.0, 0.0, 1.0, 0.0, -offset]));

        viewport.scroll_by(100.0);
        let mut replacement = viewport.page().clone();
        replacement.final_url = "http://example.test/replacement".into();
        replacement.paint.scene.height = 20.0;
        viewport.replace_page(replacement);
        assert_eq!(viewport.page().final_url, "http://example.test/replacement");
        assert_eq!(viewport.scroll_state().offset_y(), 0.0);
        assert_eq!(viewport.scroll_state().content_height(), 20.0);
        assert_eq!(viewport.scroll_state().viewport_height(), 40.0);
    }

    #[test]
    fn async_images_request_once_and_repaint_from_out_of_order_completions() {
        let mut source_pixels = PixelContainer::new(2, 2);
        source_pixels.fill(255, 0, 255, 255);
        let gif = encode_gif(&source_pixels).unwrap();
        let document_fetches = RefCell::new(Vec::new());
        let fetcher = |url: &str| {
            document_fetches.borrow_mut().push(url.to_string());
            assert_eq!(url, "http://example.test/page.html");
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<img src='a.gif' alt='a' width='10' height='10'>\
                  <img src='b.gif' alt='b' width='10' height='10'>\
                  <img src='a.gif' alt='again' width='10' height='10'>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(120.0, 40.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/page.html", 40.0);
        let update = session
            .begin_execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .expect("document should commit before images");

        assert_eq!(document_fetches.into_inner().len(), 1);
        assert_eq!(
            update
                .requests
                .iter()
                .map(|request| request.url.as_str())
                .collect::<Vec<_>>(),
            vec!["http://example.test/a.gif", "http://example.test/b.gif"]
        );
        assert!(update.cancelled.is_empty());
        assert_eq!(session.pending_subresource_requests(), update.requests);
        assert!(session.viewport().unwrap().page().image_failures.is_empty());

        let failed_completion = update.requests[1]
            .resolve(&|_: &str| -> Result<BrowserFetchResponse, String> { Err("offline".into()) });
        let failed = session.complete_subresource(failed_completion, &pipeline);
        assert_eq!(failed.disposition, BrowserSubresourceDisposition::Applied);
        assert!(failed.repaint_required);
        assert_eq!(failed.pending_count, 1);
        assert_eq!(session.viewport().unwrap().page().image_failures.len(), 1);

        let loaded_completion = update.requests[0].resolve(&|_: &str| {
            Ok(BrowserFetchResponse::new(
                "http://cdn.example.test/a.gif",
                200,
                Some("image/gif".into()),
                gif.clone(),
            ))
        });
        let loaded = session.complete_subresource(loaded_completion, &pipeline);
        assert_eq!(loaded.pending_count, 0);
        let page = session.viewport().unwrap().page();
        assert_eq!(
            count_pixel_images(&page.paint.scene.instructions),
            2,
            "one completion should repaint every duplicate URL"
        );

        let duplicate = session.complete_subresource(
            BrowserSubresourceCompletion {
                request: update.requests[0].clone(),
                result: Err(BrowserSubresourceError::Image(
                    HtmlImageResourceError::Fetch {
                        uri: update.requests[0].url.clone(),
                        message: "late duplicate".into(),
                    },
                )),
            },
            &pipeline,
        );
        assert_eq!(
            duplicate.disposition,
            BrowserSubresourceDisposition::IgnoredDuplicate
        );
        assert!(!duplicate.repaint_required);
    }

    #[test]
    fn decoded_image_intrinsics_reflow_replaced_geometry() {
        let fetcher = |url: &str| {
            assert_eq!(url, "http://example.test/page.html");
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<img id='hero' src='hero.gif' alt='hero' style='max-width:80px'>".to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(160.0, 120.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/page.html", 120.0);
        let update = session
            .begin_execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        let pending =
            positioned_by_id(&session.viewport().unwrap().page().paint.positioned, "hero").unwrap();
        assert_eq!((pending.width, pending.height), (80.0, 40.0));

        let mut pixels = PixelContainer::new(40, 80);
        pixels.fill(255, 0, 255, 255);
        let gif = encode_gif(&pixels).unwrap();
        let completion = update.requests[0].resolve(&|_: &str| {
            Ok(BrowserFetchResponse::new(
                "http://example.test/hero.gif",
                200,
                Some("image/gif".into()),
                gif.clone(),
            ))
        });
        session.complete_subresource(completion, &pipeline);
        let ready =
            positioned_by_id(&session.viewport().unwrap().page().paint.positioned, "hero").unwrap();
        assert_eq!((ready.width, ready.height), (40.0, 80.0));
    }

    #[test]
    fn external_stylesheets_block_in_document_order_and_restyle_retained_page() {
        let fetcher = |url: &str| {
            assert_eq!(url, "http://example.test/page.html");
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<link rel='stylesheet' href='a.css'>\
                  <style>p { color: red; }</style>\
                  <link rel='stylesheet' href='b.css' media='screen'>\
                  <link rel='stylesheet' href='print.css' media='print'>\
                  <p id='target'>Styled later</p>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(160.0, 60.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/page.html", 60.0);
        let update = session
            .begin_execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        assert_eq!(
            update
                .requests
                .iter()
                .map(|request| (request.kind, request.url.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (
                    BrowserSubresourceKind::Stylesheet,
                    "http://example.test/a.css"
                ),
                (
                    BrowserSubresourceKind::Stylesheet,
                    "http://example.test/b.css"
                ),
            ]
        );
        assert_eq!(
            positioned_text_color(
                &session.viewport().unwrap().page().paint.positioned,
                "Styled later"
            ),
            Some(layout_ir::rgb(0, 0, 0)),
            "inline rules after a pending blocking sheet must not jump ahead"
        );

        let later = update.requests[1].resolve(&|url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/css".into()),
                b"p { color: green; }".to_vec(),
            ))
        });
        let later_update = session.complete_subresource(later, &pipeline);
        assert!(!later_update.repaint_required);

        let first = update.requests[0].resolve(&|url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/css; charset=utf-8".into()),
                b"p { color: blue; }".to_vec(),
            ))
        });
        let first_update = session.complete_subresource(first, &pipeline);
        assert!(first_update.repaint_required);
        assert_eq!(first_update.pending_count, 0);
        let page = session.viewport().unwrap().page();
        assert_eq!(
            positioned_text_color(&page.paint.positioned, "Styled later"),
            Some(layout_ir::rgb(0, 128, 0)),
            "ordered author sheets must cascade after the earlier blocker settles"
        );
        assert!(page.stylesheet_failures.is_empty());
        assert!(matches!(
            page.stylesheet_resources[3].state,
            BrowserStylesheetResourceState::Inactive
        ));
    }

    #[test]
    fn imported_stylesheets_use_stable_requests_depth_first_cascade_and_cycle_diagnostics() {
        let fetcher = |url: &str| {
            assert_eq!(url, "http://example.test/page.html");
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<link rel='stylesheet' href='main.css'>\
                  <style>@import 'inline.css';</style><p>Imported</p>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(480.0, 240.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/page.html", 240.0);
        let initial = session
            .begin_execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(
            initial
                .requests
                .iter()
                .map(|request| request.url.as_str())
                .collect::<Vec<_>>(),
            vec![
                "http://example.test/main.css",
                "http://example.test/inline.css"
            ]
        );

        let inline = initial.requests[1].resolve(&|url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/css".into()),
                b"p { color: green; }".to_vec(),
            ))
        });
        assert!(
            !session
                .complete_subresource(inline, &pipeline)
                .repaint_required
        );

        let main = initial.requests[0].resolve(&|url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/css".into()),
                b"@import 'base.css'; p { color: blue; }".to_vec(),
            ))
        });
        let main_update = session.complete_subresource(main, &pipeline);
        assert!(!main_update.repaint_required);
        let pending = session.pending_subresource_requests();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].url, "http://example.test/base.css");

        let base = pending[0].resolve(&|url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/css".into()),
                b"@import 'main.css'; p { color: red; }".to_vec(),
            ))
        });
        let base_update = session.complete_subresource(base, &pipeline);
        assert!(base_update.repaint_required);
        assert_eq!(base_update.pending_count, 0);
        let page = session.viewport().unwrap().page();
        assert_eq!(
            positioned_text_color(&page.paint.positioned, "Imported"),
            Some(layout_ir::rgb(0, 128, 0)),
            "imports precede their parent and later DOM sheets still win"
        );
        assert!(page
            .stylesheet_failures
            .iter()
            .any(|error| matches!(error, BrowserStylesheetError::ImportCycle { url } if url == "http://example.test/main.css")));
    }

    #[test]
    fn link_media_queries_share_the_pipeline_viewport() {
        let fetcher = |url: &str| {
            assert_eq!(url, "http://example.test/page.html");
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<link rel='stylesheet' href='narrow.css' media='screen and (max-width: 500px)'>\
                  <link rel='stylesheet' href='wide.css' media='screen and (min-width: 501px)'><p>Viewport</p>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(480.0, 240.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/page.html", 240.0);
        let update = session
            .begin_execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(update.requests.len(), 1);
        assert_eq!(update.requests[0].url, "http://example.test/narrow.css");
        assert!(matches!(
            session.viewport().unwrap().page().stylesheet_resources[1].state,
            BrowserStylesheetResourceState::Inactive
        ));
    }

    #[test]
    fn stylesheet_failure_unblocks_fallback_and_navigation_cancels_stale_work() {
        let fetcher = |url: &str| {
            let source = match url {
                "http://example.test/one.html" => {
                    "<link rel='stylesheet' href='bad.css'><link rel='stylesheet' href='good.css'><p>One</p>"
                }
                "http://example.test/two.html" => "<p>Two</p>",
                _ => panic!("subresources must stay on the scheduler: {url}"),
            };
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                source.as_bytes().to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(120.0, 40.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/one.html", 40.0);
        let first = session
            .begin_execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        let good = first.requests[1].resolve(&|url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/css".into()),
                b"p { color: green; }".to_vec(),
            ))
        });
        assert!(
            !session
                .complete_subresource(good, &pipeline)
                .repaint_required
        );
        let bad = first.requests[0].resolve(&|url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                503,
                Some("text/css".into()),
                Vec::new(),
            ))
        });
        assert!(
            session
                .complete_subresource(bad, &pipeline)
                .repaint_required
        );
        let page = session.viewport().unwrap().page();
        assert_eq!(page.stylesheet_failures.len(), 1);
        assert_eq!(
            positioned_text_color(&page.paint.positioned, "One"),
            Some(layout_ir::rgb(0, 128, 0))
        );

        let pending = session
            .begin_execute(BrowserNavigation::Reload, &pipeline, &fetcher)
            .unwrap();
        let next = session
            .begin_execute(
                BrowserNavigation::Navigate("http://example.test/two.html".into()),
                &pipeline,
                &fetcher,
            )
            .unwrap();
        assert_eq!(next.cancelled, pending.requests);
        let stale = session.complete_subresource(
            pending.requests[0].resolve(&|url: &str| {
                Ok(BrowserFetchResponse::new(
                    url,
                    200,
                    Some("text/css".into()),
                    b"p { color: red; }".to_vec(),
                ))
            }),
            &pipeline,
        );
        assert_eq!(
            stale.disposition,
            BrowserSubresourceDisposition::IgnoredStaleNavigation
        );
        assert!(!stale.repaint_required);
    }

    #[test]
    fn navigation_cancels_pending_images_and_ignores_stale_completion() {
        let fetcher = |url: &str| {
            let source = match url {
                "http://example.test/one.html" => "<img src='one.gif'>",
                "http://example.test/two.html" => "<p>Two</p>",
                _ => panic!("subresources must be scheduled, not fetched inline: {url}"),
            };
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                source.as_bytes().to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(100.0, 40.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/one.html", 40.0);
        let first = session
            .begin_execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        let second = session
            .begin_execute(
                BrowserNavigation::Navigate("http://example.test/two.html".into()),
                &pipeline,
                &fetcher,
            )
            .unwrap();
        assert_eq!(second.cancelled, first.requests);
        assert!(second.requests.is_empty());
        let mut scheduler = RecordingScheduler::default();
        second.dispatch_to(&mut scheduler);
        assert_eq!(
            scheduler.0,
            vec!["cancel:http://example.test/one.gif"],
            "navigation effects must cancel old work before scheduling new work"
        );

        let stale = session.complete_subresource(
            BrowserSubresourceCompletion {
                request: first.requests[0].clone(),
                result: Err(BrowserSubresourceError::Image(
                    HtmlImageResourceError::Fetch {
                        uri: first.requests[0].url.clone(),
                        message: "arrived after cancellation".into(),
                    },
                )),
            },
            &pipeline,
        );
        assert_eq!(
            stale.disposition,
            BrowserSubresourceDisposition::IgnoredStaleNavigation
        );
        assert!(!stale.repaint_required);
        assert_eq!(
            session.viewport().unwrap().page().final_url,
            "http://example.test/two.html"
        );
    }

    #[test]
    fn stop_loading_cancels_and_settles_pending_resources_without_navigation() {
        let fetcher = |url: &str| {
            assert_eq!(url, "http://example.test/page.html");
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<title>Pending</title><link rel='stylesheet' href='page.css'><img src='page.gif'><p>Retained</p>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(120.0, 40.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/page.html", 40.0);
        let navigation = session
            .begin_execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(navigation.requests.len(), 2);
        let stale_request = navigation.requests[0].clone();
        let committed_url = session.history().current_url().unwrap().to_string();
        let committed_navigation_id = session.navigation_id();
        let chrome = BrowserChromeController::new(&session);
        assert!(!chrome.props(&session, "Loading", false).stop_disabled);
        assert_eq!(
            chrome
                .clone()
                .handle_event(BrowserChromeEvent::Stop, &session, true),
            Some(BrowserChromeAction::StopLoading),
            "Stop remains available while the rest of navigation is disabled"
        );

        let mut host = BrowserHostController::new(session);
        let mut bookmarks = MemoryBookmarkRepository::default();
        let outcome = host
            .handle_event_with_effect(BrowserChromeEvent::Stop, &mut bookmarks, |_, _| {
                unreachable!("Stop must not start another navigation")
            })
            .unwrap();
        assert!(outcome.changed);
        assert!(outcome.page_reflow_required);
        assert_eq!(
            outcome.effect,
            Some(BrowserHostEffect::CancelSubresources(
                navigation.requests.clone()
            ))
        );
        assert_eq!(host.props().status_text, "Loading stopped");
        assert!(host.props().stop_disabled);
        assert_eq!(
            host.session().history().current_url(),
            Some(committed_url.as_str())
        );
        assert_ne!(host.session().navigation_id(), committed_navigation_id);
        assert!(host.session().pending_subresource_requests().is_empty());
        let page = host.session().viewport().unwrap().page();
        assert!(page
            .stylesheet_resources
            .iter()
            .all(|resource| !matches!(resource.state, BrowserStylesheetResourceState::Pending)));
        assert!(page
            .image_resources
            .iter()
            .all(|resource| !matches!(resource.state, BrowserImageResourceState::Pending)));

        let stale = host.session_mut().complete_subresource(
            stale_request.resolve(&|url: &str| {
                Ok(BrowserFetchResponse::new(
                    url,
                    200,
                    Some("text/css".into()),
                    b"p { color: red; }".to_vec(),
                ))
            }),
            &pipeline,
        );
        assert_eq!(
            stale.disposition,
            BrowserSubresourceDisposition::IgnoredStaleNavigation
        );
    }

    #[test]
    fn session_reflows_retained_document_without_refetching_page() {
        let page_fetches = RefCell::new(0usize);
        let body = (0..40)
            .map(|index| {
                format!("<p>Venture resize paragraph {index} has enough words to wrap.</p>")
            })
            .collect::<String>();
        let fetcher = |url: &str| {
            assert_eq!(url, "http://example.test/");
            *page_fetches.borrow_mut() += 1;
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                format!("<title>Resize</title>{body}").into_bytes(),
            ))
        };

        let theme = mosaic_html_theme();
        let wide = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(320.0, 120.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/", 120.0);
        session
            .execute(
                BrowserNavigation::Navigate("http://example.test/".into()),
                &wide,
                &fetcher,
            )
            .expect("initial page should load");
        session
            .viewport_mut()
            .expect("page should create a viewport")
            .scroll_by(80.0);
        let history = session.history().clone();
        let source = session
            .viewport()
            .expect("page should remain loaded")
            .page()
            .source
            .clone();

        let narrow = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(140.0, 72.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        assert!(session.reflow(&narrow, &fetcher, 72.0).is_some());

        assert_eq!(*page_fetches.borrow(), 1, "resize must not refetch HTML");
        assert_eq!(session.history(), &history);
        let viewport = session
            .viewport()
            .expect("loaded document should remain after reflow");
        assert_eq!(viewport.page().source, source);
        assert_eq!(viewport.page().document.title.as_deref(), Some("Resize"));
        assert_eq!(viewport.viewport_scene().width, 140.0);
        assert_eq!(viewport.viewport_scene().height, 72.0);
        assert_eq!(viewport.scroll_state().viewport_height(), 72.0);
        assert!(viewport.scroll_state().offset_y() > 0.0);
        assert!(viewport.scroll_state().offset_y() <= viewport.scroll_state().max_offset_y());
    }

    #[test]
    fn broken_inline_image_is_recoverable() {
        let fetcher = |url: &str| match url {
            "http://example.test/" => Ok(BrowserFetchResponse::new(
                url,
                200,
                None,
                b"<img src='missing.gif' alt='missing' width='40' height='20'>".to_vec(),
            )),
            _ => Err("offline".into()),
        };

        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(100.0, 40.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let page = pipeline
            .load("http://example.test/", &fetcher)
            .expect("broken image should not fail page load");

        assert_eq!(page.image_failures.len(), 1);
        assert!(page.paint.scene.instructions.iter().all(|instruction| {
            !matches!(
                instruction,
                PaintInstruction::Image(image) if matches!(image.src, ImageSrc::Uri(_))
            )
        }));
    }

    #[test]
    fn rejects_http_errors_and_explicit_non_html_pages() {
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(100.0, 40.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let not_found = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                404,
                Some("text/html".into()),
                Vec::new(),
            ))
        };
        assert_eq!(
            pipeline.load("http://example.test/missing", &not_found),
            Err(BrowserLoadError::HttpStatus {
                url: "http://example.test/missing".into(),
                status: 404,
            })
        );

        let image = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("image/gif".into()),
                Vec::new(),
            ))
        };
        assert_eq!(
            pipeline.load("http://example.test/logo.gif", &image),
            Err(BrowserLoadError::UnsupportedMediaType {
                url: "http://example.test/logo.gif".into(),
                media_type: "image/gif".into(),
            })
        );
    }

    #[test]
    fn session_controls_share_pointer_keyboard_state_and_reflow() {
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<input id='q' value='go'><input id='off' disabled><input id='check' type='checkbox'>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(420.0, 160.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/", 160.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        let query = session.viewport().unwrap().page().paint.controls[0].clone();
        assert_eq!(
            session.activate_control(query.x + 1.0, query.y + 1.0, &pipeline),
            Some(ControlEffect::SelectionChanged {
                key: "control:0:id:q".into(),
                selection: ControlSelection::collapsed(0),
            })
        );
        assert!(matches!(
            session.control_text_input("!", &pipeline),
            Some(ControlEffect::ValueChanged { value, .. }) if value == "!go"
        ));
        assert_eq!(
            session.focus_control(false, &pipeline),
            Some(ControlEffect::Focused("control:2:id:check".into()))
        );
        assert_eq!(
            session.control_key_down(ControlKey::Space, &pipeline),
            Some(ControlEffect::CheckedChanged {
                key: "control:2:id:check".into(),
                checked: true,
            })
        );
        assert_eq!(session.controls().controls()[0].value, "!go");
        assert!(session.controls().controls()[2].checked);
        let off =
            positioned_by_id(&session.viewport().unwrap().page().paint.positioned, "off").unwrap();
        assert!(
            off.width > 0.0 && off.height > 0.0,
            "disabled control geometry: {off:?}"
        );
        assert_eq!(
            session
                .viewport()
                .unwrap()
                .page()
                .paint
                .controls
                .iter()
                .map(|control| control.key.as_str())
                .collect::<Vec<_>>(),
            vec!["control:0:id:q", "control:1:id:off", "control:2:id:check"]
        );
    }

    #[test]
    fn session_routes_label_activation_and_fieldset_disabledness_through_shared_controls() {
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<label for='q'>Search</label><input id='q' value='go'>\
                  <label><input id='check' type='checkbox'> Accept</label>\
                  <fieldset disabled><legend><label><input id='legend' type='checkbox'> Legend</label></legend>\
                  <label for='blocked'>Blocked</label><input id='blocked'></fieldset>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(520.0, 180.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/", 180.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        let label = |session: &BrowserSession, key: &str| {
            session
                .viewport()
                .unwrap()
                .page()
                .paint
                .controls
                .iter()
                .find(|region| region.key == key && region.label_activation)
                .cloned()
                .unwrap()
        };
        let query_label = label(&session, "control:0:id:q");
        assert_eq!(
            session.activate_control(query_label.x + 1.0, query_label.y + 1.0, &pipeline),
            Some(ControlEffect::Focused("control:0:id:q".into()))
        );
        assert_eq!(session.controls().focused_key(), Some("control:0:id:q"));

        let checkbox_label = label(&session, "control:1:id:check");
        assert_eq!(
            session.activate_control(
                checkbox_label.x + checkbox_label.width - 1.0,
                checkbox_label.y + 1.0,
                &pipeline,
            ),
            Some(ControlEffect::CheckedChanged {
                key: "control:1:id:check".into(),
                checked: true,
            })
        );
        let legend_label = label(&session, "control:2:id:legend");
        assert!(!legend_label.disabled);
        assert!(session
            .controls()
            .control("control:2:id:legend")
            .is_some_and(|control| !control.disabled));

        let blocked_label = label(&session, "control:3:id:blocked");
        assert!(blocked_label.disabled);
        assert_eq!(
            session.activate_control(blocked_label.x + 1.0, blocked_label.y + 1.0, &pipeline,),
            None
        );
    }

    #[test]
    fn session_projects_editor_geometry_pointer_clipboard_blink_and_ime_state() {
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<textarea id='notes' cols='8' rows='2'>abcdef\nsecond line</textarea>".to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(420.0, 160.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/", 160.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        let region = session.viewport().unwrap().page().paint.controls[0].clone();

        session
            .control_pointer_down(
                region.x + CONTROL_TEXT_METRICS.inset_x + 8.0,
                region.y + CONTROL_TEXT_METRICS.inset_y + 1.0,
                &pipeline,
            )
            .unwrap();
        session
            .control_pointer_drag(
                region.x + CONTROL_TEXT_METRICS.inset_x + 24.0,
                region.y + CONTROL_TEXT_METRICS.inset_y + 1.0,
                &pipeline,
            )
            .unwrap();
        session.control_pointer_up();
        assert_eq!(session.control_copy().as_deref(), Some("bc"));
        assert_eq!(session.control_cut(&pipeline).as_deref(), Some("bc"));
        session.control_paste("BC", &pipeline).unwrap();
        assert_eq!(
            session
                .controls()
                .control("control:0:id:notes")
                .unwrap()
                .value,
            "aBCdef\nsecond line"
        );

        session.control_update_composition("界", &pipeline).unwrap();
        let candidate = session.focused_ime_candidate_rect().unwrap();
        assert!(candidate.width > 0.0 && candidate.height > 0.0);
        let overlay = session
            .viewport()
            .unwrap()
            .page()
            .paint
            .scene
            .instructions
            .iter()
            .find_map(|instruction| match instruction {
                PaintInstruction::Group(group)
                    if group
                        .base
                        .id
                        .as_deref()
                        .is_some_and(|id| id.starts_with(EDITOR_OVERLAY_PREFIX)) =>
                {
                    Some(group)
                }
                _ => None,
            })
            .unwrap();
        assert!(
            overlay.children.len() >= 2,
            "caret and composition underline"
        );
        assert!(session.control_advance_caret_blink(500));
    }

    #[test]
    fn session_routes_advanced_editing_through_one_host_neutral_contract() {
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<textarea id='notes' cols='6' rows='1'>one two three four</textarea>".to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(320.0, 120.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/", 120.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        let region = session.viewport().unwrap().page().paint.controls[0].clone();

        session
            .control_pointer_down_with_click_count(
                region.x + CONTROL_TEXT_METRICS.inset_x + 5.0 * CONTROL_TEXT_METRICS.advance,
                region.y + CONTROL_TEXT_METRICS.inset_y + 1.0,
                2,
                &pipeline,
            )
            .unwrap();
        let payload = session.control_copy_payload().unwrap();
        assert_eq!(payload.plain_text.as_deref(), Some("two"));
        assert_eq!(payload.html.as_deref(), Some("<span>two</span>"));

        session
            .control_paste_payload(
                &ControlClipboardPayload {
                    plain_text: None,
                    html: Some("<strong>second</strong>".into()),
                },
                &pipeline,
            )
            .unwrap();
        assert_eq!(
            session
                .controls()
                .control("control:0:id:notes")
                .unwrap()
                .value,
            "one second three four"
        );
        session
            .control_accessibility_action(ControlAccessibilityAction::Undo, &pipeline)
            .unwrap();
        assert_eq!(
            session
                .controls()
                .control("control:0:id:notes")
                .unwrap()
                .value,
            "one two three four"
        );
        session
            .control_key_down_with_shift_and_submit(
                ControlKey::WordRight,
                true,
                &pipeline,
                &fetcher,
            )
            .unwrap();
        assert!(!session
            .controls()
            .editor("control:0:id:notes")
            .unwrap()
            .selection
            .is_collapsed());
    }

    #[test]
    fn session_routes_typed_number_state_and_value_actions_through_reflow() {
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<input id='count' type='number' min='0' max='6' step='2' value='3'>".to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(320.0, 120.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/", 120.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        let region = session.viewport().unwrap().page().paint.controls[0].clone();
        session
            .control_pointer_down(region.x + 1.0, region.y + 1.0, &pipeline)
            .unwrap();

        let initial = session.focused_control_value_state().unwrap();
        assert_eq!(initial.diagnostics[0].code, "step-mismatch");
        assert!(!initial.selection_supported);
        session
            .control_key_down(ControlKey::ArrowUp, &pipeline)
            .unwrap();
        let aligned = session.control_value_state("control:0:id:count").unwrap();
        assert_eq!(aligned.value, "4");
        assert!(aligned.is_valid());
        session
            .control_accessibility_action(ControlAccessibilityAction::Increment, &pipeline)
            .unwrap();
        assert_eq!(
            session
                .control_value_state("control:0:id:count")
                .unwrap()
                .numeric_value,
            Some(6.0)
        );
    }

    #[test]
    fn session_routes_choice_and_range_actions_through_shared_reflow() {
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<select id='tags' multiple><option value='a' selected>A</option><option value='b' disabled>B</option><option value='c'>C</option></select><input id='mixed' type='checkbox'><input id='level' type='range' min='0' max='10' step='2' value='4'>".to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(320.0, 180.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/", 180.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        let regions = session.viewport().unwrap().page().paint.controls.clone();

        let select = regions
            .iter()
            .find(|region| region.key.contains("tags"))
            .unwrap();
        session
            .control_pointer_down(select.x + 1.0, select.y + 1.0, &pipeline)
            .unwrap();
        session
            .control_accessibility_action(
                ControlAccessibilityAction::SelectOption {
                    index: 2,
                    extend: false,
                    toggle: true,
                },
                &pipeline,
            )
            .unwrap();
        let select_state = session.focused_control_choice_state().unwrap();
        assert_eq!(select_state.role, "listbox");
        assert!(select_state.options[1].disabled);
        assert!(select_state.options[2].selected);

        let checkbox = regions
            .iter()
            .find(|region| region.key.contains("mixed"))
            .unwrap();
        session
            .control_pointer_down(checkbox.x + 1.0, checkbox.y + 1.0, &pipeline)
            .unwrap();
        session
            .control_accessibility_action(
                ControlAccessibilityAction::SetIndeterminate(true),
                &pipeline,
            )
            .unwrap();
        assert!(
            session
                .focused_control_choice_state()
                .unwrap()
                .indeterminate
        );

        let range = regions
            .iter()
            .find(|region| region.key.contains("level"))
            .unwrap();
        session
            .control_pointer_down(range.x + 1.0, range.y + 1.0, &pipeline)
            .unwrap();
        session
            .control_accessibility_action(ControlAccessibilityAction::Increment, &pipeline)
            .unwrap();
        assert_eq!(
            session.focused_control_choice_state().unwrap().value,
            Some(6.0)
        );
    }

    #[test]
    fn session_routes_temporal_and_color_actions_through_shared_reflow() {
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<input id='day' type='date' min='2024-01-01' max='2024-01-09' step='2' value='2024-01-02'><input id='clock' type='time' value='09:30:05.120'><input id='ink' type='color' value='#A0b1C2'>".to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(420.0, 140.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/", 140.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        let regions = session.viewport().unwrap().page().paint.controls.clone();

        let date = regions
            .iter()
            .find(|region| region.key.contains("day"))
            .unwrap();
        session
            .control_pointer_down(date.x + 1.0, date.y + 1.0, &pipeline)
            .unwrap();
        assert_eq!(
            session.focused_control_value_state().unwrap().diagnostics[0].code,
            "step-mismatch"
        );
        session
            .control_key_down(ControlKey::ArrowUp, &pipeline)
            .unwrap();
        let date_state = session.focused_control_value_state().unwrap();
        assert_eq!(date_state.value_text.as_deref(), Some("2024-01-03"));
        assert!(date_state.is_valid());

        let color = regions
            .iter()
            .find(|region| region.key.contains("ink"))
            .unwrap();
        session
            .control_pointer_down(color.x + 1.0, color.y + 1.0, &pipeline)
            .unwrap();
        session
            .control_accessibility_action(
                ControlAccessibilityAction::SetValue("#00FF7f".into()),
                &pipeline,
            )
            .unwrap();
        assert_eq!(
            session
                .focused_control_value_state()
                .unwrap()
                .value_text
                .as_deref(),
            Some("#00ff7f")
        );
    }

    #[test]
    fn session_validates_resets_and_posts_forms_transactionally() {
        struct FormFetcher {
            requests: RefCell<Vec<BrowserFetchRequest>>,
        }

        impl BrowserResourceFetcher for FormFetcher {
            fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String> {
                self.fetch_request(&BrowserFetchRequest::get(url))
            }

            fn fetch_request(
                &self,
                request: &BrowserFetchRequest,
            ) -> Result<BrowserFetchResponse, String> {
                self.requests.borrow_mut().push(request.clone());
                let body = match request.url.as_str() {
                    "http://example.test/form" => b"<form method='post' action='/result'><input id='q' name='q' required><button id='reset' type='reset'>Reset</button><button id='submit' type='submit' name='intent' value='save'>Save</button></form>".to_vec(),
                    "http://example.test/result" => b"<title>Submitted</title><p>accepted</p>".to_vec(),
                    other => return Err(format!("unexpected form request {other}")),
                };
                Ok(BrowserFetchResponse::new(
                    request.url.clone(),
                    200,
                    Some("text/html".into()),
                    body,
                ))
            }
        }

        fn control_point(session: &BrowserSession, key: &str) -> (f64, f64) {
            let control = session
                .viewport()
                .unwrap()
                .page()
                .paint
                .controls
                .iter()
                .find(|control| control.key == key)
                .unwrap();
            (control.x + 1.0, control.y + 1.0)
        }

        fn node_by_id<'a>(
            nodes: &'a [BrowserRenderNode],
            id: &str,
        ) -> Option<&'a BrowserRenderNode> {
            nodes.iter().find_map(|node| {
                (node.id.as_deref() == Some(id))
                    .then_some(node)
                    .or_else(|| node_by_id(&node.children, id))
            })
        }

        let fetcher = FormFetcher {
            requests: RefCell::new(Vec::new()),
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(420.0, 160.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/form", 160.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        let submit = control_point(&session, "control:2:id:submit");
        session
            .activate_control_and_submit(submit.0, submit.1, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(session.form_diagnostics()[0].code, "value-missing");
        assert_eq!(session.controls().focused_key(), Some("control:0:id:q"));
        assert_eq!(
            session
                .controls()
                .editor("control:0:id:q")
                .and_then(|editor| editor.invalid_message.as_deref()),
            Some("required control has no value")
        );
        let query_node = node_by_id(
            &session.viewport().unwrap().page().render_tree.children,
            "q",
        )
        .unwrap();
        assert!(query_node.control_focused);
        assert_eq!(query_node.aria_invalid.as_deref(), Some("true"));
        assert_eq!(session.history().back_stack().len(), 0);
        assert_eq!(fetcher.requests.borrow().len(), 1);

        let query = control_point(&session, "control:0:id:q");
        session
            .activate_control_and_submit(query.0, query.1, &pipeline, &fetcher)
            .unwrap();
        session.control_text_input("venture", &pipeline).unwrap();
        assert!(session.form_diagnostics().is_empty());
        assert_eq!(
            session
                .controls()
                .editor("control:0:id:q")
                .unwrap()
                .invalid_message,
            None
        );
        let reset = control_point(&session, "control:1:id:reset");
        session
            .activate_control_and_submit(reset.0, reset.1, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(session.controls().controls()[0].value, "");
        assert_eq!(fetcher.requests.borrow().len(), 1);

        let query = control_point(&session, "control:0:id:q");
        session
            .activate_control_and_submit(query.0, query.1, &pipeline, &fetcher)
            .unwrap();
        session.control_text_input("venture", &pipeline).unwrap();
        let submit = control_point(&session, "control:2:id:submit");
        session
            .activate_control_and_submit(submit.0, submit.1, &pipeline, &fetcher)
            .unwrap();

        assert_eq!(
            session.history().current_url(),
            Some("http://example.test/result")
        );
        assert_eq!(
            session.history().back_stack(),
            &["http://example.test/form"]
        );
        let request = fetcher.requests.borrow()[1].clone();
        assert_eq!(request.method, BrowserFetchMethod::Post);
        assert_eq!(
            request.content_type.as_deref(),
            Some("application/x-www-form-urlencoded")
        );
        assert_eq!(request.body, b"q=venture&intent=save");
        assert_eq!(
            session.viewport().unwrap().page().document.title.as_deref(),
            Some("Submitted")
        );
    }

    #[test]
    fn session_routes_pointer_keyboard_and_accessible_image_submission() {
        struct ImageFormFetcher {
            requests: RefCell<Vec<BrowserFetchRequest>>,
        }

        impl BrowserResourceFetcher for ImageFormFetcher {
            fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String> {
                self.fetch_request(&BrowserFetchRequest::get(url))
            }

            fn fetch_request(
                &self,
                request: &BrowserFetchRequest,
            ) -> Result<BrowserFetchResponse, String> {
                self.requests.borrow_mut().push(request.clone());
                let body = if request.url == "http://example.test/form" {
                    b"<form action='/map' dir='rtl'><input id='q' name='q' dirname='q.dir' dir='auto' value='\xD7\xA9\xD7\x9C\xD7\x95\xD7\x9D'><input id='pin' type='image' name='pin' alt='Choose location'></form>".to_vec()
                } else {
                    b"<title>Submitted</title>".to_vec()
                };
                Ok(BrowserFetchResponse::new(
                    request.url.clone(),
                    200,
                    Some("text/html".into()),
                    body,
                ))
            }
        }

        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(420.0, 140.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );

        let pointer_fetcher = ImageFormFetcher {
            requests: RefCell::new(Vec::new()),
        };
        let mut pointer_session = BrowserSession::new("http://example.test/form", 140.0);
        pointer_session
            .execute(BrowserNavigation::Home, &pipeline, &pointer_fetcher)
            .unwrap();
        let image = pointer_session
            .viewport()
            .unwrap()
            .page()
            .paint
            .controls
            .iter()
            .find(|region| region.key.contains("pin"))
            .unwrap();
        let effect = pointer_session
            .activate_control_and_submit(image.x + 1.9, image.y + 1.2, &pipeline, &pointer_fetcher)
            .unwrap();
        assert!(
            matches!(effect, Some(ControlEffect::Activated(_))),
            "{effect:?}"
        );
        assert_eq!(
            pointer_fetcher.requests.borrow()[1].url,
            "http://example.test/map?q=%D7%A9%D7%9C%D7%95%D7%9D&q.dir=rtl&pin.x=1&pin.y=1"
        );

        let keyboard_fetcher = ImageFormFetcher {
            requests: RefCell::new(Vec::new()),
        };
        let mut keyboard_session = BrowserSession::new("http://example.test/form", 140.0);
        keyboard_session
            .execute(BrowserNavigation::Home, &pipeline, &keyboard_fetcher)
            .unwrap();
        keyboard_session.focus_control(false, &pipeline);
        keyboard_session.focus_control(false, &pipeline);
        keyboard_session
            .control_key_down_and_submit(ControlKey::Enter, &pipeline, &keyboard_fetcher)
            .unwrap();
        assert!(keyboard_fetcher.requests.borrow()[1]
            .url
            .ends_with("&pin.x=0&pin.y=0"));

        let accessible_fetcher = ImageFormFetcher {
            requests: RefCell::new(Vec::new()),
        };
        let mut accessible_session = BrowserSession::new("http://example.test/form", 140.0);
        accessible_session
            .execute(BrowserNavigation::Home, &pipeline, &accessible_fetcher)
            .unwrap();
        accessible_session.focus_control(false, &pipeline);
        accessible_session.focus_control(false, &pipeline);
        assert!(matches!(
            accessible_session
                .control_accessibility_action_and_submit(
                    ControlAccessibilityAction::Activate,
                    &pipeline,
                    &accessible_fetcher,
                )
                .unwrap(),
            Some(ControlEffect::Activated(_))
        ));
        assert!(accessible_fetcher.requests.borrow()[1]
            .url
            .ends_with("&pin.x=0&pin.y=0"));
    }

    fn scene_fill_count(viewport: &BrowserViewport, fill: &str) -> usize {
        viewport
            .page()
            .paint
            .scene
            .instructions
            .iter()
            .filter(|instruction| match instruction {
                PaintInstruction::GlyphRun(run) => run.fill.as_deref() == Some(fill),
                PaintInstruction::Rect(rect) => rect.fill.as_deref() == Some(fill),
                _ => false,
            })
            .count()
    }

    fn assert_scene_has_fill(viewport: &BrowserViewport, fill: &str) {
        assert!(
            scene_fill_count(viewport, fill) > 0,
            "expected scene to contain {fill}"
        );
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
    fn session_exposes_custom_element_internals_to_every_host_adapter() {
        struct CustomFormFetcher {
            requests: RefCell<Vec<BrowserFetchRequest>>,
        }

        impl BrowserResourceFetcher for CustomFormFetcher {
            fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String> {
                self.fetch_request(&BrowserFetchRequest::get(url))
            }

            fn fetch_request(
                &self,
                request: &BrowserFetchRequest,
            ) -> Result<BrowserFetchResponse, String> {
                self.requests.borrow_mut().push(request.clone());
                let body = if request.url.starts_with("http://example.test/save") {
                    b"<title>Saved</title>".to_vec()
                } else {
                    b"<label for='rating'>Rating</label><form id='review' action='/save'>\
                      <input name='before' value='a'>\
                      <x-rating id='rating' name='score' role='slider'></x-rating>\
                      <input name='after' value='z'>\
                      <button id='submit'>Save</button></form>"
                        .to_vec()
                };
                Ok(BrowserFetchResponse::new(
                    request.url.clone(),
                    200,
                    Some("text/html".into()),
                    body,
                ))
            }
        }

        let fetcher = CustomFormFetcher {
            requests: RefCell::new(Vec::new()),
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(420.0, 180.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/form", 180.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        let key = session.form_associated_custom_elements()[0].key.clone();
        session.attach_form_associated_custom_element(&key).unwrap();
        session
            .set_custom_element_form_value(
                &key,
                Some(CustomElementFormValue::Text("4".into())),
                Some(CustomElementFormValue::Text("rating:4".into())),
            )
            .unwrap();
        session
            .set_custom_element_accessibility_value(
                &key,
                CustomElementAccessibilityValue {
                    value_text: Some("4 of 5".into()),
                    minimum: Some(1.0),
                    maximum: Some(5.0),
                    step: Some(1.0),
                },
            )
            .unwrap();
        session
            .custom_element_accessibility_action(&key, CustomElementAccessibilityAction::Increment)
            .unwrap();
        let accessibility = session.custom_element_accessibility_state(&key).unwrap();
        assert_eq!(accessibility.name.as_deref(), Some("Rating"));
        assert_eq!(accessibility.value.as_deref(), Some("5"));

        let submit = session
            .viewport()
            .unwrap()
            .page()
            .paint
            .controls
            .iter()
            .find(|control| control.key == "control:2:id:submit")
            .unwrap()
            .clone();
        session
            .activate_control_and_submit(submit.x + 1.0, submit.y + 1.0, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(
            fetcher.requests.borrow()[1].url,
            "http://example.test/save?before=a&score=5&after=z"
        );
    }

    #[test]
    fn session_dispatches_scripted_form_lifecycle_before_navigation() {
        struct LifecycleFetcher {
            requests: RefCell<Vec<BrowserFetchRequest>>,
        }

        impl BrowserResourceFetcher for LifecycleFetcher {
            fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String> {
                self.fetch_request(&BrowserFetchRequest::get(url))
            }

            fn fetch_request(
                &self,
                request: &BrowserFetchRequest,
            ) -> Result<BrowserFetchResponse, String> {
                self.requests.borrow_mut().push(request.clone());
                let body = if request.url.starts_with("http://example.test/save") {
                    b"<title>Saved</title>".to_vec()
                } else {
                    b"<form id='editor' action='/save'><input id='q' name='q' required>\
                      <button id='reset' type='reset'>Reset</button>\
                      <button id='submit' name='intent' value='save'>Save</button></form>"
                        .to_vec()
                };
                Ok(BrowserFetchResponse::new(
                    request.url.clone(),
                    200,
                    Some("text/html".into()),
                    body,
                ))
            }
        }

        let fetcher = LifecycleFetcher {
            requests: RefCell::new(Vec::new()),
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(420.0, 160.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/form", 160.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        assert!(!session
            .check_form_validity(0, |event| {
                event.prevent_default();
            })
            .unwrap());
        assert!(session.form_diagnostics().is_empty());
        assert!(matches!(
            session.take_form_lifecycle_events()[0],
            FormLifecycleEvent::Invalid {
                mode: FormValidationMode::Check,
                default_prevented: true,
                ..
            }
        ));

        assert!(!session.report_form_validity(0, |_| {}, &pipeline).unwrap());
        assert_eq!(session.form_diagnostics()[0].code, "value-missing");
        assert_eq!(session.controls().focused_key(), Some("control:0:id:q"));
        session.take_form_lifecycle_events();
        session.control_text_input("venture", &pipeline).unwrap();

        session
            .request_form_reset(
                0,
                |event| {
                    event.prevent_default();
                },
                &pipeline,
            )
            .unwrap();
        assert_eq!(session.controls().controls()[0].value, "venture");
        assert!(matches!(
            session.take_form_lifecycle_events()[0],
            FormLifecycleEvent::Reset {
                default_prevented: true,
                ..
            }
        ));

        session
            .request_submit(
                0,
                Some("control:2:id:submit"),
                |event| {
                    if let Some(entries) = event.form_data_mut() {
                        for entry in entries.iter_mut() {
                            if entry.name == "q" {
                                entry.value = FormDataValue::Text("scripted".into());
                            }
                        }
                        entries.push(FormDataEntry {
                            name: "phase".into(),
                            value: FormDataValue::Text("dispatch".into()),
                        });
                    }
                },
                &pipeline,
                &fetcher,
            )
            .unwrap();
        assert_eq!(
            fetcher.requests.borrow()[1].url,
            "http://example.test/save?q=scripted&intent=save&phase=dispatch"
        );
        let events = session.take_form_lifecycle_events();
        assert!(matches!(events[0], FormLifecycleEvent::Submit { .. }));
        assert!(matches!(events[1], FormLifecycleEvent::FormData { .. }));
    }

    #[test]
    fn session_autofill_and_history_restoration_share_one_state_policy() {
        let profile = "http://example.test/profile";
        let next = "http://example.test/next";
        let fetcher = |url: &str| {
            let body = if url == profile {
                b"<form autocomplete='on'>\
                  <input id='given' name='given-name' value='Ada' autocomplete='section-user given-name'>\
                  <input id='password' type='password' autocomplete='current-password'>\
                  <x-rating id='rating' name='rating'></x-rating></form>"
                    .to_vec()
            } else {
                b"<title>Next</title><p>Leave and return</p>".to_vec()
            };
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                body,
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(420.0, 160.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(profile, 160.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        let custom_key = session.form_associated_custom_elements()[0].key.clone();
        session
            .attach_form_associated_custom_element(&custom_key)
            .unwrap();
        session
            .set_custom_element_form_value(
                &custom_key,
                Some(CustomElementFormValue::Text("5".into())),
                Some(CustomElementFormValue::Text("restore:5".into())),
            )
            .unwrap();
        session.take_custom_element_lifecycle_events();
        let outcome = session.apply_control_autofill(
            &ControlAutofillTransaction {
                privacy: ControlStatePrivacy::Public,
                values: vec![
                    ControlAutofillValue {
                        section: Some("section-user".into()),
                        purpose: "given-name".into(),
                        value: "Grace".into(),
                    },
                    ControlAutofillValue {
                        section: None,
                        purpose: "current-password".into(),
                        value: "not-shared".into(),
                    },
                ],
            },
            &pipeline,
        );
        assert_eq!(outcome.effects.len(), 1);
        assert_eq!(
            session
                .controls()
                .control("control:0:id:given")
                .unwrap()
                .value,
            "Grace"
        );
        assert_eq!(
            session
                .controls()
                .control("control:1:id:password")
                .unwrap()
                .value,
            ""
        );
        assert!(
            session
                .control_default_state("control:0:id:given")
                .unwrap()
                .dirty_value
        );
        assert_eq!(
            session
                .take_control_mutation_events()
                .iter()
                .map(|event| event.kind)
                .collect::<Vec<_>>(),
            vec![
                ControlMutationEventKind::Input,
                ControlMutationEventKind::Change
            ]
        );

        session
            .execute(
                BrowserNavigation::Navigate(next.into()),
                &pipeline,
                &fetcher,
            )
            .unwrap();
        session
            .execute(BrowserNavigation::Back, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(
            session
                .controls()
                .control("control:0:id:given")
                .unwrap()
                .value,
            "Grace"
        );
        let restored_custom_key = session.form_associated_custom_elements()[0].key.clone();
        session
            .attach_form_associated_custom_element(&restored_custom_key)
            .unwrap();
        assert!(session
            .take_custom_element_lifecycle_events()
            .iter()
            .any(|event| matches!(
                event,
                CustomElementLifecycleEvent::FormStateRestore {
                    mode: CustomElementStateRestoreMode::Restore,
                    state: CustomElementFormValue::Text(state),
                    ..
                } if state == "restore:5"
            )));
    }

    #[test]
    fn history_restores_duplicate_url_entries_by_identity_with_scroll() {
        let url = "http://example.test/repeated";
        let fetcher = |requested: &str| {
            Ok(BrowserFetchResponse::new(
                requested,
                200,
                Some("text/html".into()),
                b"<input id='draft' value=''><div style='height:600px'></div>".to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(320.0, 100.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(url, 100.0);

        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        let first_id = session.history().current_entry_id().unwrap();
        session.focus_control(false, &pipeline).unwrap();
        session.control_text_input("first", &pipeline).unwrap();
        session.set_scroll_offset_y(120.0);

        session
            .execute(BrowserNavigation::Navigate(url.into()), &pipeline, &fetcher)
            .unwrap();
        let second_id = session.history().current_entry_id().unwrap();
        assert_ne!(first_id, second_id);
        session.focus_control(false, &pipeline).unwrap();
        session.control_text_input("second", &pipeline).unwrap();
        session.set_scroll_offset_y(240.0);

        session
            .execute(BrowserNavigation::Back, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(session.history().current_entry_id(), Some(first_id));
        assert_eq!(
            session
                .controls()
                .control("control:0:id:draft")
                .unwrap()
                .value,
            "first"
        );
        assert_eq!(session.scroll_metrics().unwrap().offset_y, 120.0);
        assert_eq!(
            session.history_restoration_state(),
            Some(&BrowserHistoryRestorationState {
                entry_id: first_id,
                restored_form_state: true,
                restored_editing_state: true,
                restored_scroll: true,
                scroll_offset_y: 120.0,
            })
        );

        session
            .execute(BrowserNavigation::Forward, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(session.history().current_entry_id(), Some(second_id));
        assert_eq!(
            session
                .controls()
                .control("control:0:id:draft")
                .unwrap()
                .value,
            "second"
        );
        assert_eq!(session.scroll_metrics().unwrap().offset_y, 240.0);
    }

    #[test]
    fn session_commits_datalist_choices_without_triggering_implicit_submission() {
        struct SuggestionFetcher {
            requests: RefCell<Vec<String>>,
        }

        impl BrowserResourceFetcher for SuggestionFetcher {
            fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String> {
                self.requests.borrow_mut().push(url.to_string());
                Ok(BrowserFetchResponse::new(
                    url,
                    200,
                    Some("text/html".into()),
                    b"<form action='/search'><input id='q' name='q' list='terms'>\
                      <datalist id='terms'><option value='alpha'><option value='beta'></datalist>\
                      <button>Search</button></form>"
                        .to_vec(),
                ))
            }
        }

        let fetcher = SuggestionFetcher {
            requests: RefCell::new(Vec::new()),
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(420.0, 160.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/form", 160.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        session.focus_control(false, &pipeline).unwrap();
        session
            .control_key_down(ControlKey::ArrowDown, &pipeline)
            .unwrap();

        assert_eq!(
            session
                .focused_control_suggestion_state()
                .unwrap()
                .active_index,
            Some(0)
        );
        assert!(matches!(
            session
                .control_key_down_and_submit(ControlKey::Enter, &pipeline, &fetcher)
                .unwrap(),
            Some(ControlEffect::SuggestionCommitted { value, .. }) if value == "alpha"
        ));
        assert_eq!(fetcher.requests.borrow().len(), 1);
        assert_eq!(
            session
                .take_control_mutation_events()
                .into_iter()
                .map(|event| (event.kind, event.source))
                .collect::<Vec<_>>(),
            vec![
                (
                    ControlMutationEventKind::Input,
                    ControlMutationSource::SuggestionPicker,
                ),
                (
                    ControlMutationEventKind::Change,
                    ControlMutationSource::SuggestionPicker,
                ),
            ]
        );
    }

    #[test]
    fn session_reflows_scripted_output_and_normalized_measurements() {
        struct LiveValueFetcher;

        impl BrowserResourceFetcher for LiveValueFetcher {
            fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String> {
                Ok(BrowserFetchResponse::new(
                    url,
                    200,
                    Some("text/html".into()),
                    b"<form><input id='quantity' value='4'><output id='total' for='quantity'>0</output></form>\
                      <meter id='quality' min='0' max='10' low='3' high='7' optimum='9' value='8'>8</meter>\
                      <progress id='load' max='5'>Loading</progress>"
                        .to_vec(),
                ))
            }
        }

        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(420.0, 160.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/live", 160.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &LiveValueFetcher)
            .unwrap();

        session
            .recalculate_output(
                "live:0:id:total",
                |dependencies| format!("${}", dependencies[0].value),
                &pipeline,
            )
            .unwrap();
        session
            .set_live_value("live:2:id:load", Some("2"), &pipeline)
            .unwrap();
        assert_eq!(
            session.live_value_state("live:0:id:total").unwrap().text,
            "$4"
        );
        assert_eq!(
            session
                .live_value_state("live:1:id:quality")
                .unwrap()
                .meter_region,
            Some(MeterValueRegion::Optimum)
        );
        assert_eq!(
            session.live_value_state("live:2:id:load").unwrap().position,
            Some(0.4)
        );
    }

    #[test]
    fn session_routes_grouped_details_pointer_keyboard_and_accessibility_actions() {
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<details hidden><summary>Hidden</summary></details>\
                  <details id='first' name='group' open><summary>First</summary><p>One</p></details>\
                  <details id='second' name='group'><summary>Second</summary><p>Two</p></details>\
                  <details id='fallback'><p>Three</p></details>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(420.0, 200.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/details", 200.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        let states = session.disclosure_accessibility_states();
        assert_eq!(states.len(), 3);
        assert!(states[0].open);
        assert_eq!(states[2].name, "Details");
        let second = session.viewport().unwrap().page().paint.disclosures[1].clone();
        assert!(session
            .activate_page_interaction(second.x + 1.0, second.y + 1.0, &pipeline, &fetcher,)
            .unwrap());
        let states = session.disclosure_accessibility_states();
        assert!(!states[0].open);
        assert!(states[1].open);

        assert!(session
            .page_key_down_with_shift_and_submit(ControlKey::Space, false, &pipeline, &fetcher,)
            .unwrap());
        assert!(!session.disclosure_accessibility_states()[1].open);
        assert!(
            session
                .disclosure_accessibility_action(
                    "disclosure:id:first",
                    DisclosureAccessibilityAction::Open,
                    &pipeline,
                )
                .unwrap()
                .open
        );
    }

    #[test]
    fn session_owns_dialog_and_popover_top_layer_transactions() {
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<div id='outside-focus' tabindex='0'>Outside</div>\
                  <button id='open' commandfor='confirm' command='show-modal'>Open</button>\
                  <button id='menu-button' popovertarget='menu'>Menu</button>\
                  <dialog id='confirm' closedby='any' aria-label='Confirm choice'>\
                    <input id='inside'><div id='dialog-help' tabindex='0'>Help</div>\
                    <button commandfor='confirm' command='close'>Close</button>\
                  </dialog><div id='menu' popover='auto' aria-label='Actions'>Actions</div>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(480.0, 240.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/layers", 240.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        assert!(session
            .top_layer_accessibility_states()
            .iter()
            .all(|surface| !surface.open));
        let open = session
            .viewport()
            .unwrap()
            .page()
            .paint
            .controls
            .iter()
            .find(|control| control.key == "control:0:id:open")
            .unwrap()
            .clone();
        assert!(session
            .activate_page_interaction(open.x + 1.0, open.y + 1.0, &pipeline, &fetcher)
            .unwrap());
        let dialog = session
            .top_layer_accessibility_states()
            .into_iter()
            .find(|surface| surface.kind == "dialog")
            .unwrap();
        assert!(dialog.open && dialog.modal && dialog.topmost);
        assert_eq!(
            session.controls().focused_key(),
            Some("control:2:id:inside")
        );
        let modal_focus = session.page_focus_accessibility_states();
        assert_eq!(modal_focus.len(), 3);
        assert!(modal_focus
            .iter()
            .any(|state| state.key == "focus:id:dialog-help"));
        assert!(modal_focus
            .iter()
            .all(|state| state.key != "focus:id:outside-focus"
                && state.key != "control:0:id:open"
                && state.key != "control:1:id:menu-button"));

        assert!(session
            .activate_page_interaction(470.0, 230.0, &pipeline, &fetcher)
            .unwrap());
        assert!(
            !session
                .top_layer_accessibility_states()
                .into_iter()
                .find(|surface| surface.kind == "dialog")
                .unwrap()
                .open
        );
        assert_eq!(session.controls().focused_key(), Some("control:0:id:open"));

        assert!(session.top_layer_accessibility_action(
            "top-layer:id:menu",
            TopLayerAccessibilityAction::ShowPopover,
            &pipeline,
        ));
        assert!(session
            .page_key_down_with_shift_and_submit(ControlKey::Escape, false, &pipeline, &fetcher,)
            .unwrap());
        assert!(
            !session
                .top_layer_accessibility_states()
                .into_iter()
                .find(|surface| surface.kind == "popover")
                .unwrap()
                .open
        );
        assert!(session.top_layer_diagnostics().is_empty());
    }

    #[test]
    fn session_resolves_access_keys_in_document_order_through_shared_activation() {
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<a id='first' accesskey='g' href='/first'>First</a>\
                  <a id='duplicate' accesskey='G' href='/duplicate'>Duplicate</a>\
                  <button id='disabled' accesskey='x' disabled>Disabled</button>\
                  <div tabindex='0' accesskey='bad'>Invalid</div>\
                  <div id='focus-only' tabindex='-1' accesskey='f'>Focus only</div>\
                  <label accesskey='l' for='named'>Name</label><input id='named'>\
                  <details id='details'><summary accesskey='d'>Details</summary><p>Body</p></details>\
                  <button id='menu-button' accesskey='m' popovertarget='menu'>Menu</button>\
                  <div id='menu' popover='auto'><button accesskey='i'>Inside</button></div>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(480.0, 240.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/access", 240.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        let candidates = session.access_key_candidates();
        assert_eq!(
            candidates
                .iter()
                .map(|candidate| (candidate.access_key.as_str(), candidate.conflict))
                .collect::<Vec<_>>(),
            vec![
                ("g", false),
                ("g", true),
                ("f", false),
                ("l", false),
                ("d", false),
                ("m", false)
            ]
        );
        assert_eq!(
            session
                .access_key_diagnostics()
                .iter()
                .map(|diagnostic| diagnostic.code.as_str())
                .collect::<Vec<_>>(),
            vec!["duplicate-access-key", "invalid-access-key"]
        );
        assert!(session
            .access_key_and_submit("F", &pipeline, &fetcher)
            .unwrap());
        assert!(session
            .access_key_candidates()
            .iter()
            .any(|candidate| candidate.key == "focus:id:focus-only" && candidate.focused));
        assert!(session
            .access_key_and_submit("l", &pipeline, &fetcher)
            .unwrap());
        assert_eq!(session.controls().focused_key(), Some("control:1:id:named"));

        assert!(session
            .access_key_and_submit("d", &pipeline, &fetcher)
            .unwrap());
        assert!(session.disclosure_accessibility_states()[0].open);
        assert!(session
            .access_key_and_submit("m", &pipeline, &fetcher)
            .unwrap());
        assert!(session
            .top_layer_accessibility_states()
            .iter()
            .any(|surface| surface.kind == "popover" && surface.open));
        assert!(session
            .access_key_candidates()
            .iter()
            .any(|candidate| candidate.access_key == "i"));
    }

    #[test]
    fn fragment_navigation_stays_in_document_and_uses_decoded_id_and_name_targets() {
        let requests = RefCell::new(Vec::new());
        let fetcher = |url: &str| {
            requests.borrow_mut().push(url.to_string());
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<p>Top</p><div style='height:260px'></div>\
                  <p id='section two'>Decoded target</p><div style='height:180px'></div>\
                  <a name='legacy'>Legacy target</a>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(320.0, 100.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new("http://example.test/page#section%20two", 100.0);

        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(requests.borrow().as_slice(), ["http://example.test/page"]);
        let state = session.fragment_navigation_state().unwrap();
        assert_eq!(state.fragment.as_deref(), Some("section two"));
        assert!(state.target_found && state.scroll_offset_y > 0.0);

        session
            .execute(
                BrowserNavigation::Navigate("http://example.test/page#legacy".into()),
                &pipeline,
                &fetcher,
            )
            .unwrap();
        assert_eq!(
            requests.borrow().len(),
            1,
            "same-document links must not fetch"
        );
        assert!(session
            .visited_links()
            .contains("http://example.test/page#legacy"));
        assert!(session.fragment_navigation_state().unwrap().target_found);
        let legacy_offset = session.scroll_metrics().unwrap().offset_y;

        session
            .execute(
                BrowserNavigation::Navigate("http://example.test/page#missing".into()),
                &pipeline,
                &fetcher,
            )
            .unwrap();
        assert!(!session.fragment_navigation_state().unwrap().target_found);
        assert_eq!(session.scroll_metrics().unwrap().offset_y, legacy_offset);

        session
            .execute(
                BrowserNavigation::Navigate("http://example.test/page#".into()),
                &pipeline,
                &fetcher,
            )
            .unwrap();
        assert_eq!(session.scroll_metrics().unwrap().offset_y, 0.0);

        session
            .execute(BrowserNavigation::Back, &pipeline, &fetcher)
            .unwrap();
        assert!(!session.fragment_navigation_state().unwrap().target_found);
        session
            .execute(BrowserNavigation::Back, &pipeline, &fetcher)
            .unwrap();
        assert!(session.fragment_navigation_state().unwrap().target_found);
        assert_eq!(session.scroll_metrics().unwrap().offset_y, legacy_offset);
        session
            .execute(BrowserNavigation::Forward, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(
            requests.borrow().len(),
            1,
            "history traversal must not fetch"
        );
    }

    #[test]
    fn image_map_accessibility_activation_shares_navigation_target_policy() {
        let start = "http://example.test/map";
        let fetcher = |url: &str| {
            let body = if url == start {
                "<img src='plan.gif' width='200' height='100' usemap='#zones'>\
                 <map name='zones'>\
                   <area id='details' shape='rect' coords='0,0,80,100' href='/details' alt='Details'>\
                   <area id='preview' shape='circle' coords='150,50,30' href='/preview' alt='Preview' target='_blank'>\
                 </map>"
            } else {
                "<p>Destination</p>"
            };
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                body.as_bytes().to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(260.0, 160.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(start, 160.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(
            session.image_map_accessibility_states(),
            vec![
                ImageMapAccessibilityState {
                    key: "image-map:index:0:map:zones:id:details".into(),
                    name: "Details".into(),
                    url: "http://example.test/details".into(),
                },
                ImageMapAccessibilityState {
                    key: "image-map:index:0:map:zones:id:preview".into(),
                    name: "Preview".into(),
                    url: "http://example.test/preview".into(),
                },
            ]
        );
        session
            .activate_image_map_area(
                "image-map:index:0:map:zones:id:preview",
                &pipeline,
                &fetcher,
            )
            .unwrap();
        let Some(BrowserHostEffect::OpenBrowsingContext(request)) = session.take_host_effect()
        else {
            panic!("blank image-map target should become a bounded host effect");
        };
        assert_eq!(request.request.url, "http://example.test/preview");
        assert_eq!(request.target, BrowserBrowsingContextTarget::Blank);

        session
            .activate_image_map_area(
                "image-map:index:0:map:zones:id:details",
                &pipeline,
                &fetcher,
            )
            .unwrap();
        assert_eq!(
            session.history().current_url(),
            Some("http://example.test/details")
        );
    }

    #[test]
    fn sequential_focus_orders_mixed_page_targets_and_keyboard_activates_links() {
        let start = "http://example.test/focus";
        let fetcher = |url: &str| {
            let body = if url == start {
                "<a id='natural' href='/next'>Natural link</a>\
                 <button id='later' tabindex='2'>Later button</button>\
                 <details id='info'><summary tabindex='1'>More info</summary><p>Body</p></details>\
                 <input id='skipped' tabindex='-1' value='Skipped'>\
                 <button id='disabled' disabled>Disabled</button>"
            } else {
                "<p>Destination</p>"
            };
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                body.as_bytes().to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(260.0, 120.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(start, 120.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        let states = session.page_focus_accessibility_states();
        assert_eq!(
            states
                .iter()
                .map(|state| (state.role.as_str(), state.tab_index))
                .collect::<Vec<_>>(),
            vec![("disclosure", 1), ("button", 2), ("link", 0)]
        );
        assert_eq!(
            states
                .iter()
                .map(|state| state.name.as_str())
                .collect::<Vec<_>>(),
            vec!["More info", "Later button", "Natural link"]
        );

        for expected in ["disclosure", "button", "link"] {
            assert!(session
                .page_key_down_with_shift_and_submit(ControlKey::Tab, false, &pipeline, &fetcher,)
                .unwrap());
            assert_eq!(
                session
                    .page_focus_accessibility_states()
                    .into_iter()
                    .find(|state| state.focused)
                    .unwrap()
                    .role,
                expected
            );
        }
        assert!(session
            .viewport()
            .unwrap()
            .page()
            .paint
            .scene
            .instructions
            .iter()
            .any(|instruction| matches!(
                instruction,
                PaintInstruction::Group(group)
                    if group.base.id.as_deref().is_some_and(|id| id.starts_with(PAGE_FOCUS_OVERLAY_PREFIX))
            )));
        assert!(session
            .page_key_down_with_shift_and_submit(ControlKey::Tab, true, &pipeline, &fetcher,)
            .unwrap());
        assert_eq!(
            session
                .page_focus_accessibility_states()
                .into_iter()
                .find(|state| state.focused)
                .unwrap()
                .role,
            "button"
        );
        assert!(session
            .page_key_down_with_shift_and_submit(ControlKey::Tab, false, &pipeline, &fetcher,)
            .unwrap());
        assert!(session
            .page_key_down_with_shift_and_submit(ControlKey::Enter, false, &pipeline, &fetcher,)
            .unwrap());
        assert_eq!(
            session.history().current_url(),
            Some("http://example.test/next")
        );
    }

    #[test]
    fn sequential_focus_includes_generic_targets_and_image_map_areas() {
        let start = "http://example.test/extended-focus";
        let fetcher = |url: &str| {
            let body = if url == start {
                "<div id='action' role='button' tabindex='2' aria-label='Run report'>Run</div>\
                 <section id='editor' contenteditable aria-label='Notes'>Draft</section>\
                 <img id='plan' src='plan.gif' width='200' height='100' usemap='#zones'>\
                 <map name='zones'>\
                   <area id='first' tabindex='1' shape='rect' coords='0,0,80,100' href='/first' alt='First zone'>\
                   <area id='second' shape='rect' coords='80,0,200,100' href='/second' alt='Second zone'>\
                 </map>\
                 <a id='natural' href='/next'>Natural link</a>\
                 <div id='skipped' tabindex='-1'>Skipped</div>"
            } else {
                "<p>Destination</p>"
            };
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                body.as_bytes().to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(300.0, 220.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(start, 220.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        let states = session.page_focus_accessibility_states();
        assert_eq!(
            states
                .iter()
                .map(|state| (state.role.as_str(), state.name.as_str(), state.tab_index))
                .collect::<Vec<_>>(),
            vec![
                ("link", "First zone", 1),
                ("button", "Run report", 2),
                ("textbox", "Notes", 0),
                ("link", "Second zone", 0),
                ("link", "Natural", 0),
            ]
        );

        for expected_key in [
            "image-map:id:plan:map:zones:id:first",
            "focus:id:action",
            "focus:id:editor",
            "image-map:id:plan:map:zones:id:second",
        ] {
            assert!(session
                .page_key_down_with_shift_and_submit(ControlKey::Tab, false, &pipeline, &fetcher,)
                .unwrap());
            assert_eq!(
                session
                    .page_focus_accessibility_states()
                    .into_iter()
                    .find(|state| state.focused)
                    .unwrap()
                    .key,
                expected_key
            );
        }
        assert!(session
            .page_key_down_with_shift_and_submit(ControlKey::Enter, false, &pipeline, &fetcher)
            .unwrap());
        assert_eq!(
            session.history().current_url(),
            Some("http://example.test/second")
        );
    }

    #[test]
    fn contenteditable_transactions_share_host_input_without_form_ownership() {
        let start = "http://example.test/editing";
        let fetcher = |url: &str| {
            Ok(BrowserFetchResponse::new(
                url,
                200,
                Some("text/html".into()),
                b"<input id='form-value' value='untouched'>\
                  <section id='notes' contenteditable='plaintext-only' aria-label='Notes'>Draft</section>"
                    .to_vec(),
            ))
        };
        let theme = mosaic_html_theme();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            HtmlPaintViewport::new(320.0, 180.0, 1.0),
            &MonoMeasurer,
            &FakeShaper,
            &FakeMetrics,
            &FakeResolver,
        );
        let mut session = BrowserSession::new(start, 180.0);
        session
            .execute(BrowserNavigation::Home, &pipeline, &fetcher)
            .unwrap();

        assert_eq!(session.contenteditable_states().len(), 1);
        session.focus_page(false, &pipeline).unwrap();
        session.focus_page(false, &pipeline).unwrap();
        assert!(
            session.contenteditable_states()[0].focused,
            "Tab should transfer the common input seam to the editing host"
        );

        session
            .control_key_down(ControlKey::SelectAll, &pipeline)
            .unwrap();
        session.control_text_input("Shared", &pipeline).unwrap();
        assert_eq!(session.contenteditable_states()[0].value, "Shared");
        assert_eq!(
            session
                .controls()
                .control("control:0:id:form-value")
                .unwrap()
                .value,
            "untouched",
            "arbitrary editable DOM must not enter form-control state"
        );

        session
            .control_set_selection("focus:id:notes", 0, 6, &pipeline)
            .unwrap();
        assert_eq!(session.control_copy().as_deref(), Some("Shared"));
        assert_eq!(session.control_cut(&pipeline).as_deref(), Some("Shared"));
        session
            .control_paste_payload(
                &ControlClipboardPayload {
                    plain_text: None,
                    html: Some("<b>Restored</b>".into()),
                },
                &pipeline,
            )
            .unwrap();
        assert_eq!(session.contenteditable_states()[0].value, "Restored");

        session.control_update_composition("界", &pipeline).unwrap();
        assert!(session.focused_ime_candidate_rect().is_some());
        session.control_commit_composition(&pipeline).unwrap();
        assert_eq!(session.contenteditable_states()[0].value, "Restored界");
        session
            .control_key_down(ControlKey::Undo, &pipeline)
            .unwrap();
        assert_eq!(session.contenteditable_states()[0].value, "Restored");
        session
            .control_accessibility_action(
                ControlAccessibilityAction::SetValue("Accessible".into()),
                &pipeline,
            )
            .unwrap();
        assert_eq!(session.contenteditable_states()[0].value, "Accessible");
        assert!(session
            .viewport()
            .unwrap()
            .page()
            .paint
            .scene
            .instructions
            .iter()
            .any(|instruction| matches!(
                instruction,
                PaintInstruction::Group(group)
                    if group.base.id.as_deref() == Some("venture-editor:focus:id:notes")
            )));
        assert!(session.contenteditable_diagnostics().is_empty());

        session
            .execute(
                BrowserNavigation::Navigate("http://example.test/other".into()),
                &pipeline,
                &fetcher,
            )
            .unwrap();
        session
            .execute(BrowserNavigation::Back, &pipeline, &fetcher)
            .unwrap();
        assert_eq!(
            session.contenteditable_states()[0].value,
            "Accessible",
            "editing state should restore by history-entry identity"
        );
        assert!(session
            .history_restoration_state()
            .is_some_and(|state| state.restored_editing_state));
    }
}
