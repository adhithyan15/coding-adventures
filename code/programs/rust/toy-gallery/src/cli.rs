//! The command line, as a function of its arguments and a [`Host`].
//!
//! ```text
//! toy-gallery ingest --gallery DIR [--caption TEXT] FILE
//! toy-gallery check  --corpus DIR [--known FILE] [--prefix-step N]
//!                    [--djpeg /abs/djpeg] [--giftext /abs/giftext]
//!                    [--giftopnm /abs/giftopnm]
//! ```
//!
//! Exit status: 0 success; 1 the check failed or the upload was refused;
//! 2 the command could not be carried out (usage, unreadable input).

use std::collections::BTreeMap;
use std::io::Write;

use gallery_corpus::{ByteStore, Manifest, ManifestLimits, StoreError};
use image_oracle::known::MAX_KNOWN_BYTES;
use image_oracle::{check_corpus, CommittedReference, KnownList, ReferenceDecoder, RunLimits};
use image_oracle_process::{OracleReference, ProcessRunner, ToolLimits};

use crate::app::{ingest, Clock, GalleryLimits, GalleryStore, Upload};
use crate::codecs::{Gif, Jpeg};

/// Success.
pub const EXIT_OK: u8 = 0;
/// The check failed, or the upload was refused.
pub const EXIT_FAILED: u8 = 1;
/// The command could not be run.
pub const EXIT_UNUSABLE: u8 = 2;

/// Paths of the optional external decoders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolPaths {
    /// Absolute path of `djpeg`.
    pub djpeg: Option<String>,
    /// Absolute path of giflib's `giftext`.
    pub giftext: Option<String>,
    /// Absolute path of netpbm's `giftopnm`.
    pub giftopnm: Option<String>,
}

/// Everything the commands need from the outside world.
pub trait Host: Clock {
    /// A read-only view of a directory.
    fn corpus(&self, dir: &str) -> Box<dyn ByteStore>;
    /// A gallery kept in a directory, created if missing.
    fn gallery(&self, dir: &str) -> Result<Box<dyn GalleryStore>, StoreError>;
    /// The one file the user named.
    fn file(&self, path: &str, max_len: usize) -> Result<Vec<u8>, StoreError>;
    /// Something that can run the named decoders.
    fn runner(&self, tools: &ToolPaths) -> Box<dyn ProcessRunner>;
}

const USAGE: &str = "usage:
  toy-gallery ingest --gallery DIR [--caption TEXT] FILE
  toy-gallery check --corpus DIR [--known FILE] [--prefix-step N] [--djpeg PATH] [--giftext PATH] [--giftopnm PATH]
";

struct Arguments<'a> {
    flags: BTreeMap<&'a str, &'a str>,
    rest: Vec<&'a str>,
}

/// Splits `--flag value` pairs from positional arguments. Unknown, repeated
/// and valueless flags are refused.
fn arguments<'a>(args: &'a [String], allowed: &[&str]) -> Option<Arguments<'a>> {
    let mut flags = BTreeMap::new();
    let mut rest = Vec::new();
    let mut words = args.iter().map(String::as_str);
    while let Some(word) = words.next() {
        if word == "--" {
            rest.extend(words);
            break;
        }
        if word.starts_with("--") {
            if !allowed.contains(&word) || flags.insert(word, words.next()?).is_some() {
                return None;
            }
        } else {
            rest.push(word);
        }
    }
    Some(Arguments { flags, rest })
}

/// Runs one command and returns the exit status.
pub fn run(args: &[String], host: &dyn Host, out: &mut dyn Write) -> u8 {
    let result = match args.split_first() {
        Some((command, rest)) if command == "ingest" => run_ingest(rest, host),
        Some((command, rest)) if command == "check" => run_check(rest, host),
        _ => Err(USAGE.to_string()),
    };
    let (status, text) = match result {
        Ok(done) => done,
        Err(message) => (EXIT_UNUSABLE, format!("{}\n", message.trim_end())),
    };
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => status,
        // A report nobody received must not look like a pass.
        Err(_) => EXIT_UNUSABLE,
    }
}

