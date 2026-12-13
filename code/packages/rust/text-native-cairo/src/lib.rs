#![cfg(target_os = "linux")]

//! TXT03e: Cairo's font selection, extents, and glyph domain for Linux text.
//!
//! The backend is intentionally small. Cairo's toy font interface maps
//! printable ASCII to glyph IDs and positions without complex-script shaping.
//! The resolver, measurer, and shaper all repeat the same family, weight, and
//! slant selection, and the `cairo:` binding carries that recipe to the Cairo
//! painter. Non-ASCII and non-LTR requests fail explicitly instead of turning
//! source characters into invented glyph numbers.

use cairo::{Context, FontSlant, FontWeight, Format, ImageSurface};
use text_interfaces::{
    Direction, FontMetrics, FontQuery, FontResolutionError, FontResolver, FontStretch, Glyph,
    ShapeOptions, ShapedRun, ShapedText, ShapingError, TextShaper,
};
pub use text_interfaces::{FontStyle, FontWeight as CssFontWeight};

pub const VERSION: &str = "0.1.0";
const EM_UNITS: u32 = 1000;

/// The requested face recipe passed consistently through metrics, shaping,
/// and Cairo painting. Cairo/Fontconfig resolve the recipe to a host font.
#[derive(Clone, Debug)]
pub struct CairoFontHandle {
    family: String,
    weight: CssFontWeight,
    style: FontStyle,
}

impl CairoFontHandle {
    pub fn family(&self) -> &str {
        &self.family
    }

    pub fn weight(&self) -> CssFontWeight {
        self.weight
    }

    pub fn style(&self) -> FontStyle {
        self.style
    }

    /// Stable description of the same toy-font recipe used by this handle.
    pub fn font_ref(&self) -> String {
        format!(
            "cairo:{}@w{};s{}",
            encode_family(&self.family),
            self.weight.0,
            style_name(self.style)
        )
    }
}

/// Resolves the first family in the CSS fallback list to a Cairo font recipe.
/// Cairo owns physical face selection; this resolver never manufactures a
/// glyph ID or opens a font file on behalf of a reusable library caller.
#[derive(Clone, Copy, Debug, Default)]
pub struct CairoFontResolver;

impl CairoFontResolver {
    pub const fn new() -> Self {
        Self
    }
}

impl FontResolver for CairoFontResolver {
    type Handle = CairoFontHandle;

    fn resolve(&self, query: &FontQuery) -> Result<Self::Handle, FontResolutionError> {
        let family = query
            .family_names
            .first()
            .ok_or(FontResolutionError::EmptyQuery)?;
        if family.trim().is_empty() || family.contains('\0') {
            return Err(FontResolutionError::NoFamilyFound);
        }
        if query.weight.0 == 0 || query.weight.0 > 1000 {
            return Err(FontResolutionError::InvalidWeight(query.weight.0));
        }
        if query.stretch != FontStretch::Normal {
            return Err(FontResolutionError::LoadFailed(
                "TXT03e does not implement font stretch".into(),
            ));
        }
        Ok(CairoFontHandle {
            family: family.clone(),
            weight: query.weight,
            style: query.style,
        })
    }
}

/// Cairo-backed metrics measured at a synthetic 1000-pixel em.
#[derive(Clone, Copy, Debug, Default)]
pub struct CairoFontMetrics;

impl CairoFontMetrics {
    pub const fn new() -> Self {
        Self
    }
}

impl FontMetrics for CairoFontMetrics {
    type Handle = CairoFontHandle;

    fn units_per_em(&self, _font: &Self::Handle) -> u32 {
        EM_UNITS
    }

    fn ascent(&self, font: &Self::Handle) -> i32 {
        metric_value(font, |context| {
            context.font_extents().map(|value| value.ascent())
        })
    }

    fn descent(&self, font: &Self::Handle) -> i32 {
        metric_value(font, |context| {
            context.font_extents().map(|value| value.descent())
        })
    }

    fn line_gap(&self, font: &Self::Handle) -> i32 {
        metric_value(font, |context| {
            context
                .font_extents()
                .map(|value| (value.height() - value.ascent() - value.descent()).max(0.0))
        })
    }

