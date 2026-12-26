//! `toy-gallery sweep`: real files we never wrote a manifest for (IC19 4.3).
//!
//! The committed corpus has a manifest and reference pixels. The nightly lane
//! has thousands of fetched files and neither, so the external decoders are
//! the only reference and each file's case is made on the spot:
//!
//! ```text
//!   list ──name──▶ file, zip or zip window ──member──▶ inspect headers
//!                                                        │ size, support, keys
//!                                                        ▼
//!                      one-case manifest in memory ──▶ image_oracle::check_case
//! ```
//!
//! The list has one store name per line, optionally followed by a tab and the
//! name of the file's restart-free twin (relation M9).
//!
//! Output is written **as the run goes**: a `file` line before each file is
//! decoded, so that if a decoder takes the whole process down the last line
//! names the file. Lines hold names, digests, sizes, keys and verdicts, never
//! file content, because some corpora may not be redistributed.
//!
//! A `rejected` verdict (damaged or over-limit input, refused or flagged) is a
//! pass, and prints no line of its own. The summary counts them, so that a
//! decoder which starts refusing sound files of unknown validity changes a
//! number somebody can see.
//!
//! A run also counts the structures it saw. With `--require` it fails when a
//! listed structure was in none of the files, so a corpus that quietly stops
//! holding, say, progressive JPEGs cannot keep passing.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

use coding_adventures_sha256::sha256_hex;
use gallery_corpus::archive::{for_each_window_member, for_each_zip_member, ArchiveLimits, Member};
use gallery_corpus::structure::{inspect, Structure};
use gallery_corpus::{read_bounded, ByteStore, Manifest, ManifestLimits, MemoryStore, Validity};
use image_oracle::{
    check_case, CheckKind, CodecUnderTest, KnownList, ReferenceDecoder, RunLimits, Verdict,
};

/// Maximums of one sweep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SweepLimits {
    /// Bytes of the list.
    pub max_list_bytes: usize,
    /// Lines of the list.
    pub max_entries: usize,
    /// Bytes of one listed file, which may be an archive.
    pub max_source_bytes: usize,
    /// Bytes of one picture.
    pub max_input_bytes: usize,
    /// Pixels of one picture.
    pub max_pixels: u64,
    /// Most prefixes tried on one file (M7).
    pub max_prefixes: usize,
    /// Bytes of prefixes decoded for one file; large files get fewer.
    pub prefix_budget: usize,
}

impl Default for SweepLimits {
    fn default() -> Self {
        Self {
            max_list_bytes: 1 << 22,
            max_entries: 20_000,
            max_source_bytes: 1 << 27,
            max_input_bytes: 1 << 24,
            max_pixels: 1 << 26,
            max_prefixes: 64,
            prefix_budget: 1 << 21,
        }
    }
}

/// What a sweep works with.
pub struct Sweep<'a> {
    /// Where the listed names are read from.
    pub store: &'a dyn ByteStore,
    /// The decoders under test.
    pub codecs: &'a [&'a dyn CodecUnderTest],
    /// The external decoders.
    pub reference: &'a dyn ReferenceDecoder,
    /// Failures that are expected.
    pub known: &'a KnownList,
    /// Structure keys that must occur.
    pub required: BTreeSet<String>,
    /// Maximums.
    pub limits: SweepLimits,
}

/// Parses a required-structures file: one key per line, `#` comments.
pub fn required_keys(text: &[u8]) -> Option<BTreeSet<String>> {
    Some(
        std::str::from_utf8(text)
            .ok()?
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_string)
            .collect(),
    )
}

/// A case id for a file name: readable, safe, and unique because it ends in
/// part of the digest of the whole name.
pub fn case_id(name: &str) -> String {
    let readable: String = name
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' | '-' => c,
            _ => '.',
        })
        .collect();
    // Keep the end: that is where the file's own name is.
    let skip = readable.len().saturating_sub(150);
    let tail: String = readable
        .chars()
        .skip(skip)
        .skip_while(|&c| c == '.' || c == '-')
        .collect();
    let digest = sha256_hex(name.as_bytes());
    format!("{tail}_{}", digest.get(..8).unwrap_or_default())
}

/// Whether a name ends like a picture of a format the sweep reads. `.jpe` and
/// `.jfif` are older spellings of `.jpg`.
fn picture_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".jpg", ".jpeg", ".jpe", ".jfif", ".gif", ".png"]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
}

#[derive(Default)]
struct Totals {
    files: usize,
    ignored: usize,
    checks: usize,
    unexpected: usize,
    known: usize,
    rejected: usize,
    broken: usize,
    failed: BTreeSet<(String, CheckKind)>,
    // key -> (files, corpora)
    histogram: BTreeMap<String, (usize, BTreeSet<String>)>,
}

