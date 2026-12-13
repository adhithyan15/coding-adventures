//! Depth-bounded (`<= 64`, CWE-400) Flash `PaintScene` to `paint-vm-ascii` lowering and audio meter formatting.

use std::fmt;

use paint_instructions::{
    PaintBase, PaintInstruction, PaintRect, PaintScene, PaintText, PathCommand, TextAlign,
    Transform2D, IDENTITY_TRANSFORM,
};
use paint_vm_ascii::{render as ascii_render, AsciiOptions, PaintVmAsciiError};

/// Maximum nested `Group`/`Layer`/`Clip` depth permitted during lowering (`CWE-400`).
pub const MAX_LOWER_DEPTH: usize = 64;

/// Maximum emitted `Rect`/`Text` instructions per lowered ASCII scene (`CWE-400`).
pub const MAX_LOWERED_INSTRUCTIONS: usize = 4_096;

/// Errors emitted while lowering or rendering a Flash `PaintScene` to ASCII.
#[derive(Debug, Clone, PartialEq)]
pub enum RendererError {
    /// Hierarchy depth exceeded [`MAX_LOWER_DEPTH`] (`64`, `CWE-400`).
    DepthLimitExceeded {
        /// Encountered nesting depth.
        depth: usize,
        /// Configured ceiling.
        max: usize,
    },
    /// Emitted instruction count exceeded [`MAX_LOWERED_INSTRUCTIONS`].
    InstructionBudgetExceeded {
        /// Configured instruction ceiling.
        max: usize,
    },
    /// Target terminal grid dimensions are invalid (`cols < 1` or `rows < 2`).
    InvalidDimensions {
        /// Requested columns.
        cols: usize,
        /// Requested rows.
        rows: usize,
    },
    /// Input `PaintScene` contained non-finite coordinates or dimensions.
    NonFiniteSceneGeometry,
    /// `paint-vm-ascii` failed to render the lowered scene.
    PaintVm(String),
}

impl fmt::Display for RendererError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DepthLimitExceeded { depth, max } => {
                write!(f, "scene nesting depth {depth} exceeded limit {max}")
            }
            Self::InstructionBudgetExceeded { max } => {
                write!(f, "lowered ASCII scene exceeded {max} instructions")
            }
            Self::InvalidDimensions { cols, rows } => {
                write!(f, "invalid ASCII viewport dimensions {cols}x{rows}")
            }
            Self::NonFiniteSceneGeometry => {
                write!(f, "scene contained non-finite coordinates or dimensions")
            }
            Self::PaintVm(msg) => write!(f, "paint-vm-ascii error: {msg}"),
        }
    }
}

impl std::error::Error for RendererError {}

impl From<PaintVmAsciiError> for RendererError {
    fn from(err: PaintVmAsciiError) -> Self {
        Self::PaintVm(format!("{err:?}"))
    }
}

/// Summary metrics for mono PCM16 audio metering (`--audio-meter`).
#[derive(Debug, Clone, PartialEq)]
pub struct AudioMeterSnapshot {
    /// Number of PCM16 samples analyzed.
    pub sample_count: usize,
    /// Normalized peak amplitude in `[0.0, 1.0]`.
    pub peak_norm: f64,
    /// Normalized root-mean-square amplitude in `[0.0, 1.0]`.
    pub rms_norm: f64,
    /// Lowercase SHA-256 hex digest of the PCM slice.
    pub pcm_digest_hex: String,
    /// Fixed-width ASCII meter bar (e.g. `[######----------]`).
    pub meter_bar: String,
}