    fn x_height(&self, font: &Self::Handle) -> Option<i32> {
        Some(metric_value(font, |context| {
            context
                .text_extents("x")
                .map(|value| (-value.y_bearing()).max(0.0))
        }))
    }

    fn cap_height(&self, font: &Self::Handle) -> Option<i32> {
        Some(metric_value(font, |context| {
            context
                .text_extents("H")
                .map(|value| (-value.y_bearing()).max(0.0))
        }))
    }

    fn family_name(&self, font: &Self::Handle) -> String {
        font.family.clone()
    }
}

/// Cairo's scaled-font mapper, restricted to one ASCII glyph per source byte.
#[derive(Clone, Copy, Debug, Default)]
pub struct CairoTextShaper;

impl CairoTextShaper {
    pub const fn new() -> Self {
        Self
    }
}

impl TextShaper for CairoTextShaper {
    type Handle = CairoFontHandle;

    fn shape(
        &self,
        text: &str,
        font: &Self::Handle,
        size: f32,
        options: &ShapeOptions,
    ) -> Result<ShapedText, ShapingError> {
        validate_shape_request(text, size, options)?;
        if text.is_empty() {
            return Ok(ShapedText::empty());
        }

        let context = context_for(font, f64::from(size));
        let scaled = context.scaled_font();
        let (glyphs, clusters) = scaled
            .text_to_glyphs(0.0, 0.0, text)
            .map_err(|error| ShapingError::ShapingFailed(error.to_string()))?;
        if glyphs.len() != text.len()
            || clusters
                .iter()
                .any(|cluster| cluster.num_bytes() != cluster.num_glyphs())
            || clusters
                .iter()
                .map(|cluster| cluster.num_bytes())
                .sum::<i32>()
                != text.len() as i32
        {
            return Err(ShapingError::ShapingFailed(
                "Cairo did not produce one glyph per printable ASCII byte".into(),
            ));
        }

        let total_advance = scaled.text_extents(text).x_advance();
        let mut pen_x = 0.0;
        let shaped_glyphs = glyphs
            .iter()
            .enumerate()
            .map(|(index, glyph)| {
                let next_x = glyphs
                    .get(index + 1)
                    .map(|next| next.x())
                    .unwrap_or(total_advance);
                let advance = next_x - glyph.x();
                let output = Glyph {
                    glyph_id: u32::try_from(glyph.index()).map_err(|_| {
                        ShapingError::ShapingFailed("Cairo glyph ID exceeds TXT00 range".into())
                    })?,
                    cluster: index as u32,
                    x_advance: advance as f32,
                    y_advance: 0.0,
                    x_offset: (glyph.x() - pen_x) as f32,
                    y_offset: glyph.y() as f32,
                };
                pen_x += advance;
                Ok(output)
            })
            .collect::<Result<Vec<_>, ShapingError>>()?;
        let x_advance_total = shaped_glyphs
            .iter()
            .map(|glyph| glyph.x_advance)
            .sum::<f32>();
        Ok(ShapedText::single(ShapedRun {
            glyphs: shaped_glyphs,
            x_advance_total,
            font_ref: font.font_ref(),
        }))
    }

    fn font_ref(&self, font: &Self::Handle) -> String {
        font.font_ref()
    }
}

/// Parse a paint binding without changing the glyph namespace it identifies.
/// The painter calls this same codec before selecting a Cairo font face.
pub fn parse_font_ref(binding: &str) -> Option<(String, CssFontWeight, FontStyle)> {
    let body = binding.strip_prefix("cairo:")?;
    let (encoded_family, attributes) = body.rsplit_once("@w")?;
    let (weight, style) = attributes.split_once(";s")?;
    let weight = weight.parse::<u16>().ok()?;
    if weight == 0 || weight > 1000 {
        return None;
    }
    let style = match style {
        "normal" => FontStyle::Normal,
        "italic" => FontStyle::Italic,
        "oblique" => FontStyle::Oblique,
        _ => return None,
    };
    let family = decode_family(encoded_family)?;
    if family.trim().is_empty() || family.contains('\0') {
        return None;
    }
    Some((family, CssFontWeight(weight), style))
}

