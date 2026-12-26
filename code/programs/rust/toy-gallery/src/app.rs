//! Upload a picture (flow F1 with the thumbnail and PNG export of F2 and F5).
//!
//! The upload's name and caption are **data**. No path, key or command is
//! ever built from them: items are stored under the SHA-256 of the file.
//!
//! ```text
//!  <digest>.orig        the bytes as uploaded
//!  <digest>.png         decoded, re-encoded
//!  <digest>.thumb.png   fit into a square of `thumbnail_edge`
//!  <digest>.post        the record, written LAST: it is the commit point
//! ```
//!
//! If any write fails there is no record, so there is no post; uploading the
//! same file again overwrites the leftovers and completes it.

use coding_adventures_sha256::sha256_hex;
use gallery_corpus::{Format, StoreError};
use image_geometric_transforms::{scale, Interpolation};
use image_oracle::codec::{attempt, Attempt, CodecUnderTest};
use image_oracle::compare::buffer_is_consistent;
use image_oracle::Refusal;
use pixel_container::PixelContainer;

use crate::probe::{declared_pixels, sniff};

/// Durable named items.
pub trait GalleryStore {
    /// Stores `bytes` under `name`, replacing any previous item as a whole.
    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), StoreError>;
    /// The item, refusing one over `max_len`.
    fn read(&self, name: &str, max_len: usize) -> Result<Vec<u8>, StoreError>;
    /// Every name, refusing a store with more than `max`.
    fn list(&self, max: usize) -> Result<Vec<String>, StoreError>;
}

/// The only use of time: stamping posts.
pub trait Clock {
    /// Milliseconds since the Unix epoch.
    fn now_ms(&self) -> u64;
}

/// Caller-chosen maximums.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GalleryLimits {
    /// Bytes of one upload.
    pub max_input_bytes: usize,
    /// Pixels of one picture.
    pub max_pixels: u64,
    /// Posts in the gallery.
    pub max_posts: usize,
    /// Pixels of all posts together.
    pub max_total_pixels: u64,
    /// Bytes of the upload's file name.
    pub max_name_bytes: usize,
    /// Bytes of the caption.
    pub max_caption_bytes: usize,
    /// Longest side of a thumbnail.
    pub thumbnail_edge: u32,
}

impl Default for GalleryLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 16 << 20,
            max_pixels: 1 << 24,
            max_posts: 1000,
            max_total_pixels: 1 << 30,
            max_name_bytes: 255,
            max_caption_bytes: 2000,
            thumbnail_edge: 64,
        }
    }
}

/// One post.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Post {
    /// SHA-256 of the uploaded bytes, hex.
    pub digest: String,
    /// Width of the picture.
    pub width: u32,
    /// Height of the picture.
    pub height: u32,
    /// When it was posted.
    pub posted_ms: u64,
}

/// What the user sends.
#[derive(Clone, Copy, Debug)]
pub struct Upload<'a> {
    /// The file name, untrusted.
    pub name: &'a str,
    /// The caption, untrusted.
    pub caption: &'a str,
    /// The file.
    pub bytes: &'a [u8],
}

/// Why an upload was not posted. No variant quotes the upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IngestError {
    /// Name too long or with control characters.
    BadName,
    /// Caption too long or with control characters.
    BadCaption,
    /// File over `max_input_bytes`.
    TooLarge,
    /// Not a format the gallery reads.
    UnknownFormat,
    /// Declares or decodes to too many pixels.
    TooManyPixels,
    /// The gallery is at its post or pixel limit.
    Full,
    /// The decoder refused the file.
    Refused(Refusal),
    /// The file is damaged.
    Damaged,
    /// The decoder panicked or returned a malformed picture.
    DecoderFailed,
    /// A record already in the store cannot be read.
    CorruptRecord,
    /// The store failed.
    Store(StoreError),
}

impl std::fmt::Display for IngestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadName => f.write_str("unacceptable file name"),
            Self::BadCaption => f.write_str("unacceptable caption"),
            Self::TooLarge => f.write_str("file too large"),
            Self::UnknownFormat => f.write_str("not a JPEG or GIF"),
            Self::TooManyPixels => f.write_str("picture has too many pixels"),
            Self::Full => f.write_str("gallery is full"),
            Self::Refused(refusal) => write!(f, "decoder refused: {}", refusal.message()),
            Self::Damaged => f.write_str("file is damaged"),
            Self::DecoderFailed => f.write_str("decoder failed"),
            Self::CorruptRecord => f.write_str("a stored post record is corrupt"),
            Self::Store(error) => write!(f, "gallery store: {error}"),
        }
    }
}

impl std::error::Error for IngestError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            _ => None,
        }
    }
}

/// The longest post record read back.
const MAX_RECORD_BYTES: usize = 16 << 10;

fn pixels(width: u32, height: u32) -> u64 {
    u64::from(width).saturating_mul(u64::from(height))
}

