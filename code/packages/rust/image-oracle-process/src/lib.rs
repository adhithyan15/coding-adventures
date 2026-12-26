//! # image-oracle-process
//!
//! A [`ReferenceDecoder`] that asks an external program, without ever starting
//! one itself.
//!
//! ```text
//!  image bytes ──▶ OracleReference ──ProcessRequest──▶ ProcessRunner (injected)
//!                        ▲                                   │ djpeg / giftext / giftopnm / pngtopam
//!                        └────────── ProcessOutput ◀─────────┘
//! ```
//!
//! The request is built so that nothing in a file name or an image can become
//! a command: the program is a member of a fixed enum, the arguments are
//! constants, and the image goes in on standard input. Only the composition
//! root (the `toy-gallery` program) knows how to run anything.
//!
//! | tool | arguments | success | damaged |
//! |---|---|---|---|
//! | `djpeg` (libjpeg-turbo) | `-rgb -pnm` | exit 0, PPM on stdout | exit 1 (rejected) or 2 (warnings) |
//! | `giftext` (giflib) | none | exit 0, the screen size and each image's position | exit 1 |
//! | `giftopnm` (netpbm) | `-image=1` | exit 0, the first image as PBM, PGM or PPM | exit 1 |
//! | `giftopnm` | `-image=1 -alphaout=-` | exit 0, its transparency mask as PBM | exit 1 |
//! | `pngtopam` (netpbm) | `-alphapam` | exit 0, colour and alpha as PAM | exit 1 |
//!
//! # Why three programs for a GIF
//!
//! `gif2rgb` looks like the obvious choice and is the wrong one. It composites
//! every frame of an animation, writes the palette colour where a pixel is
//! transparent, and uses the last image's colour table for the whole screen,
//! so real files give false mismatches. `giftopnm -image=1` reads one image
//! with its own colour table and reports transparency separately; `giftext`
//! says where on the logical screen that image belongs. The reference picture
//! is the screen, transparent black, with the first image placed on it.
//!
//! A JPEG that libjpeg warns about (exit 2) or cannot decode (exit 1) is
//! "the reference says damaged".
//!
//! A broken tool looks exactly like that (`/bin/false` exits 1 for every
//! file, and so does `djpeg` given a flag it does not know). So before a
//! "damaged" answer is believed, the same program with the same arguments is
//! run on a tiny file known to be good; if it cannot read that either, the
//! reference is unavailable, which fails the run.
//!
//! Anything else (cannot start, timeout, signal, another status, too much
//! output, output that does not parse) is an error, which the oracle reports
//! as `inconclusive` and which fails the run. It is never read as agreement.

mod giftext;
mod sbit;

use gallery_corpus::gif::assemble;
use gallery_corpus::{Case, Format};
use image_oracle::{pnm, Reference, ReferenceDecoder, ReferenceError};
use pixel_container::PixelContainer;

/// `giftext` prints a few lines per image; a file that makes it say more
/// than this is left unjudged.
const MAX_GIFTEXT_BYTES: usize = 1 << 20;

/// Most output of a control run.
const MAX_CONTROL_BYTES: usize = 1 << 12;

/// A 1x1 grey JPEG written by `cjpeg -grayscale -optimize`.
const CONTROL_JPEG: [u8; 159] = [
    0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x08, 0x06, 0x06, 0x07, 0x06, 0x05, 0x08,
    0x07, 0x07, 0x07, 0x09, 0x09, 0x08, 0x0a, 0x0c, 0x14, 0x0d, 0x0c, 0x0b, 0x0b, 0x0c, 0x19, 0x12,
    0x13, 0x0f, 0x14, 0x1d, 0x1a, 0x1f, 0x1e, 0x1d, 0x1a, 0x1c, 0x1c, 0x20, 0x24, 0x2e, 0x27, 0x20,
    0x22, 0x2c, 0x23, 0x1c, 0x1c, 0x28, 0x37, 0x29, 0x2c, 0x30, 0x31, 0x34, 0x34, 0x34, 0x1f, 0x27,
    0x39, 0x3d, 0x38, 0x32, 0x3c, 0x2e, 0x33, 0x34, 0x32, 0xff, 0xc0, 0x00, 0x0b, 0x08, 0x00, 0x01,
    0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xff, 0xc4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xc4, 0x00, 0x14,
    0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xff, 0xda, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3f, 0x00, 0x3f, 0xff, 0xd9,
];

/// A 1x1 grey 8-bit PNG.
const CONTROL_PNG: [u8; 67] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x00, 0x00, 0x00, 0x00, 0x3a, 0x7e, 0x9b,
    0x55, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x68, 0x00, 0x00, 0x00,
    0x82, 0x00, 0x81, 0xda, 0x45, 0x08, 0x3b, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];