/// Computes peak/RMS levels and an ASCII meter bar for a mono `i16` PCM slice.
#[must_use]
pub fn build_audio_meter(samples: &[i16], pcm_digest_hex: String) -> AudioMeterSnapshot {
    if samples.is_empty() {
        return AudioMeterSnapshot {
            sample_count: 0,
            peak_norm: 0.0,
            rms_norm: 0.0,
            pcm_digest_hex,
            meter_bar: "[----------------]".to_string(),
        };
    }

    let mut peak_abs: u32 = 0;
    let mut sum_sq: f64 = 0.0;
    for &sample in samples {
        let abs = u32::from(sample.unsigned_abs());
        if abs > peak_abs {
            peak_abs = abs;
        }
        let f = f64::from(sample);
        sum_sq += f * f;
    }

    let peak_norm = (f64::from(peak_abs) / 32_768.0).clamp(0.0, 1.0);
    let rms_norm = ((sum_sq / samples.len() as f64).sqrt() / 32_768.0).clamp(0.0, 1.0);
    let bar_slots = 16usize;
    let filled = ((peak_norm * bar_slots as f64).round() as usize).min(bar_slots);
    let mut meter_bar = String::with_capacity(bar_slots + 2);
    meter_bar.push('[');
    for idx in 0..bar_slots {
        meter_bar.push(if idx < filled { '#' } else { '-' });
    }
    meter_bar.push(']');

    AudioMeterSnapshot {
        sample_count: samples.len(),
        peak_norm,
        rms_norm,
        pcm_digest_hex,
        meter_bar,
    }
}

/// Projects a Flash [`PaintScene`] (which may contain `Path`, `Group`, `Layer`, `Clip`,
/// `Gradient`, `Line`, `Ellipse`, `Image`, `GlyphRun`, `Rect`, `Text`) into a
/// `Rect` + `Text`-only [`PaintScene`] acceptable to [`paint_vm_ascii::render`].
///
/// Enforces a strict recursion ceiling of [`MAX_LOWER_DEPTH`] (`<= 64`, `CWE-400`).
pub fn lower_flash_scene_to_ascii_scene(
    scene: &PaintScene,
    cols: usize,
    rows: usize,
) -> Result<PaintScene, RendererError> {
    lower_flash_scene_to_ascii_scene_with_hud(scene, cols, rows, None)
}

/// Variant of [`lower_flash_scene_to_ascii_scene`] allowing an explicit HUD status strip string.
pub fn lower_flash_scene_to_ascii_scene_with_hud(
    scene: &PaintScene,
    cols: usize,
    rows: usize,
    hud_line: Option<&str>,
) -> Result<PaintScene, RendererError> {
    if cols == 0 || rows < 2 || cols > 512 || rows > 256 {
        return Err(RendererError::InvalidDimensions { cols, rows });
    }
    if !scene.width.is_finite()
        || !scene.height.is_finite()
        || scene.width <= 0.0
        || scene.height <= 0.0
    {
        return Err(RendererError::NonFiniteSceneGeometry);
    }

    let stage_rows = rows - 1;
    let mut ctx = LowerContext {
        stage_w: scene.width,
        stage_h: scene.height,
        cols,
        stage_rows,
        out: Vec::new(),
    };

    for instr in &scene.instructions {
        ctx.lower_instruction(instr, IDENTITY_TRANSFORM, None, 0)?;
    }

    let hud_text = match hud_line {
        Some(custom) => sanitize_hud_line(custom, cols),
        None => sanitize_hud_line(
            &format!(
                "FLASH {}x{} | src={} | ascii={}",
                scene.width.round() as u32,
                scene.height.round() as u32,
                scene.instructions.len(),
                ctx.out.len()
            ),
            cols,
        ),
    };

    if ctx.out.len() >= MAX_LOWERED_INSTRUCTIONS {
        return Err(RendererError::InstructionBudgetExceeded {
            max: MAX_LOWERED_INSTRUCTIONS,
        });
    }

    ctx.out.push(PaintInstruction::Text(PaintText {
        base: PaintBase {
            id: Some("play_flash_hud".to_string()),
            metadata: None,
        },
        x: 0.0,
        y: (rows - 1) as f64,
        text: hud_text,
        font_ref: None,
        font_size: 1.0,
        fill: Some("#ffffff".to_string()),
        text_align: Some(TextAlign::Left),
    }));

    let mut lowered = PaintScene::new(cols as f64, rows as f64);
    lowered.background = scene.background.clone();
    lowered.id = Some("play_flash_ascii_scene".to_string());
    lowered.instructions = ctx.out;
    Ok(lowered)
}

