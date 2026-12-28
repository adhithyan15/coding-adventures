//! # barcode-layout-1d
//!
//! Shared layout crate for linear barcode symbologies in Rust.
//!
//! This crate owns the reusable seam between symbology logic and the paint
//! pipeline:
//!
//! ```text
//! barcode package
//!   -> Barcode1DRun[]
//!   -> compute_barcode_1d_layout()
//!   -> layout_barcode_1d()
//!   -> PaintScene
//!   -> paint-metal / paint-vm-direct2d / paint-vm-gdi
//!   -> PixelContainer
//!   -> paint-codec-png
//! ```
//!
//! ## Text is injected, never built here
//!
//! Drawing the bars is pure arithmetic. Drawing the digits *under* the bars is
//! not: somebody has to find a font and measure it, and on a desktop that means
//! CoreText, DirectWrite or Cairo -- host libraries this crate must not reach on
//! its own (and which do not exist at all on `wasm32-unknown-unknown`).
//!
//! So the crate asks for the one thing it needs, a [`LabelShaper`], as a
//! parameter of [`layout_barcode_1d`]:
//!
//! ```text
//! application boundary                         this crate
//! --------------------                         ----------
//! NativeResolver --+
//! NativeMetrics  --+-> FontStackLabelShaper --> Option<&dyn LabelShaper>
//! NativeShaper   --+
//! (or a fake, or a web canvas, or `None` for bars only)
//! ```
//!
//! There is no default. Asking for text while passing `None` is a typed error,
//! not a quiet fallback.

pub const VERSION: &str = "0.2.0";