/// The one warning that does not disqualify an answer, as libpng writes it.
///
/// libpng 1.6.43 `png.c`, `png_compare_ICC_profile_with_sRGB`, recognises a few
/// old sRGB profiles with bad header data by their checksums and reports
/// `known incorrect sRGB profile` for the `iCCP` chunk (`png_icc_set_sRGB`
/// calls it from `png_colorspace_set_ICC`):
/// <https://raw.githubusercontent.com/pnggroup/libpng/v1.6.43/png.c>.
/// The complaint is about the colour profile, which libpng does not apply to
/// samples and `pngtopam -alphapam` does not read, so the pixels are the same
/// with or without it. Such profiles are common in real files.
const ICCP_SRGB_WARNING: &[u8] = b"libpng warning: iCCP: known incorrect sRGB profile\n";

/// Whether `stderr`, all of it, is a warning known not to touch the pixels of
/// `tool`. Equality, not a search: one byte more or less, or a second line,
/// and the answer is not believed.
fn harmless_warning(tool: Tool, stderr: &[u8]) -> bool {
    tool == Tool::PngImage && stderr == ICCP_SRGB_WARNING
}

/// How a tool that ran answered.
enum Answer {
    /// Exit 0 and nothing suspicious: its standard output.
    Good(Vec<u8>),
    /// It says the input is damaged. `djpeg` with warnings (exit 2) still
    /// writes a picture, which is kept; every other case leaves this empty.
    Damaged(Vec<u8>),
}

/// The programs that may be asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// libjpeg-turbo's decoder.
    Djpeg,
    /// giflib's describer: screen size and image positions.
    GifText,
    /// netpbm's reader: the colours of the first image.
    GifImage,
    /// netpbm's reader: the transparency mask of the first image.
    GifAlpha,
    /// netpbm's PNG reader, colour and alpha together.
    PngImage,
}

impl Tool {
    /// Its arguments: always constants.
    pub fn args(self) -> &'static [&'static str] {
        match self {
            Self::Djpeg => &["-rgb", "-pnm"],
            Self::GifText => &[],
            Self::GifImage => &["-image=1"],
            Self::GifAlpha => &["-image=1", "-alphaout=-"],
            Self::PngImage => &["-alphapam"],
        }
    }
}

/// What the runner is asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessRequest<'a> {
    /// Which program.
    pub tool: Tool,
    /// Its argument vector, passed without a shell.
    pub args: &'static [&'static str],
    /// Bytes for standard input.
    pub stdin: &'a [u8],
    /// The runner must fail rather than collect more than this.
    pub max_stdout: usize,
    /// The runner must kill the program after this long.
    pub deadline_ms: u64,
}

/// What the program did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessOutput {
    /// Exit status, or `None` if a signal ended it.
    pub status: Option<i32>,
    /// Collected standard output.
    pub stdout: Vec<u8>,
    /// What it wrote to standard error, at most [`MAX_STDERR_BYTES`] and one.
    pub stderr: Vec<u8>,
}

/// How much of standard error a runner keeps. On a successful run anything but
/// the one excused line disqualifies the answer, and that line is far shorter
/// than this, so a cut-off output can never pass for it.
pub const MAX_STDERR_BYTES: usize = 1 << 12;

/// Why the program could not be run to completion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunError {
    /// It could not be started (not configured, not found, not permitted).
    Spawn,
    /// It outlived the deadline.
    Timeout,
    /// It wrote more than `max_stdout`.
    OutputTooLarge,
    /// A pipe failed.
    Io,
}

/// Runs a program on the reference's behalf.
pub trait ProcessRunner {
    /// Runs `request` to completion.
    fn run(&self, request: &ProcessRequest<'_>) -> Result<ProcessOutput, RunError>;
}

impl<T: ProcessRunner + ?Sized> ProcessRunner for Box<T> {
    fn run(&self, request: &ProcessRequest<'_>) -> Result<ProcessOutput, RunError> {
        (**self).run(request)
    }
}

/// Limits on a tool call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolLimits {
    /// Bytes of input given to a tool.
    pub max_input_bytes: usize,
    /// Pixels of the picture it may return.
    pub max_pixels: u64,
    /// Time allowed, in milliseconds.
    pub deadline_ms: u64,
}

impl Default for ToolLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 1 << 24,
            max_pixels: 1 << 24,
            deadline_ms: 10_000,
        }
    }
}