/// Lowers `scene` to `Rect`+`Text` and renders it to an ASCII string via [`paint_vm_ascii::render`].
pub fn render_ascii_frame(
    scene: &PaintScene,
    cols: usize,
    rows: usize,
    hud_line: Option<&str>,
) -> Result<String, RendererError> {
    let ascii_scene = lower_flash_scene_to_ascii_scene_with_hud(scene, cols, rows, hud_line)?;
    let rendered = ascii_render(
        &ascii_scene,
        AsciiOptions {
            scale_x: 1,
            scale_y: 1,
        },
    )?;
    Ok(rendered)
}

#[derive(Debug, Clone, Copy)]
struct Bounds2D {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

impl Bounds2D {
    fn empty() -> Self {
        Self {
            min_x: f64::INFINITY,
            min_y: f64::INFINITY,
            max_x: f64::NEG_INFINITY,
            max_y: f64::NEG_INFINITY,
        }
    }

    fn include_point(&mut self, x: f64, y: f64) -> Result<(), RendererError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(RendererError::NonFiniteSceneGeometry);
        }
        if x < self.min_x {
            self.min_x = x;
        }
        if y < self.min_y {
            self.min_y = y;
        }
        if x > self.max_x {
            self.max_x = x;
        }
        if y > self.max_y {
            self.max_y = y;
        }
        Ok(())
    }

    fn is_valid(&self) -> bool {
        self.min_x.is_finite()
            && self.min_y.is_finite()
            && self.max_x.is_finite()
            && self.max_y.is_finite()
            && self.max_x >= self.min_x
            && self.max_y >= self.min_y
    }

    fn intersect(self, other: Self) -> Option<Self> {
        let out = Self {
            min_x: self.min_x.max(other.min_x),
            min_y: self.min_y.max(other.min_y),
            max_x: self.max_x.min(other.max_x),
            max_y: self.max_y.min(other.max_y),
        };
        if out.max_x >= out.min_x && out.max_y >= out.min_y {
            Some(out)
        } else {
            None
        }
    }
}

struct LowerContext {
    stage_w: f64,
    stage_h: f64,
    cols: usize,
    stage_rows: usize,
    out: Vec<PaintInstruction>,
}

impl LowerContext {
    fn push_instruction(&mut self, instr: PaintInstruction) -> Result<(), RendererError> {
        if self.out.len() >= MAX_LOWERED_INSTRUCTIONS {
            return Err(RendererError::InstructionBudgetExceeded {
                max: MAX_LOWERED_INSTRUCTIONS,
            });
        }
        self.out.push(instr);
        Ok(())
    }