struct Picture<'a> {
    name: String,
    bytes: &'a [u8],
    structure: Structure,
}

impl Sweep<'_> {
    fn manifest_line(id: &str, store_name: &str, picture: &Picture<'_>, twin: &str) -> String {
        let shape = &picture.structure;
        let digest = sha256_hex(picture.bytes);
        let supported = if shape.supported { "yes" } else { "no" };
        // A file that never says how big it is still gets a case.
        format!(
            "{id}\t{}\t{store_name}\t{digest}\t{store_name}\t{digest}\t{}\t{}\t{supported}\t{twin}\n",
            shape.format.name(),
            shape.width.max(1),
            shape.height.max(1),
        )
    }

    fn picture(
        &self,
        picture: &Picture<'_>,
        twin: Option<&Picture<'_>>,
        totals: &mut Totals,
        out: &mut dyn Write,
    ) -> std::io::Result<()> {
        let id = case_id(&picture.name);
        let shape = &picture.structure;
        let digest = sha256_hex(picture.bytes);
        let keys: Vec<&str> = shape.keys.iter().map(String::as_str).collect();
        writeln!(
            out,
            "file\t{id}\t{}\t{}x{}\t{}",
            digest.get(..16).unwrap_or_default(),
            shape.width,
            shape.height,
            keys.join(" ")
        )?;
        out.flush()?;
        totals.files = totals.files.saturating_add(1);
        let corpus = picture.name.split('/').next().unwrap_or_default();
        for key in &shape.keys {
            let row = totals.histogram.entry(key.clone()).or_default();
            row.0 = row.0.saturating_add(1);
            row.1.insert(corpus.to_string());
        }

        let mut store = MemoryStore::new();
        store.insert("case", picture.bytes.to_vec());
        let mut text = String::new();
        let mut twin_id = "-".to_string();
        if let Some(twin) = twin {
            twin_id = "twin".to_string();
            store.insert("twin", twin.bytes.to_vec());
            text = Self::manifest_line(&twin_id, "twin", twin, "-");
        }
        text.push_str(&Self::manifest_line(&id, "case", picture, &twin_id));
        let manifest_limits = ManifestLimits {
            max_dimension: u32::from(u16::MAX),
            ..ManifestLimits::default()
        };
        let parsed = Manifest::parse(text.as_bytes(), &manifest_limits);
        let Some((manifest, case)) = parsed.as_ref().ok().and_then(|m| Some((m, m.case(&id)?)))
        else {
            totals.broken = totals.broken.saturating_add(1);
            return writeln!(
                out,
                "{id}\tpixels\tinconclusive\tdeclared size out of range\tFAIL"
            );
        };
        let max_prefixes = self
            .limits
            .prefix_budget
            .checked_div(picture.bytes.len())
            .unwrap_or(1)
            .clamp(4, self.limits.max_prefixes.max(4));
        let limits = RunLimits {
            max_input_bytes: self.limits.max_input_bytes,
            max_pixels: self.limits.max_pixels,
            prefix_step: 1,
            max_prefixes,
        };
        // Nobody vouches for a fetched file: its headers were read, no more.
        let mut case = case.clone();
        case.validity = Validity::Unknown;
        let outcomes = check_case(
            &case,
            manifest,
            &store,
            self.codecs,
            self.reference,
            self.known,
            limits,
        );
        for outcome in outcomes {
            totals.checks = totals.checks.saturating_add(1);
            if !outcome.verdict.is_failure() {
                if outcome.verdict == Verdict::Rejected {
                    totals.rejected = totals.rejected.saturating_add(1);
                }
                continue;
            }
            totals.failed.insert((outcome.case.clone(), outcome.check));
            let tag = match &outcome.known {
                Some(link) => {
                    totals.known = totals.known.saturating_add(1);
                    format!("known {link}")
                }
                None => {
                    totals.unexpected = totals.unexpected.saturating_add(1);
                    "FAIL".to_string()
                }
            };
            writeln!(
                out,
                "{id}\t{}\t{}\t{}\t{tag}",
                outcome.check.name(),
                outcome.verdict.name(),
                outcome.detail
            )?;
        }
        Ok(())
    }

    fn member(
        &self,
        source: &str,
        member: &Member,
        totals: &mut Totals,
        out: &mut dyn Write,
    ) -> std::io::Result<()> {
        match inspect(&member.bytes) {
            Some(structure) if member.bytes.len() <= self.limits.max_input_bytes => {
                let picture = Picture {
                    name: format!("{source}!{}", member.name),
                    bytes: &member.bytes,
                    structure,
                };
                self.picture(&picture, None, totals, out)
            }
            _ => {
                totals.ignored = totals.ignored.saturating_add(1);
                Ok(())
            }
        }
    }

    /// One line of the list. A problem with the file is a failure line, never
    /// a silent skip.
    fn entry(&self, line: &str, totals: &mut Totals, out: &mut dyn Write) -> std::io::Result<()> {
        let (name, twin) = match line.split_once('\t') {
            Some((name, twin)) => (name, Some(twin)),
            None => (line, None),
        };
        let lost = |totals: &mut Totals, out: &mut dyn Write, name: &str, why: &str| {
            totals.broken = totals.broken.saturating_add(1);
            writeln!(out, "{}\tread\tinconclusive\t{why}\tFAIL", case_id(name))
        };
        let read = |name| read_bounded(self.store, name, self.limits.max_source_bytes);
        let bytes = match read(name) {
            Ok(bytes) => bytes,
            Err(error) => return lost(totals, out, name, &error.to_string()),
        };
        let archive_limits = ArchiveLimits {
            max_member_bytes: self.limits.max_input_bytes,
            ..ArchiveLimits::default()
        };
        let window = name.ends_with(".zipwindow");
        if window || name.ends_with(".zip") {
            let mut members = Vec::new();
            let collect = &mut |member| members.push(member);
            let listed = if window {
                for_each_window_member(&bytes, &archive_limits, collect)
            } else {
                for_each_zip_member(&bytes, &archive_limits, collect)
            };
            match listed {
                Ok(left_out) => {
                    totals.ignored = totals.ignored.saturating_add(left_out.others);
                    // Too large to inflate, so its name is all there is to go
                    // by: a picture fails the run, as a plain file would.
                    for member in &left_out.oversized {
                        if picture_name(member) {
                            let label = format!("{name}!{member}");
                            lost(totals, out, &label, "larger than the input limit")?;
                        } else {
                            totals.ignored = totals.ignored.saturating_add(1);
                        }
                    }
                }
                Err(error) => return lost(totals, out, name, &error.to_string()),
            }
            for member in &members {
                self.member(name, member, totals, out)?;
            }
            return Ok(());
        }
        let Some(structure) = inspect(&bytes) else {
            totals.ignored = totals.ignored.saturating_add(1);
            return Ok(());
        };
        if bytes.len() > self.limits.max_input_bytes {
            return lost(totals, out, name, "larger than the input limit");
        }
        let picture = Picture {
            name: name.to_string(),
            bytes: &bytes,
            structure,
        };
        let Some(twin_name) = twin else {
            return self.picture(&picture, None, totals, out);
        };
        let other = read(twin_name).ok();
        match other.as_deref().and_then(|b| Some((b, inspect(b)?))) {
            Some((bytes, structure)) => {
                let twin = Picture {
                    name: twin_name.to_string(),
                    bytes,
                    structure,
                };
                self.picture(&picture, Some(&twin), totals, out)
            }
            None => lost(totals, out, name, "twin unreadable or not a picture"),
        }
    }

    /// Runs the sweep over `list`. `Ok(true)` means it passed.
    ///
    /// It fails if anything failed unexpectedly or could not be read, if a
    /// known row did not happen, if a required structure was never seen, or if
    /// there was nothing to check.
    pub fn run(&self, list: &str, out: &mut dyn Write) -> std::io::Result<bool> {
        let mut totals = Totals::default();
        let lines = list
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'));
        for (index, line) in lines.enumerate() {
            if index >= self.limits.max_entries {
                totals.broken = totals.broken.saturating_add(1);
                writeln!(out, "list\tread\tinconclusive\ttoo many entries\tFAIL")?;
                break;
            }
            self.entry(line, &mut totals, out)?;
        }

        writeln!(out, "\nstructure\tfiles\tcorpora")?;
        for (key, (files, corpora)) in &totals.histogram {
            let corpora: Vec<&str> = corpora.iter().map(String::as_str).collect();
            writeln!(out, "{key}\t{files}\t{}", corpora.join(" "))?;
        }
        let mut missing = 0usize;
        for key in &self.required {
            if !totals.histogram.contains_key(key) {
                missing = missing.saturating_add(1);
                writeln!(out, "missing required structure\t{key}\tFAIL")?;
            }
        }
        let mut stale = 0usize;
        for (case, check) in self.known.keys() {
            if !totals.failed.contains(&(case.to_string(), check)) {
                stale = stale.saturating_add(1);
                writeln!(out, "{case}\t{}\tstale known row", check.name())?;
            }
        }
        let passed = totals.files > 0
            && totals.unexpected == 0
            && totals.broken == 0
            && missing == 0
            && stale == 0;
        writeln!(
            out,
            "files={} ignored={} checks={} unexpected={} known={} rejected={} unread={} missing={missing} stale={stale} result={}",
            totals.files,
            totals.ignored,
            totals.checks,
            totals.unexpected,
            totals.known,
            totals.rejected,
            totals.broken,
            if passed { "pass" } else { "FAIL" }
        )?;
        out.flush()?;
        Ok(passed)
    }
}