/// Create a tiny in-memory target and select the face recipe once for Cairo.
fn context_for(font: &CairoFontHandle, size: f64) -> Context {
    let surface = ImageSurface::create(Format::ARgb32, 1, 1)
        .expect("Cairo must create an in-memory font-measurement surface");
    let context = Context::new(&surface).expect("Cairo must create a font context");
    context.select_font_face(
        &font.family,
        cairo_slant(font.style),
        cairo_weight(font.weight),
    );
    context.set_font_size(size);
    context
}

/// FontMetrics is infallible by contract. Resolution and shape failures remain
/// errors; only an unexpected Cairo extent failure maps to a zero optional.
fn metric_value(
    font: &CairoFontHandle,
    measure: impl FnOnce(&Context) -> Result<f64, cairo::Error>,
) -> i32 {
    measure(&context_for(font, f64::from(EM_UNITS)))
        .unwrap_or(0.0)
        .round() as i32
}

fn validate_shape_request(
    text: &str,
    size: f32,
    options: &ShapeOptions,
) -> Result<(), ShapingError> {
    if !size.is_finite() || size <= 0.0 {
        return Err(ShapingError::ShapingFailed(
            "Cairo text size must be finite and positive".into(),
        ));
    }
    if !text.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) {
        return Err(ShapingError::UnsupportedScript(
            "TXT03e supports printable 7-bit ASCII only".into(),
        ));
    }
    if options.direction != Direction::Ltr {
        return Err(ShapingError::UnsupportedDirection(options.direction));
    }
    if options
        .script
        .as_deref()
        .is_some_and(|script| script != "Latn")
    {
        return Err(ShapingError::UnsupportedScript(
            options.script.clone().unwrap_or_default(),
        ));
    }
    if !options.features.is_empty() {
        return Err(ShapingError::ShapingFailed(
            "TXT03e does not implement OpenType feature overrides".into(),
        ));
    }
    Ok(())
}

fn cairo_weight(weight: CssFontWeight) -> FontWeight {
    if weight.0 >= 600 {
        FontWeight::Bold
    } else {
        FontWeight::Normal
    }
}

fn cairo_slant(style: FontStyle) -> FontSlant {
    match style {
        FontStyle::Normal => FontSlant::Normal,
        FontStyle::Italic => FontSlant::Italic,
        FontStyle::Oblique => FontSlant::Oblique,
    }
}

fn style_name(style: FontStyle) -> &'static str {
    match style {
        FontStyle::Normal => "normal",
        FontStyle::Italic => "italic",
        FontStyle::Oblique => "oblique",
    }
}

/// Escape the binding delimiters while leaving ordinary family names readable.
fn encode_family(family: &str) -> String {
    let mut encoded = String::with_capacity(family.len());
    for byte in family.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b' ' | b'-' | b'_' | b'.') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(hex_digit(byte >> 4));
            encoded.push(hex_digit(byte & 0x0f));
        }
    }
    encoded
}