    fn lower_instruction(
        &mut self,
        instr: &PaintInstruction,
        transform: Transform2D,
        clip_bounds: Option<Bounds2D>,
        depth: usize,
    ) -> Result<(), RendererError> {
        if depth > MAX_LOWER_DEPTH {
            return Err(RendererError::DepthLimitExceeded {
                depth,
                max: MAX_LOWER_DEPTH,
            });
        }

        match instr {
            PaintInstruction::Rect(r) => {
                if !is_visible_opt(r.fill.as_deref()) && !is_visible_opt(r.stroke.as_deref()) {
                    return Ok(());
                }
                let mut bounds = Bounds2D::empty();
                include_rect_corners(&mut bounds, r.x, r.y, r.width, r.height, transform)?;
                let fill = r
                    .fill
                    .as_deref()
                    .filter(|s| is_visible_paint(s))
                    .or_else(|| r.stroke.as_deref().filter(|s| is_visible_paint(s)))
                    .unwrap_or("#ffffff");
                self.emit_projected_bounds(bounds, clip_bounds, fill, r.base.id.clone())?;
            }
            PaintInstruction::Ellipse(e) => {
                if !is_visible_opt(e.fill.as_deref()) && !is_visible_opt(e.stroke.as_deref()) {
                    return Ok(());
                }
                if !e.cx.is_finite() || !e.cy.is_finite() || !e.rx.is_finite() || !e.ry.is_finite()
                {
                    return Err(RendererError::NonFiniteSceneGeometry);
                }
                let mut bounds = Bounds2D::empty();
                include_rect_corners(
                    &mut bounds,
                    e.cx - e.rx.abs(),
                    e.cy - e.ry.abs(),
                    e.rx.abs() * 2.0,
                    e.ry.abs() * 2.0,
                    transform,
                )?;
                let fill = e
                    .fill
                    .as_deref()
                    .filter(|s| is_visible_paint(s))
                    .or_else(|| e.stroke.as_deref().filter(|s| is_visible_paint(s)))
                    .unwrap_or("#ffffff");
                self.emit_projected_bounds(bounds, clip_bounds, fill, e.base.id.clone())?;
            }
            PaintInstruction::Line(l) => {
                if !is_visible_paint(&l.stroke) {
                    return Ok(());
                }
                let mut bounds = Bounds2D::empty();
                let (x1, y1) = apply_transform(transform, l.x1, l.y1)?;
                let (x2, y2) = apply_transform(transform, l.x2, l.y2)?;
                bounds.include_point(x1, y1)?;
                bounds.include_point(x2, y2)?;
                self.emit_projected_bounds(bounds, clip_bounds, &l.stroke, l.base.id.clone())?;
            }
            PaintInstruction::Path(p) => {
                if !is_visible_opt(p.fill.as_deref()) && !is_visible_opt(p.stroke.as_deref()) {
                    return Ok(());
                }
                let bounds = path_bounds(&p.commands, transform)?;
                let fill = p
                    .fill
                    .as_deref()
                    .filter(|s| is_visible_paint(s))
                    .or_else(|| p.stroke.as_deref().filter(|s| is_visible_paint(s)))
                    .unwrap_or("#ffffff");
                self.emit_projected_bounds(bounds, clip_bounds, fill, p.base.id.clone())?;
            }
            PaintInstruction::Text(t) => {
                if let Some(fill) = t.fill.as_deref() {
                    if !is_visible_paint(fill) {
                        return Ok(());
                    }
                }
                let (tx, ty) = apply_transform(transform, t.x, t.y)?;
                if let Some(clip) = clip_bounds {
                    if tx < clip.min_x || tx > clip.max_x || ty < clip.min_y || ty > clip.max_y {
                        return Ok(());
                    }
                }
                let col = ((tx / self.stage_w) * self.cols as f64)
                    .floor()
                    .clamp(0.0, (self.cols.saturating_sub(1)) as f64);
                let row = ((ty / self.stage_h) * self.stage_rows as f64)
                    .floor()
                    .clamp(0.0, (self.stage_rows.saturating_sub(1)) as f64);
                let avail = self.cols.saturating_sub(col as usize).max(1);
                let text = sanitize_hud_line(&t.text, avail);
                if !text.is_empty() {
                    self.push_instruction(PaintInstruction::Text(PaintText {
                        base: PaintBase {
                            id: t.base.id.clone(),
                            metadata: None,
                        },
                        x: col,
                        y: row,
                        text,
                        font_ref: None,
                        font_size: 1.0,
                        fill: t.fill.clone().or_else(|| Some("#ffffff".to_string())),
                        text_align: Some(TextAlign::Left),
                    }))?;
                }
            }
            PaintInstruction::GlyphRun(g) => {
                if g.glyphs.is_empty() {
                    return Ok(());
                }
                let mut bounds = Bounds2D::empty();
                for glyph in &g.glyphs {
                    let (gx, gy) = apply_transform(transform, glyph.x, glyph.y)?;
                    bounds.include_point(gx, gy)?;
                }
                let fill = g
                    .fill
                    .as_deref()
                    .filter(|s| is_visible_paint(s))
                    .unwrap_or("#ffffff");
                self.emit_projected_bounds(bounds, clip_bounds, fill, g.base.id.clone())?;
            }
            PaintInstruction::Image(im) => {
                let mut bounds = Bounds2D::empty();
                include_rect_corners(&mut bounds, im.x, im.y, im.width, im.height, transform)?;
                self.emit_projected_bounds(bounds, clip_bounds, "#cccccc", im.base.id.clone())?;
            }
            PaintInstruction::Gradient(_) => {
                // Paint server definition referenced by `url(#...)`; no standalone geometry.
            }
            PaintInstruction::Group(g) => {
                let next_transform = match g.transform {
                    Some(mat) => compose_transform(transform, mat)?,
                    None => transform,
                };
                for child in &g.children {
                    self.lower_instruction(child, next_transform, clip_bounds, depth + 1)?;
                }
            }
            PaintInstruction::Layer(l) => {
                let next_transform = match l.transform {
                    Some(mat) => compose_transform(transform, mat)?,
                    None => transform,
                };
                for child in &l.children {
                    self.lower_instruction(child, next_transform, clip_bounds, depth + 1)?;
                }
            }
            PaintInstruction::Clip(c) => {
                let mut local_clip = Bounds2D::empty();
                include_rect_corners(&mut local_clip, c.x, c.y, c.width, c.height, transform)?;
                let merged_clip = match (local_clip.is_valid(), clip_bounds) {
                    (true, Some(prev)) => prev.intersect(local_clip),
                    (true, None) => Some(local_clip),
                    (false, prev) => prev,
                };
                if merged_clip.is_none() && clip_bounds.is_some() {
                    return Ok(());
                }
                for child in &c.children {
                    self.lower_instruction(child, transform, merged_clip, depth + 1)?;
                }
            }
        }
        Ok(())
    }

