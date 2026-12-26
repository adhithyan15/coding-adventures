//! The command line, as a function of its arguments and a [`Host`].
//!
//! ```text
//! toy-gallery ingest --gallery DIR [--caption TEXT] FILE
//! toy-gallery check  --corpus DIR [--known FILE] [--prefix-step N]
//!                    [--djpeg /abs/djpeg] [--giftext /abs/giftext]
//!                    [--giftopnm /abs/giftopnm] [--pngtopam /abs/pngtopam]
//! toy-gallery sweep  --corpus DIR --list FILE [--known FILE] [--require FILE]
//!                    [--max-prefixes N] and the four tool paths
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
use crate::codecs::{Gif, Jpeg, Png};
use crate::sweep::{required_keys, Sweep, SweepLimits};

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
    /// Absolute path of netpbm's `pngtopam`.
    pub pngtopam: Option<String>,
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
  toy-gallery check --corpus DIR [--known FILE] [--prefix-step N] [--djpeg PATH] [--giftext PATH] [--giftopnm PATH] [--pngtopam PATH]
  toy-gallery sweep --corpus DIR --list FILE [--known FILE] [--require FILE] [--max-prefixes N] [--djpeg PATH] [--giftext PATH] [--giftopnm PATH] [--pngtopam PATH]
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
    if let Some((command, rest)) = args.split_first() {
        // A sweep writes as it goes, so it does not return its text.
        if command == "sweep" {
            return run_sweep(rest, host, out).unwrap_or_else(|message| {
                let text = format!("{}\n", message.trim_end());
                // The status already says the command could not be run.
                let _written = out.write_all(text.as_bytes()).is_ok();
                EXIT_UNUSABLE
            });
        }
    }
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
        "--pngtopam",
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
    let known = known_list(&parsed, host)?;
    let store = host.corpus(dir);
    let manifest_limits = ManifestLimits::default();
    let manifest = Manifest::load(store.as_ref(), "manifest.tsv", &manifest_limits)
        .map_err(|e| e.to_string())?;
    let tools = tool_paths(&parsed);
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

fn known_list(parsed: &Arguments<'_>, host: &dyn Host) -> Result<KnownList, String> {
    let Some(path) = parsed.flags.get("--known") else {
        return Ok(KnownList::default());
    };
    let bytes = host
        .file(path, MAX_KNOWN_BYTES)
        .map_err(|e| format!("cannot read the known list: {e}"))?;
    KnownList::parse(&bytes).map_err(|e| e.to_string())
}

fn tool_paths(parsed: &Arguments<'_>) -> ToolPaths {
    let path = |flag| parsed.flags.get(flag).map(|s| s.to_string());
    ToolPaths {
        djpeg: path("--djpeg"),
        giftext: path("--giftext"),
        giftopnm: path("--giftopnm"),
        pngtopam: path("--pngtopam"),
    }
}

/// The external decoders are the only reference of a sweep, so a tool that is
/// not named or cannot run makes its files inconclusive, which fails the run.
fn run_sweep(args: &[String], host: &dyn Host, out: &mut dyn Write) -> Result<u8, String> {
    let allowed = [
        "--corpus",
        "--list",
        "--known",
        "--require",
        "--max-prefixes",
        "--djpeg",
        "--giftext",
        "--giftopnm",
        "--pngtopam",
    ];
    let parsed = arguments(args, &allowed).ok_or(USAGE)?;
    let (Some(dir), Some(list), true) = (
        parsed.flags.get("--corpus"),
        parsed.flags.get("--list"),
        parsed.rest.is_empty(),
    ) else {
        return Err(USAGE.to_string());
    };
    let mut limits = SweepLimits::default();
    if let Some(count) = parsed.flags.get("--max-prefixes") {
        limits.max_prefixes = count
            .parse()
            .ok()
            .filter(|&n: &usize| n > 0)
            .ok_or("--max-prefixes needs a positive number")?;
    }
    let list = host
        .file(list, limits.max_list_bytes)
        .map_err(|e| format!("cannot read the list: {e}"))?;
    let list = String::from_utf8(list).map_err(|_| "the list is not UTF-8")?;
    let required = match parsed.flags.get("--require") {
        Some(path) => {
            let bytes = host
                .file(path, limits.max_list_bytes)
                .map_err(|e| format!("cannot read the required structures: {e}"))?;
            required_keys(&bytes).ok_or("the required structures are not UTF-8")?
        }
        None => Default::default(),
    };
    let known = known_list(&parsed, host)?;
    let store = host.corpus(dir);
    let reference = OracleReference::new(
        host.runner(&tool_paths(&parsed)),
        ToolLimits {
            max_input_bytes: limits.max_input_bytes,
            max_pixels: limits.max_pixels,
            deadline_ms: 60_000,
        },
    );
    let jpeg = Jpeg {
        max_pixels: limits.max_pixels,
    };
    let gif = Gif {
        max_pixels: limits.max_pixels,
    };
    let png = Png {
        max_pixels: limits.max_pixels,
    };
    let sweep = Sweep {
        store: store.as_ref(),
        codecs: &[&jpeg, &gif, &png],
        reference: &reference,
        known: &known,
        required,
        limits,
    };
    match sweep.run(&list, out) {
        Ok(true) => Ok(EXIT_OK),
        Ok(false) => Ok(EXIT_FAILED),
        Err(_) => Err("cannot write the report".to_string()),
    }
}