/// `v1 <TAB> width <TAB> height <TAB> posted_ms <TAB> name <TAB> caption`.
/// Name and caption were checked to hold no control characters.
fn record(post: &Post, upload: &Upload<'_>) -> String {
    format!(
        "v1\t{}\t{}\t{}\t{}\t{}\n",
        post.width, post.height, post.posted_ms, upload.name, upload.caption
    )
}

fn parse_record(digest: &str, bytes: &[u8]) -> Option<Post> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut columns = text.strip_suffix('\n')?.split('\t');
    if columns.next()? != "v1" {
        return None;
    }
    Some(Post {
        digest: digest.to_string(),
        width: columns.next()?.parse().ok()?,
        height: columns.next()?.parse().ok()?,
        posted_ms: columns.next()?.parse().ok()?,
    })
}

/// The picture scaled to fit a square of side `edge`, never enlarged.
pub fn thumbnail(image: &PixelContainer, edge: u32) -> PixelContainer {
    let long = image.width.max(image.height);
    if long <= edge || edge == 0 {
        return image.clone();
    }
    let shrink = |side: u32| {
        u64::from(side)
            .saturating_mul(u64::from(edge))
            .checked_div(u64::from(long))
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(1)
            .max(1)
    };
    scale(
        image,
        shrink(image.width),
        shrink(image.height),
        Interpolation::Bilinear,
    )
}

fn decode(
    codecs: &[&dyn CodecUnderTest],
    format: Format,
    bytes: &[u8],
    max_pixels: u64,
) -> Result<PixelContainer, IngestError> {
    let codec = codecs
        .iter()
        .find(|c| c.format() == format)
        .ok_or(IngestError::UnknownFormat)?;
    match attempt(*codec, bytes) {
        Attempt::Refused(refusal) => Err(IngestError::Refused(refusal)),
        Attempt::Panicked => Err(IngestError::DecoderFailed),
        Attempt::Ok(decoded) if decoded.damaged => Err(IngestError::Damaged),
        Attempt::Ok(decoded) => {
            let image = decoded.image;
            if pixels(image.width, image.height) > max_pixels {
                Err(IngestError::TooManyPixels)
            } else if !buffer_is_consistent(&image) || image.data.is_empty() {
                Err(IngestError::DecoderFailed)
            } else {
                Ok(image)
            }
        }
    }
}

/// Posts an upload. Uploading the same bytes twice returns the first post.
pub fn ingest(
    store: &mut dyn GalleryStore,
    clock: &dyn Clock,
    codecs: &[&dyn CodecUnderTest],
    limits: &GalleryLimits,
    upload: &Upload<'_>,
) -> Result<Post, IngestError> {
    let text_ok = |text: &str, max: usize| text.len() <= max && !text.chars().any(char::is_control);
    if !text_ok(upload.name, limits.max_name_bytes) {
        return Err(IngestError::BadName);
    }
    if !text_ok(upload.caption, limits.max_caption_bytes) {
        return Err(IngestError::BadCaption);
    }
    if upload.bytes.len() > limits.max_input_bytes {
        return Err(IngestError::TooLarge);
    }
    let format = sniff(upload.bytes).ok_or(IngestError::UnknownFormat)?;
    let digest = sha256_hex(upload.bytes);

    // Four items per post, and the leftovers of failed uploads.
    let names = store
        .list(limits.max_posts.saturating_mul(8))
        .map_err(IngestError::Store)?;
    let (mut posts, mut total) = (0usize, 0u64);
    for name in &names {
        let Some(other) = name.strip_suffix(".post") else {
            continue;
        };
        let bytes = store
            .read(name, MAX_RECORD_BYTES)
            .map_err(IngestError::Store)?;
        let post = parse_record(other, &bytes).ok_or(IngestError::CorruptRecord)?;
        if other == digest {
            return Ok(post);
        }
        posts = posts.saturating_add(1);
        total = total.saturating_add(pixels(post.width, post.height));
    }
    let declared = declared_pixels(format, upload.bytes);
    if declared > limits.max_pixels {
        return Err(IngestError::TooManyPixels);
    }
    if posts >= limits.max_posts || total.saturating_add(declared) > limits.max_total_pixels {
        return Err(IngestError::Full);
    }

    let image = decode(codecs, format, upload.bytes, limits.max_pixels)?;
    if total.saturating_add(pixels(image.width, image.height)) > limits.max_total_pixels {
        return Err(IngestError::Full);
    }
    let post = Post {
        digest,
        width: image.width,
        height: image.height,
        posted_ms: clock.now_ms(),
    };
    let small = thumbnail(&image, limits.thumbnail_edge);
    let items = [
        ("orig", upload.bytes.to_vec()),
        ("png", paint_codec_png::encode_png(&image)),
        ("thumb.png", paint_codec_png::encode_png(&small)),
        ("post", record(&post, upload).into_bytes()),
    ];
    for (suffix, bytes) in items {
        store
            .write(&format!("{}.{suffix}", post.digest), &bytes)
            .map_err(IngestError::Store)?;
    }
    Ok(post)
}