    fn emit_projected_bounds(
        &mut self,
        raw_bounds: Bounds2D,
        clip_bounds: Option<Bounds2D>,
        fill: &str,
        id: Option<String>,
    ) -> Result<(), RendererError> {
        if !raw_bounds.is_valid() {
            return Ok(());
        }
        let clipped = match clip_bounds {
            Some(clip) => match raw_bounds.intersect(clip) {
                Some(b) => b,
                None => return Ok(()),
            },
            None => raw_bounds,
        };

        // Cull geometry wholly outside stage bounds [0, stage_w] x [0, stage_h].
        if clipped.max_x < 0.0
            || clipped.min_x > self.stage_w
            || clipped.max_y < 0.0
            || clipped.min_y > self.stage_h
        {
            return Ok(());
        }

        // Clamp against stage viewport [0, stage_w] x [0, stage_h]
        let sx1 = clipped.min_x.clamp(0.0, self.stage_w);
        let sy1 = clipped.min_y.clamp(0.0, self.stage_h);
        let sx2 = clipped.max_x.clamp(0.0, self.stage_w);
        let sy2 = clipped.max_y.clamp(0.0, self.stage_h);

        let c_start = ((sx1 / self.stage_w) * self.cols as f64)
            .floor()
            .clamp(0.0, (self.cols.saturating_sub(1)) as f64) as usize;
        let r_start = ((sy1 / self.stage_h) * self.stage_rows as f64)
            .floor()
            .clamp(0.0, (self.stage_rows.saturating_sub(1)) as f64) as usize;

        let c_end_excl = (((sx2 / self.stage_w) * self.cols as f64).ceil() as usize)
            .max(c_start + 1)
            .min(self.cols);
        let r_end_excl = (((sy2 / self.stage_h) * self.stage_rows as f64).ceil() as usize)
            .max(r_start + 1)
            .min(self.stage_rows);

        // `paint_vm_ascii` treats `x..=x+width` and `y..=y+height` inclusively.
        let width_cells = c_end_excl.saturating_sub(c_start).saturating_sub(1);
        let height_cells = r_end_excl.saturating_sub(r_start).saturating_sub(1);

        let mut rect = PaintRect::filled(
            c_start as f64,
            r_start as f64,
            width_cells as f64,
            height_cells as f64,
            fill,
        );
        rect.base.id = id;
        self.push_instruction(PaintInstruction::Rect(rect))
    }
}

fn include_rect_corners(
    bounds: &mut Bounds2D,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    transform: Transform2D,
) -> Result<(), RendererError> {
    if !x.is_finite() || !y.is_finite() || !width.is_finite() || !height.is_finite() {
        return Err(RendererError::NonFiniteSceneGeometry);
    }
    let w = width.max(0.0);
    let h = height.max(0.0);
    for (px, py) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
        let (tx, ty) = apply_transform(transform, px, py)?;
        bounds.include_point(tx, ty)?;
    }
    Ok(())
}