fn run_ingest(args: &[String], host: &dyn Host) -> Result<(u8, String), String> {
    let parsed = arguments(args, &["--gallery", "--caption"]).ok_or(USAGE)?;
    let (Some(dir), &[path]) = (parsed.flags.get("--gallery"), parsed.rest.as_slice()) else {
        return Err(USAGE.to_string());
    };
    let limits = GalleryLimits::default();
    let bytes = host
        .file(path, limits.max_input_bytes)
        .map_err(|e| format!("cannot read the upload: {e}"))?;
    let mut store = host
        .gallery(dir)
        .map_err(|e| format!("cannot open the gallery: {e}"))?;
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let upload = Upload {
        name,
        caption: parsed.flags.get("--caption").copied().unwrap_or_default(),
        bytes: &bytes,
    };
    let jpeg = Jpeg {
        max_pixels: limits.max_pixels,
    };
    let gif = Gif {
        max_pixels: limits.max_pixels,
    };
    Ok(
        match ingest(store.as_mut(), host, &[&jpeg, &gif], &limits, &upload) {
            Ok(post) => (
                EXIT_OK,
                format!("posted {} {}x{}\n", post.digest, post.width, post.height),
            ),
            Err(error) => (EXIT_FAILED, format!("not posted: {error}\n")),
        },
    )
}

fn run_check(args: &[String], host: &dyn Host) -> Result<(u8, String), String> {
    let allowed = [
        "--corpus",
        "--known",
        "--prefix-step",
        "--djpeg",
        "--giftext",
        "--giftopnm",
    ];
    let parsed = arguments(args, &allowed).ok_or(USAGE)?;
    let Some(dir) = parsed
        .flags
        .get("--corpus")
        .filter(|_| parsed.rest.is_empty())
    else {
        return Err(USAGE.to_string());
    };
    let mut limits = RunLimits::default();
    if let Some(step) = parsed.flags.get("--prefix-step") {
        limits.prefix_step = step
            .parse()
            .ok()
            .filter(|&n: &usize| n > 0)
            .ok_or("--prefix-step needs a positive number")?;
    }
    let known = match parsed.flags.get("--known") {
        Some(path) => {
            let bytes = host
                .file(path, MAX_KNOWN_BYTES)
                .map_err(|e| format!("cannot read the known list: {e}"))?;
            KnownList::parse(&bytes).map_err(|e| e.to_string())?
        }
        None => KnownList::default(),
    };
    let store = host.corpus(dir);
    let manifest_limits = ManifestLimits::default();
    let manifest = Manifest::load(store.as_ref(), "manifest.tsv", &manifest_limits)
        .map_err(|e| e.to_string())?;
    let tools = ToolPaths {
        djpeg: parsed.flags.get("--djpeg").map(|s| s.to_string()),
        giftext: parsed.flags.get("--giftext").map(|s| s.to_string()),
        giftopnm: parsed.flags.get("--giftopnm").map(|s| s.to_string()),
    };
    // With a tool path, the programs answer; a missing one is a failed run,
    // never a silent fall back to the committed pixels.
    let reference: Box<dyn ReferenceDecoder + '_> = if tools == ToolPaths::default() {
        Box::new(CommittedReference::new(
            store.as_ref(),
            manifest_limits.max_file_bytes,
            limits.max_pixels,
        ))
    } else {
        Box::new(OracleReference::new(
            host.runner(&tools),
            ToolLimits::default(),
        ))
    };
    let jpeg = Jpeg {
        max_pixels: limits.max_pixels,
    };
    let gif = Gif {
        max_pixels: limits.max_pixels,
    };
    let report = check_corpus(
        &manifest,
        store.as_ref(),
        &[&jpeg, &gif],
        reference.as_ref(),
        &known,
        limits,
    );
    let status = if report.passed() {
        EXIT_OK
    } else {
        EXIT_FAILED
    };
    Ok((status, report.render()))
}