/// The oracle over a runner.
pub struct OracleReference<R> {
    runner: R,
    limits: ToolLimits,
}

impl<R: ProcessRunner> OracleReference<R> {
    /// Asks `runner`, within `limits`.
    pub fn new(runner: R, limits: ToolLimits) -> Self {
        Self { runner, limits }
    }

    /// The runner, for callers that want to inspect it.
    pub fn runner(&self) -> &R {
        &self.runner
    }
}

/// Where `giftext` puts the screen and the first image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Placement {
    screen: (u32, u32),
    left: u32,
    top: u32,
}

/// The decimal number after `key` in `line`.
fn field(line: &str, key: &str) -> Option<u32> {
    let rest = line.get(line.find(key)?.saturating_add(key.len())..)?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest.get(..end)?.parse().ok()
}

/// Read the screen size and the first image's position out of `giftext`.
/// The file's own comment text is printed too, so only the first line of
/// each kind counts; a forged one can only cause a mismatch or an error.
fn placement(text: &[u8]) -> Option<Placement> {
    let text = String::from_utf8_lossy(text);
    let mut lines = text.lines();
    let screen = lines.find(|l| l.trim_start().starts_with("Screen Size - "))?;
    let screen = (field(screen, "Width = ")?, field(screen, "Height = ")?);
    lines.find(|l| *l == "Image #1:")?;
    let image = lines.find(|l| l.trim_start().starts_with("Image Size - "))?;
    Some(Placement {
        screen,
        left: field(image, "Left = ")?,
        top: field(image, "Top = ")?,
    })
}

/// Lay `image` (with its mask, white meaning opaque) on a transparent screen.
/// `None` when it does not fit.
fn composite(
    image: &PixelContainer,
    mask: &PixelContainer,
    at: Placement,
) -> Option<PixelContainer> {
    let (width, height) = at.screen;
    if (mask.width, mask.height) != (image.width, image.height)
        || at.left.checked_add(image.width)? > width
        || at.top.checked_add(image.height)? > height
    {
        return None;
    }
    let bytes = usize::try_from(u64::from(width).checked_mul(u64::from(height))?)
        .ok()?
        .checked_mul(4)?;
    let mut data = vec![0u8; bytes];
    let row = usize::try_from(image.width).ok()?.checked_mul(4)?;
    if row == 0 {
        return None;
    }
    let pairs = image
        .data
        .chunks_exact(row)
        .zip(mask.data.chunks_exact(row));
    for (y, (colours, alphas)) in (at.top..).zip(pairs) {
        let start = u64::from(y)
            .checked_mul(u64::from(width))?
            .checked_add(u64::from(at.left))?
            .checked_mul(4)?;
        let start = usize::try_from(start).ok()?;
        let target = data.get_mut(start..start.checked_add(row)?)?;
        let (out, _) = target.as_chunks_mut::<4>();
        let (colours, _) = colours.as_chunks::<4>();
        let (alphas, _) = alphas.as_chunks::<4>();
        for ((out, &[r, g, b, _]), &[alpha, ..]) in out.iter_mut().zip(colours).zip(alphas) {
            *out = [r, g, b, alpha];
        }
    }
    Some(PixelContainer {
        width,
        height,
        data,
    })
}

impl<R: ProcessRunner> OracleReference<R> {
    /// Run one tool.
    fn ask(&self, tool: Tool, input: &[u8], max_stdout: usize) -> Result<Answer, ReferenceError> {
        let output = self
            .runner
            .run(&ProcessRequest {
                tool,
                args: tool.args(),
                stdin: input,
                max_stdout,
                deadline_ms: self.limits.deadline_ms,
            })
            .map_err(|_| ReferenceError::Unavailable)?;
        // Do not trust the runner to have kept its promise.
        if output.stdout.len() > max_stdout {
            return Err(ReferenceError::Unavailable);
        }
        match (tool, output.status) {
            // A warning with exit status 0 may mean the pixels are a guess, so
            // anything on standard error disqualifies the answer, except the
            // one line `harmless_warning` names.
            (_, Some(0))
                if !output.stderr.is_empty() && !harmless_warning(tool, &output.stderr) =>
            {
                Err(ReferenceError::Warned)
            }
            (_, Some(0)) => Ok(Answer::Good(output.stdout)),
            (Tool::Djpeg, Some(1 | 2))
            | (Tool::GifText | Tool::GifImage | Tool::GifAlpha | Tool::PngImage, Some(1)) => {
                self.control(tool)?;
                let picture = match (tool, output.status) {
                    (Tool::Djpeg, Some(2)) => output.stdout,
                    _ => Vec::new(),
                };
                Ok(Answer::Damaged(picture))
            }
            _ => Err(ReferenceError::Unavailable),
        }
    }