fn path_bounds(
    commands: &[PathCommand],
    transform: Transform2D,
) -> Result<Bounds2D, RendererError> {
    let mut bounds = Bounds2D::empty();
    for cmd in commands {
        match cmd {
            PathCommand::MoveTo { x, y } | PathCommand::LineTo { x, y } => {
                let (tx, ty) = apply_transform(transform, *x, *y)?;
                bounds.include_point(tx, ty)?;
            }
            PathCommand::QuadTo { cx, cy, x, y } => {
                let (tcx, tcy) = apply_transform(transform, *cx, *cy)?;
                let (tx, ty) = apply_transform(transform, *x, *y)?;
                bounds.include_point(tcx, tcy)?;
                bounds.include_point(tx, ty)?;
            }
            PathCommand::CubicTo {
                cx1,
                cy1,
                cx2,
                cy2,
                x,
                y,
            } => {
                let (t1x, t1y) = apply_transform(transform, *cx1, *cy1)?;
                let (t2x, t2y) = apply_transform(transform, *cx2, *cy2)?;
                let (tx, ty) = apply_transform(transform, *x, *y)?;
                bounds.include_point(t1x, t1y)?;
                bounds.include_point(t2x, t2y)?;
                bounds.include_point(tx, ty)?;
            }
            PathCommand::ArcTo {
                rx,
                ry,
                x_rotation,
                x,
                y,
                ..
            } => {
                if !rx.is_finite() || !ry.is_finite() || !x_rotation.is_finite() {
                    return Err(RendererError::NonFiniteSceneGeometry);
                }
                let (tx, ty) = apply_transform(transform, *x, *y)?;
                bounds.include_point(tx, ty)?;
            }
            PathCommand::Close => {}
        }
    }
    Ok(bounds)
}

fn apply_transform(m: Transform2D, x: f64, y: f64) -> Result<(f64, f64), RendererError> {
    if !x.is_finite() || !y.is_finite() {
        return Err(RendererError::NonFiniteSceneGeometry);
    }
    for &entry in &m {
        if !entry.is_finite() {
            return Err(RendererError::NonFiniteSceneGeometry);
        }
    }
    let tx = m[0] * x + m[2] * y + m[4];
    let ty = m[1] * x + m[3] * y + m[5];
    if !tx.is_finite() || !ty.is_finite() {
        return Err(RendererError::NonFiniteSceneGeometry);
    }
    Ok((tx, ty))
}

fn compose_transform(
    parent: Transform2D,
    child: Transform2D,
) -> Result<Transform2D, RendererError> {
    for &entry in parent.iter().chain(child.iter()) {
        if !entry.is_finite() {
            return Err(RendererError::NonFiniteSceneGeometry);
        }
    }
    let out = [
        parent[0] * child[0] + parent[2] * child[1],
        parent[1] * child[0] + parent[3] * child[1],
        parent[0] * child[2] + parent[2] * child[3],
        parent[1] * child[2] + parent[3] * child[3],
        parent[0] * child[4] + parent[2] * child[5] + parent[4],
        parent[1] * child[4] + parent[3] * child[5] + parent[5],
    ];
    for &entry in &out {
        if !entry.is_finite() {
            return Err(RendererError::NonFiniteSceneGeometry);
        }
    }
    Ok(out)
}

fn is_visible_paint(paint: &str) -> bool {
    let trimmed = paint.trim();
    !trimmed.is_empty() && trimmed != "transparent" && trimmed != "none"
}

fn is_visible_opt(paint: Option<&str>) -> bool {
    paint.is_some_and(is_visible_paint)
}

fn sanitize_hud_line(raw: &str, max_cols: usize) -> String {
    let mut out = String::with_capacity(max_cols.min(raw.len()));
    for ch in raw.chars() {
        if out.chars().count() >= max_cols {
            break;
        }
        if ch.is_ascii_control() {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}
