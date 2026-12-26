//! # image-oracle-process
//!
//! A [`ReferenceDecoder`] that asks an external program, without ever starting
//! one itself.
//!
//! ```text
//!  image bytes ──▶ OracleReference ──ProcessRequest──▶ ProcessRunner (injected)
//!                        ▲                                   │ djpeg / giftext / giftopnm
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
//! "the reference says damaged", never "inconclusive".
//!
//! Anything else (cannot start, timeout, signal, another status, too much
//! output, output that does not parse) is an error, which the oracle reports
//! as `inconclusive` and which fails the run. It is never read as agreement.

use gallery_corpus::{Case, Format};
use image_oracle::{pnm, Reference, ReferenceDecoder, ReferenceError};
use pixel_container::PixelContainer;

/// `giftext` prints a few lines per image; a file that makes it say more
/// than this is left unjudged.
const MAX_GIFTEXT_BYTES: usize = 1 << 20;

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
}

impl Tool {
    /// Its arguments: always constants.
    pub fn args(self) -> &'static [&'static str] {
        match self {
            Self::Djpeg => &["-rgb", "-pnm"],
            Self::GifText => &[],
            Self::GifImage => &["-image=1"],
            Self::GifAlpha => &["-image=1", "-alphaout=-"],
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
}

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
    /// Run one tool. `Ok(None)` means it says the input is damaged.
    fn ask(
        &self,
        tool: Tool,
        input: &[u8],
        max_stdout: usize,
    ) -> Result<Option<Vec<u8>>, ReferenceError> {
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
            (_, Some(0)) => Ok(Some(output.stdout)),
            (Tool::Djpeg, Some(1 | 2))
            | (Tool::GifText | Tool::GifImage | Tool::GifAlpha, Some(1)) => Ok(None),
            _ => Err(ReferenceError::Unavailable),
        }
    }

    fn gif(&self, input: &[u8], max_stdout: usize) -> Result<Reference, ReferenceError> {
        let Some(text) = self.ask(Tool::GifText, input, MAX_GIFTEXT_BYTES)? else {
            return Ok(Reference::Damaged);
        };
        let at = placement(&text).ok_or(ReferenceError::Unavailable)?;
        let Some(colours) = self.ask(Tool::GifImage, input, max_stdout)? else {
            return Ok(Reference::Damaged);
        };
        let Some(alphas) = self.ask(Tool::GifAlpha, input, max_stdout)? else {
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
        // Three bytes a pixel, plus room for a PNM header.
        let max_stdout = usize::try_from(pixels.saturating_mul(3).saturating_add(64))
            .map_err(|_| ReferenceError::Size)?;
        let reference = match case.format {
            Format::Jpeg => match self.ask(Tool::Djpeg, input, max_stdout)? {
                None => Reference::Damaged,
                Some(out) => Reference::Image(
                    pnm::parse(&out, self.limits.max_pixels).map_err(ReferenceError::Pnm)?,
                ),
            },
            Format::Gif => self.gif(input, max_stdout)?,
        };
        match &reference {
            Reference::Image(image) if (image.width, image.height) != (case.width, case.height) => {
                Err(ReferenceError::Size)
            }
            _ => Ok(reference),
        }
    }
}