    /// Show that `tool` still reads a good file.
    fn control(&self, tool: Tool) -> Result<(), ReferenceError> {
        let gif;
        let input: &[u8] = match tool {
            Tool::Djpeg => &CONTROL_JPEG,
            Tool::PngImage => &CONTROL_PNG,
            _ => {
                gif = assemble(1, 1, &[[0; 3], [255; 3]], &[1])
                    .map_err(|_| ReferenceError::Unavailable)?;
                &gif
            }
        };
        let output = self
            .runner
            .run(&ProcessRequest {
                tool,
                args: tool.args(),
                stdin: input,
                max_stdout: MAX_CONTROL_BYTES,
                deadline_ms: self.limits.deadline_ms,
            })
            .map_err(|_| ReferenceError::Unavailable)?;
        let read = match tool {
            Tool::GifText => placement(&output.stdout).is_some(),
            _ => pnm::parse(&output.stdout, 1).is_ok(),
        };
        let quiet = output.status == Some(0) && output.stderr.is_empty();
        if quiet && output.stdout.len() <= MAX_CONTROL_BYTES && read {
            Ok(())
        } else {
            Err(ReferenceError::Unavailable)
        }
    }

    fn gif(&self, input: &[u8], max_stdout: usize) -> Result<Reference, ReferenceError> {
        // `giftext-empty-comment`: see the `giftext` module.
        let listed = giftext::without_empty_comments(input);
        let Answer::Good(text) = self.ask(Tool::GifText, &listed, MAX_GIFTEXT_BYTES)? else {
            return Ok(Reference::Damaged);
        };
        let at = placement(&text).ok_or(ReferenceError::Unavailable)?;
        let Answer::Good(colours) = self.ask(Tool::GifImage, input, max_stdout)? else {
            return Ok(Reference::Damaged);
        };
        let Answer::Good(alphas) = self.ask(Tool::GifAlpha, input, max_stdout)? else {
            return Ok(Reference::Damaged);
        };
        let parse =
            |bytes: &[u8]| pnm::parse(bytes, self.limits.max_pixels).map_err(ReferenceError::Pnm);
        composite(&parse(&colours)?, &parse(&alphas)?, at)
            .map(Reference::Image)
            .ok_or(ReferenceError::Size)
    }
}

impl<R: ProcessRunner> ReferenceDecoder for OracleReference<R> {
    fn reference(&self, case: &Case, input: &[u8]) -> Result<Reference, ReferenceError> {
        if input.len() > self.limits.max_input_bytes {
            return Err(ReferenceError::Size);
        }
        let pixels = u64::from(case.width).saturating_mul(u64::from(case.height));
        if pixels > self.limits.max_pixels {
            return Err(ReferenceError::Size);
        }
        // Three bytes a pixel, plus room for a PNM header. A PNG may carry
        // alpha and sixteen bits a sample, and its PAM header is longer.
        let (per_pixel, header) = match case.format {
            Format::Jpeg | Format::Gif => (3, 64),
            Format::Png => (8, 128),
        };
        let max_stdout = usize::try_from(pixels.saturating_mul(per_pixel).saturating_add(header))
            .map_err(|_| ReferenceError::Size)?;
        let reference = match case.format {
            Format::Jpeg => match self.ask(Tool::Djpeg, input, max_stdout)? {
                // Only a whole picture of the stated size counts as one.
                Answer::Damaged(out) => match pnm::parse(&out, self.limits.max_pixels) {
                    Ok(image) if (image.width, image.height) == (case.width, case.height) => {
                        Reference::DamagedImage(image)
                    }
                    _ => Reference::Damaged,
                },
                Answer::Good(out) => Reference::Image(
                    pnm::parse(&out, self.limits.max_pixels).map_err(ReferenceError::Pnm)?,
                ),
            },
            Format::Gif => self.gif(input, max_stdout)?,
            // Without `sBIT`, which makes `pngtopam` rescale and warn.
            Format::Png => {
                match self.ask(Tool::PngImage, &sbit::without_sbit(input), max_stdout)? {
                    Answer::Damaged(_) => Reference::Damaged,
                    Answer::Good(out) => Reference::Image(
                        pnm::parse(&out, self.limits.max_pixels).map_err(ReferenceError::Pnm)?,
                    ),
                }
            }
        };
        match &reference {
            Reference::Image(image) if (image.width, image.height) != (case.width, case.height) => {
                Err(ReferenceError::Size)
            }
            _ => Ok(reference),
        }
    }
}