use paint_instructions::{
    GlyphPosition, PaintBase, PaintGlyphRun, PaintInstruction, PaintRect, PaintScene,
};
use std::collections::HashMap;
use text_interfaces::{
    FontMetrics, FontQuery, FontResolutionError, FontResolver, FontStretch, FontStyle, FontWeight,
    ShapeOptions, ShapedText, ShapingError, TextShaper,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Barcode1DRunColor {
    Bar,
    Space,
}

impl Barcode1DRunColor {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Space => "space",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Barcode1DRunRole {
    Data,
    Start,
    Stop,
    Guard,
    Check,
    InterCharacterGap,
}

impl Barcode1DRunRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Data => "data",
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Guard => "guard",
            Self::Check => "check",
            Self::InterCharacterGap => "inter-character-gap",
        }
    }

    fn symbol_role(&self) -> Option<Barcode1DSymbolRole> {
        match self {
            Self::Data => Some(Barcode1DSymbolRole::Data),
            Self::Start => Some(Barcode1DSymbolRole::Start),
            Self::Stop => Some(Barcode1DSymbolRole::Stop),
            Self::Guard => Some(Barcode1DSymbolRole::Guard),
            Self::Check => Some(Barcode1DSymbolRole::Check),
            Self::InterCharacterGap => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Barcode1DSymbolRole {
    Data,
    Start,
    Stop,
    Guard,
    Check,
}

impl Barcode1DSymbolRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Data => "data",
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Guard => "guard",
            Self::Check => "check",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Barcode1DRun {
    pub color: Barcode1DRunColor,
    pub modules: u32,
    pub source_label: String,
    pub source_index: isize,
    pub role: Barcode1DRunRole,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Barcode1DSymbolLayout {
    pub label: String,
    pub start_module: u32,
    pub end_module: u32,
    pub source_index: isize,
    pub role: Barcode1DSymbolRole,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Barcode1DLayout {
    pub left_quiet_zone_modules: u32,
    pub right_quiet_zone_modules: u32,
    pub content_modules: u32,
    pub total_modules: u32,
    pub symbol_layouts: Vec<Barcode1DSymbolLayout>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Barcode1DSymbolDescriptor {
    pub label: String,
    pub modules: u32,
    pub source_index: isize,
    pub role: Barcode1DSymbolRole,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Barcode1DLayoutTarget {
    NativePaintVm,
    CanvasPaintVm,
    DomPaintVm,
}

impl Barcode1DLayoutTarget {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NativePaintVm => "native-paint-vm",
            Self::CanvasPaintVm => "canvas-paint-vm",
            Self::DomPaintVm => "dom-paint-vm",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Barcode1DRenderConfig {
    pub layout_target: Barcode1DLayoutTarget,
    pub module_width: f64,
    pub bar_height: f64,
    pub quiet_zone_modules: u32,
    pub include_human_readable_text: bool,
    pub text_font_size: f64,
    pub text_margin: f64,
    pub foreground: String,
    pub background: String,
}

impl Default for Barcode1DRenderConfig {
    fn default() -> Self {
        Self {
            layout_target: Barcode1DLayoutTarget::NativePaintVm,
            module_width: 4.0,
            bar_height: 120.0,
            quiet_zone_modules: 10,
            include_human_readable_text: false,
            text_font_size: 16.0,
            text_margin: 8.0,
            foreground: "#000000".to_string(),
            background: "#ffffff".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct PaintBarcode1DOptions {
    pub render_config: Barcode1DRenderConfig,
    pub human_readable_text: Option<String>,
    pub metadata: HashMap<String, String>,
    pub label: Option<String>,
    pub symbols: Option<Vec<Barcode1DSymbolDescriptor>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunsFromBinaryPatternOptions {
    pub source_label: String,
    pub source_index: isize,
    pub role: Barcode1DRunRole,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunsFromWidthPatternOptions {
    pub source_label: String,
    pub source_index: isize,
    pub role: Barcode1DRunRole,
    pub narrow_modules: u32,
    pub wide_modules: u32,
    pub narrow_marker: char,
    pub wide_marker: char,
    pub starting_color: Barcode1DRunColor,
}

const MAX_PATTERN_SCALARS: usize = 65_567;
const MAX_RUNS: usize = 40_979;
const MAX_CONTENT_MODULES: u32 = 65_567;
const MAX_QUIET_ZONE_MODULES: u32 = 4_096;
const MAX_SYMBOLS: usize = 40_979;
const MAX_LABEL_SCALARS: usize = 4_096;
const MAX_METADATA_ENTRIES: usize = 64;
const MAX_METADATA_KEY_SCALARS: usize = 128;
const MAX_METADATA_VALUE_SCALARS: usize = 4_096;
const MAX_METADATA_UTF8_BYTES: usize = 65_536;
const MAX_RENDER_DIMENSION: u32 = 8_192;
const MAX_COLOR_SCALARS: usize = 128;
/// Upper bound on the glyphs accepted back from an injected shaper for one
/// label. A label holds at most `MAX_LABEL_SCALARS` characters; four glyphs per
/// character is generous even for scripts that decompose.
const MAX_LABEL_GLYPHS: usize = 4 * MAX_LABEL_SCALARS;

fn validate_source_v1(label: &str, source_index: isize) -> Result<(), String> {
    if label.chars().count() > MAX_LABEL_SCALARS
        || source_index < i32::MIN as isize
        || source_index > i32::MAX as isize
    {
        return Err("invalid-source-attribution".to_string());
    }
    Ok(())
}

fn validate_runs_v1(runs: &[Barcode1DRun]) -> Result<u32, String> {
    if runs.len() > MAX_RUNS {
        return Err("too-many-runs".to_string());
    }
    let mut content = 0u32;
    for (index, run) in runs.iter().enumerate() {
        validate_source_v1(&run.source_label, run.source_index)?;
        if run.modules == 0 {
            return Err("invalid-module-count".to_string());
        }
        if index > 0 && runs[index - 1].color == run.color {
            return Err("non-alternating-runs".to_string());
        }
        content = content
            .checked_add(run.modules)
            .ok_or_else(|| "content-too-wide".to_string())?;
        if content > MAX_CONTENT_MODULES {
            return Err("content-too-wide".to_string());
        }
    }
    Ok(content)
}

/// Strict portable-v1 binary-pattern adapter.
pub fn expand_binary_v1(
    pattern: &str,
    options: &RunsFromBinaryPatternOptions,
) -> Result<Vec<Barcode1DRun>, String> {
    let scalar_count = pattern.chars().count();
    if scalar_count > MAX_PATTERN_SCALARS {
        return Err("pattern-too-long".to_string());
    }
    if pattern.is_empty() {
        return Err("empty-pattern".to_string());
    }
    validate_source_v1(&options.source_label, options.source_index)?;

    let mut tokens = pattern.chars();
    let mut current = tokens.next().expect("nonempty pattern");
    let mut width = 1u32;
    let mut runs = Vec::new();
    for token in tokens {
        if token == current {
            width = width
                .checked_add(1)
                .ok_or_else(|| "content-too-wide".to_string())?;
            continue;
        }
        if current != '0' && current != '1' {
            return Err("invalid-binary-token".to_string());
        }
        if runs.len() >= MAX_RUNS {
            return Err("too-many-runs".to_string());
        }
        runs.push(Barcode1DRun {
            color: if current == '1' {
                Barcode1DRunColor::Bar
            } else {
                Barcode1DRunColor::Space
            },
            modules: width,
            source_label: options.source_label.clone(),
            source_index: options.source_index,
            role: options.role.clone(),
        });
        current = token;
        width = 1;
    }
    if current != '0' && current != '1' {
        return Err("invalid-binary-token".to_string());
    }
    if runs.len() >= MAX_RUNS {
        return Err("too-many-runs".to_string());
    }
    runs.push(Barcode1DRun {
        color: if current == '1' {
            Barcode1DRunColor::Bar
        } else {
            Barcode1DRunColor::Space
        },
        modules: width,
        source_label: options.source_label.clone(),
        source_index: options.source_index,
        role: options.role.clone(),
    });
    validate_runs_v1(&runs)?;
    Ok(runs)
}

/// Strict portable-v1 width-pattern adapter.
pub fn expand_width_v1(
    pattern: &str,
    options: &RunsFromWidthPatternOptions,
) -> Result<Vec<Barcode1DRun>, String> {
    let scalar_count = pattern.chars().count();
    if scalar_count > MAX_PATTERN_SCALARS {
        return Err("pattern-too-long".to_string());
    }
    if pattern.is_empty() {
        return Err("empty-pattern".to_string());
    }
    if options.narrow_marker == options.wide_marker {
        return Err("invalid-marker-configuration".to_string());
    }
    if options.narrow_modules == 0 || options.wide_modules == 0 {
        return Err("invalid-module-count".to_string());
    }
    validate_source_v1(&options.source_label, options.source_index)?;

    let mut runs = Vec::new();
    let mut color = options.starting_color.clone();
    let mut content = 0u32;
    for marker in pattern.chars() {
        let modules = if marker == options.narrow_marker {
            options.narrow_modules
        } else if marker == options.wide_marker {
            options.wide_modules
        } else {
            return Err("invalid-width-token".to_string());
        };
        if runs.len() >= MAX_RUNS {
            return Err("too-many-runs".to_string());
        }
        runs.push(Barcode1DRun {
            color: color.clone(),
            modules,
            source_label: options.source_label.clone(),
            source_index: options.source_index,
            role: options.role.clone(),
        });
        content = content
            .checked_add(modules)
            .ok_or_else(|| "content-too-wide".to_string())?;
        if content > MAX_CONTENT_MODULES {
            return Err("content-too-wide".to_string());
        }
        color = match color {
            Barcode1DRunColor::Bar => Barcode1DRunColor::Space,
            Barcode1DRunColor::Space => Barcode1DRunColor::Bar,
        };
    }
    Ok(runs)
}

/// Strict portable-v1 module-space layout adapter.
pub fn compute_layout_v1(
    runs: &[Barcode1DRun],
    quiet_zone_modules: u32,
    descriptors: Option<&[Barcode1DSymbolDescriptor]>,
) -> Result<Barcode1DLayout, String> {
    let content_modules = validate_runs_v1(runs)?;
    if quiet_zone_modules == 0 || quiet_zone_modules > MAX_QUIET_ZONE_MODULES {
        return Err("invalid-quiet-zone".to_string());
    }
    let total_modules = quiet_zone_modules
        .checked_add(content_modules)
        .and_then(|value| value.checked_add(quiet_zone_modules))
        .ok_or_else(|| "content-too-wide".to_string())?;
    let mut symbol_layouts = Vec::new();

    if let Some(symbols) = descriptors {
        if symbols.len() > MAX_SYMBOLS {
            return Err("too-many-symbols".to_string());
        }
        let mut cursor = 0u32;
        for symbol in symbols {
            if symbol.modules == 0 {
                return Err("invalid-module-count".to_string());
            }
            validate_source_v1(&symbol.label, symbol.source_index)?;
            let end = cursor
                .checked_add(symbol.modules)
                .ok_or_else(|| "symbol-width-mismatch".to_string())?;
            symbol_layouts.push(Barcode1DSymbolLayout {
                label: symbol.label.clone(),
                start_module: cursor,
                end_module: end,
                source_index: symbol.source_index,
                role: symbol.role.clone(),
            });
            cursor = end;
        }
        if cursor != content_modules {
            return Err("symbol-width-mismatch".to_string());
        }
    } else {
        let mut cursor = 0u32;
        let mut current: Option<(String, isize, Barcode1DSymbolRole, u32)> = None;
        for run in runs {
            if let Some(role) = run.role.symbol_role() {
                let same = current
                    .as_ref()
                    .is_some_and(|(label, index, current_role, _)| {
                        label == &run.source_label
                            && *index == run.source_index
                            && current_role == &role
                    });
                if !same {
                    if let Some((label, source_index, old_role, start)) = current.take() {
                        symbol_layouts.push(Barcode1DSymbolLayout {
                            label,
                            start_module: start,
                            end_module: cursor,
                            source_index,
                            role: old_role,
                        });
                    }
                    current = Some((run.source_label.clone(), run.source_index, role, cursor));
                }
            }
            cursor = cursor
                .checked_add(run.modules)
                .ok_or_else(|| "content-too-wide".to_string())?;
        }
        if let Some((label, source_index, role, start)) = current {
            symbol_layouts.push(Barcode1DSymbolLayout {
                label,
                start_module: start,
                end_module: cursor,
                source_index,
                role,
            });
        }
        if symbol_layouts.len() > MAX_SYMBOLS {
            return Err("too-many-symbols".to_string());
        }
    }

    Ok(Barcode1DLayout {
        left_quiet_zone_modules: quiet_zone_modules,
        right_quiet_zone_modules: quiet_zone_modules,
        content_modules,
        total_modules,
        symbol_layouts,
    })
}

fn strict_render_dimension(value: f64) -> Option<u32> {
    if value.is_finite()
        && value.fract() == 0.0
        && value >= 1.0
        && value <= MAX_RENDER_DIMENSION as f64
    {
        Some(value as u32)
    } else {
        None
    }
}

struct ForbiddenPortableResolver;

impl FontResolver for ForbiddenPortableResolver {
    type Handle = ();

    fn resolve(&self, _query: &FontQuery) -> Result<Self::Handle, FontResolutionError> {
        panic!("portable barcode projection must not exercise native font resolution")
    }
}

/// Test seam proving that portable-v1 text rejection precedes resolver authority.
///
/// This is deliberately hidden from the rendered API documentation. Portable
/// callers should use [`project_scene_v1`]; conformance tests inject a resolver
/// whose calls are counted so the pre-backend contract is observable.
#[doc(hidden)]
pub fn project_scene_v1_with_resolver_probe<R: FontResolver>(
    runs: &[Barcode1DRun],
    options: &PaintBarcode1DOptions,
    _resolver: &R,
) -> Result<PaintScene, String> {
    if options.render_config.include_human_readable_text || options.human_readable_text.is_some() {
        return Err("human-readable-text-unsupported".to_string());
    }
    let module_width = strict_render_dimension(options.render_config.module_width)
        .ok_or_else(|| "invalid-render-config".to_string())?;
    let bar_height = strict_render_dimension(options.render_config.bar_height)
        .ok_or_else(|| "invalid-render-config".to_string())?;
    if options.render_config.foreground.chars().count() > MAX_COLOR_SCALARS
        || options.render_config.background.chars().count() > MAX_COLOR_SCALARS
    {
        return Err("invalid-render-config".to_string());
    }
    let layout = compute_layout_v1(
        runs,
        options.render_config.quiet_zone_modules,
        options.symbols.as_deref(),
    )?;
    if options.metadata.len() > MAX_METADATA_ENTRIES {
        return Err("metadata-too-large".to_string());
    }
    let label = options.label.as_deref().unwrap_or("1D barcode");
    if label.chars().count() > MAX_LABEL_SCALARS {
        return Err("metadata-too-large".to_string());
    }
    let mut metadata_bytes = 0usize;
    for (key, value) in &options.metadata {
        if key.chars().count() > MAX_METADATA_KEY_SCALARS
            || value.chars().count() > MAX_METADATA_VALUE_SCALARS
        {
            return Err("metadata-too-large".to_string());
        }
        metadata_bytes = metadata_bytes
            .checked_add(key.len())
            .and_then(|size| size.checked_add(value.len()))
            .ok_or_else(|| "metadata-too-large".to_string())?;
        if metadata_bytes > MAX_METADATA_UTF8_BYTES {
            return Err("metadata-too-large".to_string());
        }
    }
    let scene_width = layout
        .total_modules
        .checked_mul(module_width)
        .ok_or_else(|| "invalid-render-config".to_string())?;
    let mut instructions = Vec::new();
    let mut cursor = layout.left_quiet_zone_modules;
    for run in runs {
        let end = cursor
            .checked_add(run.modules)
            .ok_or_else(|| "content-too-wide".to_string())?;
        if run.color == Barcode1DRunColor::Bar {
            let x = cursor
                .checked_mul(module_width)
                .ok_or_else(|| "invalid-render-config".to_string())?;
            let width = run
                .modules
                .checked_mul(module_width)
                .ok_or_else(|| "invalid-render-config".to_string())?;
            let mut rectangle = PaintRect::filled(
                x as f64,
                0.0,
                width as f64,
                bar_height as f64,
                &options.render_config.foreground,
            );
            rectangle.base.metadata = Some(HashMap::from([
                ("sourceLabel".to_string(), run.source_label.clone()),
                ("sourceIndex".to_string(), run.source_index.to_string()),
                ("role".to_string(), run.role.as_str().to_string()),
                ("moduleStart".to_string(), cursor.to_string()),
                ("moduleEnd".to_string(), end.to_string()),
            ]));
            instructions.push(PaintInstruction::Rect(rectangle));
        }
        cursor = end;
    }
    let mut metadata = options.metadata.clone();
    metadata.insert("label".to_string(), label.to_string());
    metadata.insert(
        "leftQuietZoneModules".to_string(),
        layout.left_quiet_zone_modules.to_string(),
    );
    metadata.insert(
        "rightQuietZoneModules".to_string(),
        layout.right_quiet_zone_modules.to_string(),
    );
    metadata.insert(
        "contentModules".to_string(),
        layout.content_modules.to_string(),
    );
    metadata.insert("totalModules".to_string(), layout.total_modules.to_string());
    metadata.insert("moduleWidthPx".to_string(), module_width.to_string());
    metadata.insert("barHeightPx".to_string(), bar_height.to_string());
    metadata.insert("sceneWidthPx".to_string(), scene_width.to_string());
    metadata.insert("sceneHeightPx".to_string(), bar_height.to_string());
    metadata.insert(
        "symbolCount".to_string(),
        layout.symbol_layouts.len().to_string(),
    );

    let mut scene = PaintScene::new(scene_width as f64, bar_height as f64);
    scene.background = options.render_config.background.clone();
    scene.instructions = instructions;
    scene.metadata = Some(metadata);
    Ok(scene)
}

/// Strict portable-v1 rectangle-scene adapter.
pub fn project_scene_v1(
    runs: &[Barcode1DRun],
    options: &PaintBarcode1DOptions,
) -> Result<PaintScene, String> {
    project_scene_v1_with_resolver_probe(runs, options, &ForbiddenPortableResolver)
}

impl RunsFromWidthPatternOptions {
    pub fn new(source_label: &str, source_index: isize, role: Barcode1DRunRole) -> Self {
        Self {
            source_label: source_label.to_string(),
            source_index,
            role,
            narrow_modules: 1,
            wide_modules: 3,
            narrow_marker: 'N',
            wide_marker: 'W',
            starting_color: Barcode1DRunColor::Bar,
        }
    }
}

fn assert_positive_number(value: f64, name: &str) -> Result<(), String> {
    if !value.is_finite() || value <= 0.0 {
        return Err(format!("{name} must be a positive number"));
    }
    Ok(())
}

fn validate_render_config(config: &Barcode1DRenderConfig) -> Result<(), String> {
    assert_positive_number(config.module_width, "module_width")?;
    assert_positive_number(config.bar_height, "bar_height")?;
    assert_positive_number(config.text_font_size, "text_font_size")?;
    // The size crosses into the injected shaper as an `f32`, where a huge
    // `f64` would arrive as infinity (CWE-1284).
    if config.text_font_size > f64::from(MAX_RENDER_DIMENSION) {
        return Err(format!(
            "text_font_size must be at most {MAX_RENDER_DIMENSION}"
        ));
    }

    if config.quiet_zone_modules == 0 {
        return Err("quiet_zone_modules must be greater than zero".to_string());
    }

    if !config.text_margin.is_finite() || config.text_margin < 0.0 {
        return Err("text_margin must be zero or greater".to_string());
    }

    Ok(())
}

fn validate_runs(runs: &[Barcode1DRun]) -> Result<(), String> {
    for (index, run) in runs.iter().enumerate() {
        if run.modules == 0 {
            return Err(format!("runs[{index}].modules must be greater than zero"));
        }

        if index > 0 && runs[index - 1].color == run.color {
            return Err("runs must alternate between bars and spaces".to_string());
        }
    }

    Ok(())
}

/// The combined width of `runs` in modules, or `None` if it exceeds `u32`.
pub fn total_modules(runs: &[Barcode1DRun]) -> Option<u32> {
    runs.iter()
        .try_fold(0u32, |sum, run| sum.checked_add(run.modules))
}

pub fn compute_barcode_1d_layout(
    runs: &[Barcode1DRun],
    quiet_zone_modules: u32,
    symbols: Option<&[Barcode1DSymbolDescriptor]>,
) -> Result<Barcode1DLayout, String> {
    Ok(layout_modules(runs, quiet_zone_modules, symbols)?)
}

/// `a + b` in module units, refusing instead of wrapping or panicking.
fn add_modules(a: u32, b: u32) -> Result<u32, Barcode1DError> {
    a.checked_add(b).ok_or(Barcode1DError::ModuleCountOverflow)
}

/// The body of [`compute_barcode_1d_layout`], with its error still typed.
///
/// Every module position it returns is at most `total_modules`, and that sum is
/// checked, so callers may add run widths along the same stream freely.
fn layout_modules(
    runs: &[Barcode1DRun],
    quiet_zone_modules: u32,
    symbols: Option<&[Barcode1DSymbolDescriptor]>,
) -> Result<Barcode1DLayout, Barcode1DError> {
    validate_runs(runs)?;

    if quiet_zone_modules == 0 {
        return Err("quiet_zone_modules must be greater than zero"
            .to_string()
            .into());
    }

    let content_modules = total_modules(runs).ok_or(Barcode1DError::ModuleCountOverflow)?;
    let total_modules = add_modules(
        add_modules(quiet_zone_modules, content_modules)?,
        quiet_zone_modules,
    )?;
    let mut symbol_layouts = Vec::new();

    if let Some(symbols) = symbols {
        let mut cursor = 0;

        for symbol in symbols {
            if symbol.modules == 0 {
                return Err(format!(
                    "symbol \"{}\" modules must be greater than zero",
                    symbol.label
                )
                .into());
            }

            let end = add_modules(cursor, symbol.modules)?;
            symbol_layouts.push(Barcode1DSymbolLayout {
                label: symbol.label.clone(),
                start_module: cursor,
                end_module: end,
                source_index: symbol.source_index,
                role: symbol.role.clone(),
            });
            cursor = end;
        }

        if cursor != content_modules {
            return Err(
                "symbol descriptors must add up to the same total width as the run stream"
                    .to_string()
                    .into(),
            );
        }
    } else {
        let mut cursor = 0;
        let mut current_start = 0;
        let mut current_label: Option<String> = None;
        let mut current_source_index = 0;
        let mut current_role: Option<Barcode1DSymbolRole> = None;

        for run in runs {
            if let Some(symbol_role) = run.role.symbol_role() {
                let is_same_symbol = current_label.as_deref() == Some(run.source_label.as_str())
                    && current_source_index == run.source_index
                    && current_role.as_ref() == Some(&symbol_role);

                if !is_same_symbol {
                    if let (Some(label), Some(role)) =
                        (current_label.as_ref(), current_role.as_ref())
                    {
                        symbol_layouts.push(Barcode1DSymbolLayout {
                            label: label.clone(),
                            start_module: current_start,
                            end_module: cursor,
                            source_index: current_source_index,
                            role: role.clone(),
                        });
                    }
                    current_start = cursor;
                    current_label = Some(run.source_label.clone());
                    current_source_index = run.source_index;
                    current_role = Some(symbol_role);
                }
            }

            cursor = add_modules(cursor, run.modules)?;
        }

        if let (Some(label), Some(role)) = (current_label.as_ref(), current_role.as_ref()) {
            symbol_layouts.push(Barcode1DSymbolLayout {
                label: label.clone(),
                start_module: current_start,
                end_module: cursor,
                source_index: current_source_index,
                role: role.clone(),
            });
        }
    }

    Ok(Barcode1DLayout {
        left_quiet_zone_modules: quiet_zone_modules,
        right_quiet_zone_modules: quiet_zone_modules,
        content_modules,
        total_modules,
        symbol_layouts,
    })
}

pub fn runs_from_binary_pattern(
    pattern: &str,
    options: &RunsFromBinaryPatternOptions,
) -> Result<Vec<Barcode1DRun>, String> {
    if pattern.is_empty() {
        return Err("binary pattern must not be empty".to_string());
    }

    if !pattern.chars().all(|bit| bit == '0' || bit == '1') {
        return Err(format!(
            "binary pattern must contain only 0 or 1, got \"{pattern}\""
        ));
    }

    let mut runs = Vec::new();
    let mut chars = pattern.chars();
    let mut current_bit = chars.next().expect("pattern was checked to be non-empty");
    let mut width = 1u32;

    for bit in chars {
        if bit == current_bit {
            width += 1;
            continue;
        }

        runs.push(Barcode1DRun {
            color: if current_bit == '1' {
                Barcode1DRunColor::Bar
            } else {
                Barcode1DRunColor::Space
            },
            modules: width,
            source_label: options.source_label.clone(),
            source_index: options.source_index,
            role: options.role.clone(),
        });

        current_bit = bit;
        width = 1;
    }

    runs.push(Barcode1DRun {
        color: if current_bit == '1' {
            Barcode1DRunColor::Bar
        } else {
            Barcode1DRunColor::Space
        },
        modules: width,
        source_label: options.source_label.clone(),
        source_index: options.source_index,
        role: options.role.clone(),
    });

    Ok(runs)
}

pub fn runs_from_width_pattern(
    pattern: &str,
    options: &RunsFromWidthPatternOptions,
) -> Result<Vec<Barcode1DRun>, String> {
    if pattern.is_empty() {
        return Err("width pattern must not be empty".to_string());
    }

    if options.narrow_modules == 0 {
        return Err("narrow_modules must be greater than zero".to_string());
    }

    if options.wide_modules == 0 {
        return Err("wide_modules must be greater than zero".to_string());
    }

    let mut runs = Vec::new();
    let mut color = options.starting_color.clone();

    for marker in pattern.chars() {
        let modules = if marker == options.narrow_marker {
            options.narrow_modules
        } else if marker == options.wide_marker {
            options.wide_modules
        } else {
            return Err(format!(
                "unknown width marker \"{marker}\" in pattern \"{pattern}\""
            ));
        };

        runs.push(Barcode1DRun {
            color: color.clone(),
            modules,
            source_label: options.source_label.clone(),
            source_index: options.source_index,
            role: options.role.clone(),
        });

        color = match color {
            Barcode1DRunColor::Bar => Barcode1DRunColor::Space,
            Barcode1DRunColor::Space => Barcode1DRunColor::Bar,
        };
    }

    Ok(runs)
}

#[cfg(target_vendor = "apple")]
fn default_text_family() -> &'static str {
    "Helvetica"
}

#[cfg(not(target_vendor = "apple"))]
fn default_text_family() -> &'static str {
    "sans-serif"
}

// ---------------------------------------------------------------------------
// The text seam
// ---------------------------------------------------------------------------

/// Everything this crate needs to know about one shaped label.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapedLabel {
    /// Distance from the top of the line down to the baseline, in pixels.
    pub ascent: f64,
    /// Full height of the line (ascent + descent + gap), in pixels.
    pub line_height: f64,
    /// The positioned glyphs, segmented by the font that produced them.
    pub text: ShapedText,
}

/// Why an injected text backend could not produce a label.
#[derive(Clone, Debug, PartialEq)]
pub enum LabelTextError {
    /// No usable font: the resolver refused or failed.
    FontResolution(FontResolutionError),
    /// A font was found but the string could not be shaped with it.
    Shaping(ShapingError),
}

impl std::fmt::Display for LabelTextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FontResolution(error) => {
                write!(f, "human-readable text font resolution failed: {error}")
            }
            Self::Shaping(error) => write!(f, "human-readable text shaping failed: {error}"),
        }
    }
}

impl std::error::Error for LabelTextError {}

/// The one text capability barcode layout asks for: "measure and shape this
/// short label at this size".
///
/// It is deliberately narrower than the `text-interfaces` trio (and free of
/// their associated `Handle` type), so a symbology crate can pass it along as a
/// plain `&dyn LabelShaper` without becoming generic over a font backend.
pub trait LabelShaper {
    /// Shape `text` at `font_size` pixels, or say why it cannot be done.
    fn shape_label(&self, text: &str, font_size: f64) -> Result<ShapedLabel, LabelTextError>;
}

/// Adapts any matching resolver / metrics / shaper triple to [`LabelShaper`].
///
/// The three borrowed parts must agree on the font `Handle` type, so the
/// compiler rejects, say, a CoreText resolver paired with a Cairo shaper. The
/// application builds the concrete parts and lends them here.
pub struct FontStackLabelShaper<'a, R, M, S> {
    resolver: &'a R,
    metrics: &'a M,
    shaper: &'a S,
}

impl<'a, R, M, S> FontStackLabelShaper<'a, R, M, S>
where
    R: FontResolver,
    M: FontMetrics<Handle = R::Handle>,
    S: TextShaper<Handle = R::Handle>,
{
    pub fn new(resolver: &'a R, metrics: &'a M, shaper: &'a S) -> Self {
        Self {
            resolver,
            metrics,
            shaper,
        }
    }
}

impl<R, M, S> LabelShaper for FontStackLabelShaper<'_, R, M, S>
where
    R: FontResolver,
    M: FontMetrics<Handle = R::Handle>,
    S: TextShaper<Handle = R::Handle>,
{
    fn shape_label(&self, text: &str, font_size: f64) -> Result<ShapedLabel, LabelTextError> {
        let handle = self
            .resolver
            .resolve(&FontQuery {
                family_names: vec![default_text_family().to_string()],
                weight: FontWeight::REGULAR,
                style: FontStyle::Normal,
                stretch: FontStretch::Normal,
            })
            .map_err(LabelTextError::FontResolution)?;
        let shaped = self
            .shaper
            .shape(text, &handle, font_size as f32, &ShapeOptions::default())
            .map_err(LabelTextError::Shaping)?;

        // Font metrics are in "design units"; one em of them maps to
        // `font_size` pixels.
        let upem = self.metrics.units_per_em(&handle).max(1) as f64;
        let to_px = |units: i32| units as f64 * font_size / upem;
        let ascent = to_px(self.metrics.ascent(&handle));
        let line_height =
            (ascent + to_px(self.metrics.descent(&handle)) + to_px(self.metrics.line_gap(&handle)))
                .max(font_size);

        Ok(ShapedLabel {
            ascent,
            line_height,
            text: shaped,
        })
    }
}

/// Why [`layout_barcode_1d`] refused.
#[derive(Clone, Debug, PartialEq)]
pub enum Barcode1DError {
    /// The runs, symbols or render configuration are not acceptable.
    Invalid(String),
    /// Text was requested but the caller injected no [`LabelShaper`].
    MissingLabelShaper,
    /// The run, symbol or quiet-zone widths do not fit in a `u32` count of
    /// modules.
    ModuleCountOverflow,
    /// The configured sizes multiply or add up to an infinite scene.
    NonFiniteScene,
    /// The label is longer than the bound, so it was neither shaped nor copied
    /// into the scene.
    LabelTooLong,
    /// The injected text backend refused or failed.
    Text(LabelTextError),
    /// The injected text backend answered with unusable numbers or far too
    /// many glyphs.
    InvalidTextMeasurement,
}

impl std::fmt::Display for Barcode1DError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) => f.write_str(message),
            Self::MissingLabelShaper => {
                f.write_str("include_human_readable_text requires a label shaper to be provided")
            }
            Self::ModuleCountOverflow => f.write_str("module count overflows"),
            Self::NonFiniteScene => f.write_str("scene dimensions are not finite"),
            Self::LabelTooLong => write!(
                f,
                "human_readable_text must be at most {MAX_LABEL_SCALARS} characters"
            ),
            Self::Text(error) => error.fmt(f),
            Self::InvalidTextMeasurement => {
                f.write_str("human-readable text measurement was out of bounds")
            }
        }
    }
}

impl std::error::Error for Barcode1DError {}

impl From<String> for Barcode1DError {
    fn from(message: String) -> Self {
        Self::Invalid(message)
    }
}

/// The symbology crates report `String` errors; this lets them use `?`.
impl From<Barcode1DError> for String {
    fn from(error: Barcode1DError) -> Self {
        error.to_string()
    }
}

fn build_human_readable_text_instructions(
    scene_width: f64,
    bar_height: f64,
    text: &str,
    config: &Barcode1DRenderConfig,
    label_shaper: Option<&dyn LabelShaper>,
) -> Result<(Vec<PaintInstruction>, f64), Barcode1DError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok((Vec::new(), 0.0));
    }
    let label = label_shaper
        .ok_or(Barcode1DError::MissingLabelShaper)?
        .shape_label(text, config.text_font_size)
        .map_err(Barcode1DError::Text)?;

    // The shaper is injected, so its answer is checked before it becomes
    // geometry: a bounded glyph count, and only finite coordinates.
    let glyph_count: usize = label.text.runs.iter().map(|run| run.glyphs.len()).sum();
    let text_width = label.text.total_advance() as f64;
    let extra_height = config.text_margin + label.line_height;
    if glyph_count > MAX_LABEL_GLYPHS
        || !text_width.is_finite()
        || !label.ascent.is_finite()
        || !extra_height.is_finite()
        || label.line_height < 0.0
    {
        return Err(Barcode1DError::InvalidTextMeasurement);
    }

    let baseline_x = ((scene_width - text_width) / 2.0).max(0.0);
    let baseline_y = bar_height + config.text_margin + label.ascent;

    let mut instructions = Vec::new();
    let mut line_pen_x = 0.0f64;
    let mut line_pen_y = 0.0f64;

    for run in &label.text.runs {
        if run.glyphs.is_empty() {
            continue;
        }

        let mut positions = Vec::with_capacity(run.glyphs.len());
        let mut seg_pen_x = 0.0f64;
        let mut seg_pen_y = 0.0f64;
        for glyph in &run.glyphs {
            let x = baseline_x + line_pen_x + seg_pen_x + glyph.x_offset as f64;
            let y = baseline_y + line_pen_y + seg_pen_y + glyph.y_offset as f64;
            if !x.is_finite() || !y.is_finite() {
                return Err(Barcode1DError::InvalidTextMeasurement);
            }
            positions.push(GlyphPosition {
                glyph_id: glyph.glyph_id,
                x,
                y,
            });
            seg_pen_x += glyph.x_advance as f64;
            seg_pen_y += glyph.y_advance as f64;
        }

        instructions.push(PaintInstruction::GlyphRun(PaintGlyphRun {
            base: PaintBase::default(),
            glyphs: positions,
            font_ref: run.font_ref.clone(),
            font_size: config.text_font_size,
            fill: Some(config.foreground.clone()),
        }));

        line_pen_x += run.x_advance_total as f64;
        line_pen_y += run
            .glyphs
            .iter()
            .map(|glyph| glyph.y_advance as f64)
            .sum::<f64>();
    }

    Ok((instructions, extra_height))
}