fn decode_family(encoded: &str) -> Option<String> {
    let bytes = encoded.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = *bytes.get(index + 1)?;
            let low = *bytes.get(index + 2)?;
            decoded.push((hex_value(high)? << 4) | hex_value(low)?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

fn hex_digit(value: u8) -> char {
    char::from(if value < 10 {
        b'0' + value
    } else {
        b'A' + value - 10
    })
}

fn hex_value(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'A'..=b'F' => Some(value - b'A' + 10),
        b'a'..=b'f' => Some(value - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolved_font(weight: u16, style: FontStyle) -> CairoFontHandle {
        CairoFontResolver
            .resolve(
                &FontQuery::named("serif")
                    .with_weight(CssFontWeight(weight))
                    .with_style(style),
            )
            .expect("resolve Cairo's serif recipe")
    }

    #[test]
    fn cairo_extents_and_glyph_advances_are_real_and_agree() {
        let font = resolved_font(400, FontStyle::Normal);
        let metrics = CairoFontMetrics;
        let shaped = CairoTextShaper
            .shape("World Wide Web", &font, 24.0, &ShapeOptions::default())
            .expect("shape printable Latin text");
        let run = &shaped.runs[0];

        assert_eq!(metrics.units_per_em(&font), EM_UNITS);
        assert!(metrics.ascent(&font) > 0);
        assert!(metrics.descent(&font) > 0);
        assert_eq!(run.glyphs.len(), "World Wide Web".len());
        assert!(run.glyphs.iter().all(|glyph| glyph.x_advance > 0.0));
        assert!(run
            .glyphs
            .iter()
            .any(|glyph| glyph.glyph_id != u32::from(b'W')));
        let expected_advance = context_for(&font, 24.0)
            .scaled_font()
            .text_extents("World Wide Web")
            .x_advance() as f32;
        assert!((run.x_advance_total - expected_advance).abs() < 0.01);
        assert_eq!(run.font_ref, font.font_ref());
        assert_eq!(CairoTextShaper.font_ref(&font), run.font_ref);
    }

    #[test]
    fn unsupported_input_is_rejected_before_glyph_emission() {
        let font = resolved_font(400, FontStyle::Normal);
        for text in ["café", "日本語", "Hello\nWorld", "tab\ttext"] {
            assert!(matches!(
                CairoTextShaper.shape(text, &font, 16.0, &ShapeOptions::default()),
                Err(ShapingError::UnsupportedScript(_))
            ));
        }
        for direction in [Direction::Rtl, Direction::Ttb, Direction::Btt] {
            assert!(matches!(
                CairoTextShaper.shape(
                    "Hello",
                    &font,
                    16.0,
                    &ShapeOptions {
                        direction,
                        ..ShapeOptions::default()
                    }
                ),
                Err(ShapingError::UnsupportedDirection(_))
            ));
        }
        assert!(matches!(
            CairoTextShaper.shape(
                "Hello",
                &font,
                16.0,
                &ShapeOptions {
                    script: Some("Arab".into()),
                    ..ShapeOptions::default()
                }
            ),
            Err(ShapingError::UnsupportedScript(_))
        ));
        assert!(matches!(
            CairoTextShaper.shape(
                "Hello",
                &font,
                16.0,
                &ShapeOptions {
                    features: vec![("kern".into(), text_interfaces::FeatureValue::Bool(false))],
                    ..ShapeOptions::default()
                }
            ),
            Err(ShapingError::ShapingFailed(_))
        ));
    }

    #[test]
    fn font_binding_round_trips_family_style_and_weight() {
        let font = resolved_font(700, FontStyle::Italic);
        assert_eq!(
            parse_font_ref(&font.font_ref()),
            Some(("serif".into(), CssFontWeight(700), FontStyle::Italic))
        );
        assert_eq!(parse_font_ref("directwrite:Segoe UI@16"), None);
        assert_eq!(parse_font_ref("cairo:bad@w0;snormal"), None);
        assert_eq!(parse_font_ref("cairo:bad@w700;sunknown"), None);
        assert_eq!(parse_font_ref("cairo:%00@w400;snormal"), None);
        assert_eq!(parse_font_ref("cairo:\0@w400;snormal"), None);
        assert_eq!(parse_font_ref("cairo:@w400;snormal"), None);
        assert_eq!(parse_font_ref("cairo:%20%20@w400;snormal"), None);

        let family = "Times@New Roman; Serif";
        let mut font = font;
        font.family = family.into();
        assert_eq!(
            parse_font_ref(&font.font_ref()),
            Some((family.into(), CssFontWeight(700), FontStyle::Italic))
        );
    }

    #[test]
    fn resolver_rejects_hostile_or_unsupported_font_requests() {
        assert!(matches!(
            CairoFontResolver.resolve(&FontQuery::named("bad\0family")),
            Err(FontResolutionError::NoFamilyFound)
        ));
        for weight in [0, 1001] {
            assert!(matches!(
                CairoFontResolver
                    .resolve(&FontQuery::named("serif").with_weight(CssFontWeight(weight))),
                Err(FontResolutionError::InvalidWeight(_))
            ));
        }
        assert!(matches!(
            CairoFontResolver
                .resolve(&FontQuery::named("serif").with_stretch(FontStretch::Condensed)),
            Err(FontResolutionError::LoadFailed(_))
        ));
    }
}