/// Lay out a run stream as a paint scene, optionally with its label.
///
/// `label_shaper` is consulted only when
/// `options.render_config.include_human_readable_text` is set and the trimmed
/// label is not empty. Bars-only callers pass `None`.
pub fn layout_barcode_1d(
    runs: &[Barcode1DRun],
    options: &PaintBarcode1DOptions,
    label_shaper: Option<&dyn LabelShaper>,
) -> Result<PaintScene, Barcode1DError> {
    validate_render_config(&options.render_config)?;

    // The label often comes straight from user input. It is shaped (cost grows
    // with length, CWE-400) and also copied into the scene metadata whether or
    // not text is drawn, so it is bounded here, up front. `nth` stops as soon
    // as the bound is crossed.
    if options
        .human_readable_text
        .as_deref()
        .is_some_and(|text| text.chars().nth(MAX_LABEL_SCALARS).is_some())
    {
        return Err(Barcode1DError::LabelTooLong);
    }

    let layout = layout_modules(
        runs,
        options.render_config.quiet_zone_modules,
        options.symbols.as_deref(),
    )?;

    // Checked before any geometry is built from it. Every rectangle lies inside
    // this width, so a finite width means finite rectangles.
    let scene_width = layout.total_modules as f64 * options.render_config.module_width;
    if !scene_width.is_finite() {
        return Err(Barcode1DError::NonFiniteScene);
    }

    let mut instructions = Vec::new();
    let mut module_cursor = layout.left_quiet_zone_modules;

    for run in runs {
        let x = module_cursor as f64 * options.render_config.module_width;
        let width = run.modules as f64 * options.render_config.module_width;

        if run.color == Barcode1DRunColor::Bar {
            let mut rect = PaintRect::filled(
                x,
                0.0,
                width,
                options.render_config.bar_height,
                &options.render_config.foreground,
            );
            rect.base.metadata = Some(HashMap::from([
                ("sourceLabel".to_string(), run.source_label.clone()),
                ("sourceIndex".to_string(), run.source_index.to_string()),
                ("role".to_string(), run.role.as_str().to_string()),
                ("moduleStart".to_string(), module_cursor.to_string()),
                (
                    "moduleEnd".to_string(),
                    (module_cursor + run.modules).to_string(),
                ),
            ]));
            instructions.push(PaintInstruction::Rect(rect));
        }

        module_cursor += run.modules;
    }

    let text_height = if options.render_config.include_human_readable_text {
        let text = options.human_readable_text.as_deref().ok_or_else(|| {
            "include_human_readable_text requires human_readable_text to be provided".to_string()
        })?;
        let (text_instructions, extra_height) = match options.render_config.layout_target {
            Barcode1DLayoutTarget::NativePaintVm => build_human_readable_text_instructions(
                scene_width,
                options.render_config.bar_height,
                text,
                &options.render_config,
                label_shaper,
            )?,
            Barcode1DLayoutTarget::CanvasPaintVm => {
                return Err(Barcode1DError::Invalid(
                    "human-readable text for the canvas paint target is not wired yet; choose NativePaintVm or leave include_human_readable_text disabled"
                        .to_string(),
                ))
            }
            Barcode1DLayoutTarget::DomPaintVm => {
                return Err(Barcode1DError::Invalid(
                    "human-readable text for the DOM paint target is not wired yet; choose NativePaintVm or leave include_human_readable_text disabled"
                        .to_string(),
                ))
            }
        };
        instructions.extend(text_instructions);
        extra_height
    } else {
        0.0
    };
    let scene_height = options.render_config.bar_height + text_height;
    if !scene_height.is_finite() {
        return Err(Barcode1DError::NonFiniteScene);
    }

    let mut metadata = options.metadata.clone();
    metadata.insert(
        "label".to_string(),
        options
            .label
            .clone()
            .unwrap_or_else(|| "1D barcode".to_string()),
    );
    metadata.insert(
        "leftQuietZoneModules".to_string(),
        layout.left_quiet_zone_modules.to_string(),
    );
    metadata.insert(
        "rightQuietZoneModules".to_string(),
        layout.right_quiet_zone_modules.to_string(),
    );
    metadata.insert(
        "contentModules".to_string(),
        layout.content_modules.to_string(),
    );
    metadata.insert("totalModules".to_string(), layout.total_modules.to_string());
    metadata.insert(
        "moduleWidthPx".to_string(),
        options.render_config.module_width.to_string(),
    );
    metadata.insert(
        "barHeightPx".to_string(),
        options.render_config.bar_height.to_string(),
    );
    metadata.insert("sceneWidthPx".to_string(), scene_width.to_string());
    metadata.insert("sceneHeightPx".to_string(), scene_height.to_string());
    metadata.insert(
        "symbolCount".to_string(),
        layout.symbol_layouts.len().to_string(),
    );
    metadata.insert(
        "layoutTarget".to_string(),
        options.render_config.layout_target.as_str().to_string(),
    );

    if let Some(text) = options.human_readable_text.as_ref() {
        metadata.insert("humanReadableText".to_string(), text.clone());
    }

    if options.render_config.include_human_readable_text {
        metadata.insert("humanReadableTextEnabled".to_string(), "true".to_string());
        metadata.insert(
            "textFontSizePx".to_string(),
            options.render_config.text_font_size.to_string(),
        );
        metadata.insert(
            "textMarginPx".to_string(),
            options.render_config.text_margin.to_string(),
        );
    }

    let mut scene = PaintScene::new(scene_width, scene_height);
    scene.background = options.render_config.background.clone();
    scene.instructions = instructions;
    scene.metadata = Some(metadata);
    Ok(scene)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_exists() {
        assert_eq!(VERSION, "0.2.0");
    }

    #[test]
    fn binary_pattern_expands_to_runs() {
        let runs = runs_from_binary_pattern(
            "11001",
            &RunsFromBinaryPatternOptions {
                source_label: "start".to_string(),
                source_index: -1,
                role: Barcode1DRunRole::Guard,
            },
        )
        .unwrap();

        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0].color, Barcode1DRunColor::Bar);
        assert_eq!(runs[0].modules, 2);
        assert_eq!(runs[1].color, Barcode1DRunColor::Space);
        assert_eq!(runs[2].modules, 1);
    }

    #[test]
    fn width_pattern_expands_to_runs() {
        let runs = runs_from_width_pattern(
            "NWN",
            &RunsFromWidthPatternOptions::new("A", 0, Barcode1DRunRole::Data),
        )
        .unwrap();

        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0].modules, 1);
        assert_eq!(runs[1].modules, 3);
        assert_eq!(runs[2].color, Barcode1DRunColor::Bar);
    }

    #[test]
    fn computes_quiet_zone_aware_layout() {
        let runs = vec![
            Barcode1DRun {
                color: Barcode1DRunColor::Bar,
                modules: 1,
                source_label: "*".to_string(),
                source_index: 0,
                role: Barcode1DRunRole::Start,
            },
            Barcode1DRun {
                color: Barcode1DRunColor::Space,
                modules: 1,
                source_label: "*".to_string(),
                source_index: 0,
                role: Barcode1DRunRole::InterCharacterGap,
            },
            Barcode1DRun {
                color: Barcode1DRunColor::Bar,
                modules: 2,
                source_label: "A".to_string(),
                source_index: 1,
                role: Barcode1DRunRole::Data,
            },
        ];

        let layout = compute_barcode_1d_layout(&runs, 10, None).unwrap();
        assert_eq!(layout.content_modules, 4);
        assert_eq!(layout.total_modules, 24);
        assert_eq!(layout.symbol_layouts.len(), 2);
        assert_eq!(layout.symbol_layouts[0].label, "*");
        assert_eq!(layout.symbol_layouts[0].end_module, 2);
    }

    #[test]
    fn lays_out_runs_into_paint_scene() {
        let runs = runs_from_binary_pattern(
            "101",
            &RunsFromBinaryPatternOptions {
                source_label: "demo".to_string(),
                source_index: 0,
                role: Barcode1DRunRole::Guard,
            },
        )
        .unwrap();

        let options = PaintBarcode1DOptions {
            label: Some("Demo barcode".to_string()),
            ..PaintBarcode1DOptions::default()
        };
        let scene = layout_barcode_1d(&runs, &options, None).unwrap();

        assert_eq!(scene.background, "#ffffff");
        assert_eq!(scene.instructions.len(), 2);
        assert_eq!(
            scene
                .metadata
                .as_ref()
                .and_then(|metadata| metadata.get("label")),
            Some(&"Demo barcode".to_string())
        );
        assert_eq!(
            scene
                .metadata
                .as_ref()
                .and_then(|metadata| metadata.get("totalModules")),
            Some(&"23".to_string())
        );
    }

    // -- A deterministic text stack -------------------------------------
    //
    // The fakes stand where a native backend would be injected. Every glyph is
    // 10 px wide; the font has 1000 units per em with 800 up, 200 down.

    use std::cell::Cell;
    use text_interfaces::{Glyph, ShapedRun};

    #[derive(Default)]
    struct FakeResolver {
        refuse: bool,
        calls: Cell<usize>,
    }

    impl FontResolver for FakeResolver {
        type Handle = ();

        fn resolve(&self, _query: &FontQuery) -> Result<(), FontResolutionError> {
            self.calls.set(self.calls.get() + 1);
            if self.refuse {
                Err(FontResolutionError::NoFamilyFound)
            } else {
                Ok(())
            }
        }
    }

    struct FakeMetrics;

    impl FontMetrics for FakeMetrics {
        type Handle = ();

        fn units_per_em(&self, _: &()) -> u32 {
            1000
        }
        fn ascent(&self, _: &()) -> i32 {
            800
        }
        fn descent(&self, _: &()) -> i32 {
            200
        }
        fn line_gap(&self, _: &()) -> i32 {
            500
        }
        fn x_height(&self, _: &()) -> Option<i32> {
            None
        }
        fn cap_height(&self, _: &()) -> Option<i32> {
            None
        }
        fn family_name(&self, _: &()) -> String {
            "fake".to_string()
        }
    }

    #[derive(Default)]
    struct FakeShaper {
        fail: bool,
        /// Advance of every glyph (0 means the default of 10).
        advance: f32,
        /// Vertical offset of every glyph.
        y_offset: f32,
        /// Glyphs per input character (0 means 1).
        fan_out: usize,
        /// The last font size it was asked for.
        size: Cell<f32>,
    }

    impl TextShaper for FakeShaper {
        type Handle = ();

        fn shape(
            &self,
            text: &str,
            _: &(),
            size: f32,
            _: &ShapeOptions,
        ) -> Result<ShapedText, ShapingError> {
            self.size.set(size);
            if self.fail {
                return Err(ShapingError::ShapingFailed("refused".to_string()));
            }
            let advance = if self.advance == 0.0 {
                10.0
            } else {
                self.advance
            };
            let glyphs: Vec<Glyph> = text
                .chars()
                .flat_map(|ch| std::iter::repeat_n(ch, self.fan_out.max(1)))
                .map(|ch| Glyph {
                    glyph_id: ch as u32,
                    cluster: 0,
                    x_advance: advance,
                    y_advance: 0.0,
                    x_offset: 0.0,
                    y_offset: self.y_offset,
                })
                .collect();
            let x_advance_total = advance * glyphs.len() as f32;
            let run = |glyphs, x_advance_total| ShapedRun {
                glyphs,
                x_advance_total,
                font_ref: "fake:sans".to_string(),
            };
            Ok(ShapedText {
                // The empty run checks that glyph-less segments are skipped.
                runs: vec![run(Vec::new(), 0.0), run(glyphs, x_advance_total)],
            })
        }

        fn font_ref(&self, _: &()) -> String {
            "fake:sans".to_string()
        }
    }

    fn demo_runs() -> Vec<Barcode1DRun> {
        runs_from_binary_pattern(
            "101",
            &RunsFromBinaryPatternOptions {
                source_label: "demo".to_string(),
                source_index: 0,
                role: Barcode1DRunRole::Guard,
            },
        )
        .unwrap()
    }

    fn text_options(text: &str) -> PaintBarcode1DOptions {
        let mut options = PaintBarcode1DOptions::default();
        options.render_config.include_human_readable_text = true;
        options.human_readable_text = Some(text.to_string());
        options
    }

    fn layout_with(
        resolver: &FakeResolver,
        shaper: &FakeShaper,
        text: &str,
    ) -> Result<PaintScene, Barcode1DError> {
        let labels = FontStackLabelShaper::new(resolver, &FakeMetrics, shaper);
        layout_barcode_1d(&demo_runs(), &text_options(text), Some(&labels))
    }

    #[test]
    fn injected_shaper_emits_positioned_glyph_runs() {
        let scene = layout_with(&FakeResolver::default(), &FakeShaper::default(), " ab ").unwrap();

        // 23 modules * 4 px = 92 px wide; "ab" is 20 px, so it starts at 36.
        // Baseline = 120 (bars) + 8 (margin) + 0.8 * 16 (ascent).
        // Height = 120 + 8 + 1.5 * 16 (line height).
        assert_eq!(scene.height, 152.0);
        let runs: Vec<_> = scene
            .instructions
            .iter()
            .filter_map(|instruction| match instruction {
                PaintInstruction::GlyphRun(run) => Some(run),
                _ => None,
            })
            .collect();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].font_ref, "fake:sans");
        assert_eq!(runs[0].glyphs[0].x, 36.0);
        assert_eq!(runs[0].glyphs[1].x, 46.0);
        assert!((runs[0].glyphs[0].y - 140.8).abs() < 1e-9);
    }

    #[test]
    fn refusing_resolver_is_a_typed_error() {
        let resolver = FakeResolver {
            refuse: true,
            ..FakeResolver::default()
        };
        let error = layout_with(&resolver, &FakeShaper::default(), "demo").unwrap_err();
        assert_eq!(
            error,
            Barcode1DError::Text(LabelTextError::FontResolution(
                FontResolutionError::NoFamilyFound
            ))
        );
        assert!(String::from(error).contains("font resolution failed"));
    }

    #[test]
    fn failing_shaper_is_a_typed_error() {
        let shaper = FakeShaper {
            fail: true,
            ..FakeShaper::default()
        };
        let error = layout_with(&FakeResolver::default(), &shaper, "demo").unwrap_err();
        assert!(matches!(
            error,
            Barcode1DError::Text(LabelTextError::Shaping(ShapingError::ShapingFailed(_)))
        ));
        assert!(error.to_string().contains("shaping failed"));
    }

    #[test]
    fn requesting_text_without_a_shaper_is_refused_not_skipped() {
        let error = layout_barcode_1d(&demo_runs(), &text_options("demo"), None).unwrap_err();
        assert_eq!(error, Barcode1DError::MissingLabelShaper);
        assert!(error.to_string().contains("label shaper"));
    }

    #[test]
    fn blank_label_needs_no_shaper() {
        let scene = layout_barcode_1d(&demo_runs(), &text_options("   "), None).unwrap();
        assert_eq!(scene.instructions.len(), 2);
    }

    #[test]
    fn over_long_label_is_rejected_before_any_text_work() {
        let resolver = FakeResolver::default();
        let shaper = FakeShaper::default();
        let longest = "a".repeat(MAX_LABEL_SCALARS);
        assert!(layout_with(&resolver, &shaper, &longest).is_ok());
        assert_eq!(resolver.calls.get(), 1);

        let error = layout_with(&resolver, &shaper, &format!("{longest}a")).unwrap_err();
        assert_eq!(error, Barcode1DError::LabelTooLong);
        assert!(error.to_string().contains("4096"));
        assert_eq!(resolver.calls.get(), 1);
    }

    #[test]
    fn unusable_measurements_are_rejected() {
        for shaper in [
            FakeShaper {
                advance: f32::INFINITY,
                ..FakeShaper::default()
            },
            FakeShaper {
                y_offset: f32::NAN,
                ..FakeShaper::default()
            },
            FakeShaper {
                fan_out: MAX_LABEL_GLYPHS + 1,
                ..FakeShaper::default()
            },
        ] {
            let error = layout_with(&FakeResolver::default(), &shaper, "a").unwrap_err();
            assert_eq!(error, Barcode1DError::InvalidTextMeasurement);
            assert!(error.to_string().contains("out of bounds"));
        }
    }

    #[test]
    fn dom_and_canvas_targets_reject_the_glyph_label_path() {
        for (target, name) in [
            (Barcode1DLayoutTarget::CanvasPaintVm, "canvas paint target"),
            (Barcode1DLayoutTarget::DomPaintVm, "DOM paint target"),
        ] {
            let mut options = text_options("demo");
            options.render_config.layout_target = target;
            let error = layout_barcode_1d(&demo_runs(), &options, None).unwrap_err();
            assert!(error.to_string().contains(name));
        }
    }

    #[test]
    fn invalid_input_stays_a_readable_message() {
        let mut options = PaintBarcode1DOptions::default();
        options.render_config.module_width = 0.0;
        let error = layout_barcode_1d(&demo_runs(), &options, None).unwrap_err();
        assert_eq!(error.to_string(), "module_width must be a positive number");
    }

    #[test]
    fn module_count_overflow_is_an_error_not_a_panic() {
        let run = |color, modules| Barcode1DRun {
            color,
            modules,
            source_label: "a".to_string(),
            source_index: 0,
            role: Barcode1DRunRole::Data,
        };
        let symbol = |modules| Barcode1DSymbolDescriptor {
            label: "a".to_string(),
            modules,
            source_index: 0,
            role: Barcode1DSymbolRole::Data,
        };
        let one = vec![run(Barcode1DRunColor::Bar, 1)];
        let wide_runs = vec![
            run(Barcode1DRunColor::Bar, u32::MAX),
            run(Barcode1DRunColor::Space, 1),
        ];

        let mut wide_quiet_zone = PaintBarcode1DOptions::default();
        wide_quiet_zone.render_config.quiet_zone_modules = u32::MAX;
        let wide_symbols = PaintBarcode1DOptions {
            symbols: Some(vec![symbol(u32::MAX), symbol(1)]),
            ..PaintBarcode1DOptions::default()
        };

        for (runs, options) in [
            (&wide_runs, PaintBarcode1DOptions::default()),
            (&one, wide_quiet_zone),
            (&one, wide_symbols),
        ] {
            let error = layout_barcode_1d(runs, &options, None).unwrap_err();
            assert_eq!(error, Barcode1DError::ModuleCountOverflow);
        }
        assert_eq!(
            compute_barcode_1d_layout(&wide_runs, 10, None).unwrap_err(),
            "module count overflows"
        );
    }

    /// A label shaper that answers with a chosen line height and no glyphs.
    struct TallLabel(f64);

    impl LabelShaper for TallLabel {
        fn shape_label(&self, _: &str, _: f64) -> Result<ShapedLabel, LabelTextError> {
            Ok(ShapedLabel {
                ascent: 0.0,
                line_height: self.0,
                text: ShapedText { runs: Vec::new() },
            })
        }
    }

    #[test]
    fn font_size_is_capped_before_it_reaches_the_shaper() {
        let resolver = FakeResolver::default();
        let shaper = FakeShaper::default();
        let labels = FontStackLabelShaper::new(&resolver, &FakeMetrics, &shaper);
        let layout = |size| {
            let mut options = text_options("a");
            options.render_config.text_font_size = size;
            layout_barcode_1d(&demo_runs(), &options, Some(&labels))
        };

        let cap = f64::from(MAX_RENDER_DIMENSION);
        assert!(layout(cap).is_ok());
        assert_eq!(shaper.size.get(), 8192.0);
        // 1e39 is finite as an `f64` and infinite as an `f32`.
        for size in [cap + 1.0, 1e39, 1e300, f64::INFINITY, f64::NAN] {
            let error = layout(size).unwrap_err();
            assert!(error.to_string().contains("text_font_size"), "{size}");
        }
        assert_eq!(resolver.calls.get(), 1);
    }

    #[test]
    fn infinite_scene_dimensions_are_refused() {
        let mut wide = PaintBarcode1DOptions::default();
        wide.render_config.module_width = 1e308;
        assert_eq!(
            layout_barcode_1d(&demo_runs(), &wide, None).unwrap_err(),
            Barcode1DError::NonFiniteScene
        );
        // With text on, the width is still what gets reported.
        wide.render_config.include_human_readable_text = true;
        wide.human_readable_text = Some("a".to_string());
        assert_eq!(
            layout_barcode_1d(&demo_runs(), &wide, Some(&TallLabel(1.0))).unwrap_err(),
            Barcode1DError::NonFiniteScene
        );

        // Each height is finite; their sum is not.
        let mut tall = text_options("a");
        tall.render_config.bar_height = 1e308;
        let error = layout_barcode_1d(&demo_runs(), &tall, Some(&TallLabel(1e308))).unwrap_err();
        assert_eq!(error, Barcode1DError::NonFiniteScene);
        assert!(error.to_string().contains("not finite"));
    }

    #[test]
    fn over_long_label_is_not_copied_into_metadata_either() {
        let mut options = PaintBarcode1DOptions {
            human_readable_text: Some("a".repeat(MAX_LABEL_SCALARS)),
            ..PaintBarcode1DOptions::default()
        };
        assert!(layout_barcode_1d(&demo_runs(), &options, None).is_ok());
        // Padding counts: the untrimmed string is what would be copied.
        options.human_readable_text = Some(format!("a{}", " ".repeat(MAX_LABEL_SCALARS)));
        assert_eq!(
            layout_barcode_1d(&demo_runs(), &options, None).unwrap_err(),
            Barcode1DError::LabelTooLong
        );
    }

    #[test]
    fn total_modules_reports_overflow() {
        let mut runs = demo_runs();
        assert_eq!(total_modules(&runs), Some(3));
        runs[0].modules = u32::MAX;
        assert_eq!(total_modules(&runs), None);
    }
}
